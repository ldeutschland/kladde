import json
import os
import plistlib
import re
import sys
from pathlib import Path

BUILD_NUMBER = re.compile(r"[1-9][0-9]{0,8}")
TEAM = re.compile(r"[A-Z0-9]{10}")
IDENTIFIER = re.compile(r"[A-Za-z0-9][A-Za-z0-9-]*(\.[A-Za-z0-9][A-Za-z0-9-]*)+")
APP_DIR = Path("apps/kladde/src-tauri")
APP_PROFILE = "profile.plist"
EXTENSION_PROFILE = "drive-profile.plist"
EXTENSION = "KladdeDrive.appex"
EXTENSION_SUFFIX = ".drive"
APP_GROUPS = "com.apple.security.application-groups"
APP_IDENTIFIER = "com.apple.application-identifier"
TEAM_IDENTIFIER = "com.apple.developer.team-identifier"
SANDBOX = "com.apple.security.app-sandbox"
CONTAINER = re.compile(r"iCloud\.[A-Za-z0-9.-]{1,120}")
CLOUD_ENVIRONMENTS = re.compile(r"Development|Production")
CLOUD_SERVICES = "com.apple.developer.icloud-services"
CLOUD_CONTAINERS = "com.apple.developer.icloud-container-identifiers"
CLOUD_ENVIRONMENT = "com.apple.developer.icloud-container-environment"
PUSH_ENVIRONMENT = "com.apple.developer.aps-environment"


def authorized_id(profile_path, team, identifier):
    profile = plistlib.loads(profile_path.read_bytes())
    app_id = profile["ApplicationIdentifierPrefix"][0] + "." + identifier
    allowed = profile["Entitlements"].get(APP_IDENTIFIER, "")
    if team not in profile["TeamIdentifier"]:
        sys.exit("Provisioning profile belongs to a different team")
    if app_id != allowed and not (allowed.endswith(".*") and app_id.startswith(allowed[:-1])):
        sys.exit("Provisioning profile does not authorize " + identifier)
    return app_id


def identified(entitlements, profile_path, team, identifier):
    if profile_path.exists():
        entitlements[APP_IDENTIFIER] = authorized_id(profile_path, team, identifier)
        entitlements[TEAM_IDENTIFIER] = team
    return entitlements


def checked(pattern, value, problem):
    if not pattern.fullmatch(value):
        sys.exit(problem)
    return value


def listed(value):
    return [value] if isinstance(value, str) else value or []


def with_icloud(entitlements, profile_path, container, environment):
    if not profile_path.exists():
        sys.exit("KLADDE_ICLOUD_CONTAINER needs a provisioning profile")
    granted = plistlib.loads(profile_path.read_bytes())["Entitlements"]
    if container not in listed(granted.get(CLOUD_CONTAINERS)):
        sys.exit("Provisioning profile does not allow the iCloud container " + container)
    if environment not in listed(granted.get(CLOUD_ENVIRONMENT, environment)):
        sys.exit("Provisioning profile does not allow the CloudKit environment " + environment)
    push = granted.get(PUSH_ENVIRONMENT)
    if push not in ("development", "production"):
        sys.exit("Provisioning profile does not allow push notifications")
    entitlements[CLOUD_SERVICES] = ["CloudKit"]
    entitlements[CLOUD_CONTAINERS] = [container]
    entitlements[CLOUD_ENVIRONMENT] = environment
    entitlements[PUSH_ENVIRONMENT] = push
    return entitlements


def write_extension(directory, team, identifier, group, versions):
    extension_id = identifier + EXTENSION_SUFFIX
    granted = {SANDBOX: True, APP_GROUPS: [group]}
    identified(granted, directory / EXTENSION_PROFILE, team, extension_id)
    (directory / "finder.entitlements").write_bytes(plistlib.dumps(granted))
    info = plistlib.loads((APP_DIR / "finder-extension" / "Info.plist").read_bytes())
    info["CFBundleIdentifier"] = extension_id
    info["CFBundleShortVersionString"], info["CFBundleVersion"] = versions
    info["NSExtension"]["NSExtensionFileProviderDocumentGroup"] = group
    contents = directory / EXTENSION / "Contents"
    contents.mkdir(parents=True, exist_ok=True)
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))


directory = Path(sys.argv[1]).resolve()
config = json.loads((APP_DIR / "tauri.conf.json").read_text())
team = checked(TEAM, os.environ["APPLE_TEAM_ID"], "APPLE_TEAM_ID must be a 10-character team ID")
identifier = checked(
    IDENTIFIER,
    os.environ.get("KLADDE_MAC_IDENTIFIER", config["identifier"]),
    "KLADDE_MAC_IDENTIFIER must be a bundle identifier",
)
build_number = os.environ.get("KLADDE_BUILD_NUMBER")
if build_number is not None:
    checked(BUILD_NUMBER, build_number, "KLADDE_BUILD_NUMBER must be a positive whole number")

granted = plistlib.loads((APP_DIR / "macos.entitlements").read_bytes())
identified(granted, directory / APP_PROFILE, team, identifier)
container = os.environ.get("KLADDE_ICLOUD_CONTAINER")
if container is not None:
    checked(CONTAINER, container, "KLADDE_ICLOUD_CONTAINER must be an iCloud container identifier")
    environment = checked(
        CLOUD_ENVIRONMENTS,
        os.environ.get("KLADDE_ICLOUD_ENVIRONMENT", "Production"),
        "KLADDE_ICLOUD_ENVIRONMENT must be Development or Production",
    )
    with_icloud(granted, directory / APP_PROFILE, container, environment)
files = {}
if (directory / APP_PROFILE).exists():
    files["embedded.provisionprofile"] = str(directory / "embedded.provisionprofile")
if os.environ.get("KLADDE_FINDER_EXTENSION") == "1":
    group = team + "." + identifier
    granted[APP_GROUPS] = [group]
    files["PlugIns/" + EXTENSION] = str(directory / EXTENSION)
    versions = (config["version"], build_number or config["version"])
    write_extension(directory, team, identifier, group, versions)

entitlements = directory / "macos.entitlements"
entitlements.write_bytes(plistlib.dumps(granted))
macos = {"entitlements": str(entitlements), "files": files}
if build_number is not None:
    macos["bundleVersion"] = build_number
bundle = {"bundle": {"macOS": macos}}
if identifier != config["identifier"]:
    bundle["identifier"] = identifier
(directory / "bundle.json").write_text(json.dumps(bundle))
