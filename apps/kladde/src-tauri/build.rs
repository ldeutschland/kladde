use std::{
    path::{Path, PathBuf},
    process::Command,
};

const SHARED_SWIFT: [&str; 2] = ["src/native/audio_notes.swift", "src/native/cloudkit.swift"];
const CLOUD_CONTAINER_ENV: &str = "KLADDE_ICLOUD_CONTAINER";
const CLOUD_CONTAINER_PREFIX: &str = "iCloud.";
const CLOUD_CONTAINER_LIMIT: usize = 128;
const MAC_SWIFT: &str = "src/native/app_shortcuts.swift";
const MAC_FINDER_SWIFT: [&str; 3] = [
    "src/native/finder_trust.swift",
    "src/native/finder_link.swift",
    "src/native/finder_domain.swift",
];
const MAC_MENU_BAR_SWIFT: &str = "src/native/menu_bar.swift";
const SWIFT_MODULE: &str = "KladdeNative";
const MAC_SDK: &str = "macosx";
const INTENT_PROTOCOLS: &str = r#"["AnyResolverProviding","AppEntity","AppEnum","AppExtension","AppIntent","AppIntentsPackage","AppShortcutProviding","AppShortcutsProvider","AppUnionValue","AppUnionValueCasesProviding","DynamicMigration_v1","DynamicOptionsProvider","EntityQuery","ExtensionPointDefining","IntentValueQuery","Resolver","StaticMigration_v1","TransientEntity","_AssistantIntentsProvider","_GenerativeFunctionExtractable","_IntentValueRepresentable"]"#;
const INTENT_VALUES: &str = "native.swiftconstvalues";
const INTENT_METADATA: &str = "Metadata.appintents";
const INTENT_METADATA_FILES: [&str; 2] = ["extract.actionsdata", "version.json"];
const INTENT_METADATA_HOME: &str = "gen/app-intents";
const XCODE_BUILD_LABEL: &str = "Build version ";
const PHONE_SWIFT: [&str; 4] = [
    "src/native/ios_navigation_bars.swift",
    "src/native/drive_pickers.swift",
    "src/native/scan_pdf.swift",
    "src/native/background_uploads.swift",
];
const DOCUMENT_SOURCES: [&str; 3] = [
    "src/native/text_and_previews.m",
    "src/native/pdf_editing.m",
    "src/native/pdf_editing.h",
];
const LIFECYCLE_SOURCES: [&str; 2] = [
    "src/native/app_lifecycle.m",
    "src/native/continued_processing.m",
];
const STORAGE_SOURCES: [&str; 3] = [
    "src/native/backup_exclusion.m",
    "src/native/available_space.m",
    "src/native/file_types.m",
];
const MACOS_SOURCES: [&str; 6] = [
    "src/native/quick_look.m",
    "src/native/quick_capture_shortcut.m",
    "src/native/navigation_gestures.m",
    "src/native/download_quarantine.m",
    "src/native/reveal_in_finder.m",
    "src/native/open_panel.m",
];
const DEPLOYMENT: &str = "26.0";

struct Apple {
    triple: String,
    sdk: &'static str,
    runtime: &'static str,
}

fn macos_deployment() -> String {
    std::env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| DEPLOYMENT.into())
}

fn apple(target: &str) -> Option<Apple> {
    let macos = macos_deployment();
    let ios = std::env::var("IPHONEOS_DEPLOYMENT_TARGET").unwrap_or_else(|_| DEPLOYMENT.into());
    let (triple, sdk, runtime) = match target {
        "aarch64-apple-darwin" => (format!("arm64-apple-macos{macos}"), "macosx", "macosx"),
        "x86_64-apple-darwin" => (format!("x86_64-apple-macos{macos}"), "macosx", "macosx"),
        "aarch64-apple-ios" => (format!("arm64-apple-ios{ios}"), "iphoneos", "iphoneos"),
        "aarch64-apple-ios-sim" => (
            format!("arm64-apple-ios{ios}-simulator"),
            "iphonesimulator",
            "iphonesimulator",
        ),
        "x86_64-apple-ios" => (
            format!("x86_64-apple-ios{ios}-simulator"),
            "iphonesimulator",
            "iphonesimulator",
        ),
        _ => return None,
    };

    Some(Apple {
        triple,
        sdk,
        runtime,
    })
}

fn tool_output(sdk: &str, arguments: &[&str]) -> String {
    let output = Command::new("xcrun")
        .args(["--sdk", sdk])
        .args(arguments)
        .env_remove("SDKROOT")
        .output()
        .expect("xcrun");
    assert!(output.status.success(), "xcrun {arguments:?} failed");
    String::from_utf8(output.stdout)
        .expect("xcrun output")
        .trim()
        .to_owned()
}

fn run_tool(sdk: &str, arguments: &[&str]) {
    let status = Command::new("xcrun")
        .args(["--sdk", sdk])
        .args(arguments)
        .env_remove("SDKROOT")
        .status()
        .expect("xcrun");
    assert!(status.success(), "xcrun {arguments:?} failed");
}

struct SwiftBuild {
    platform: Apple,
    sdk: String,
    toolchain: PathBuf,
    out: String,
    sources: Vec<&'static str>,
}

impl SwiftBuild {
    fn has_app_intents(&self) -> bool {
        self.platform.sdk == MAC_SDK
    }
}

fn swift_build(target: &str) -> SwiftBuild {
    let platform = apple(target).expect("Apple target");
    let mut sources = SHARED_SWIFT.to_vec();

    match platform.sdk {
        MAC_SDK => {
            sources.push(MAC_SWIFT);
            sources.extend(MAC_FINDER_SWIFT);
            sources.push(MAC_MENU_BAR_SWIFT);
        }
        _ => sources.extend(PHONE_SWIFT),
    }

    let swiftc = tool_output(platform.sdk, &["--find", "swiftc"]);
    let toolchain = Path::new(&swiftc)
        .ancestors()
        .nth(3)
        .expect("Swift toolchain")
        .to_path_buf();

    SwiftBuild {
        sdk: tool_output(platform.sdk, &["--show-sdk-path"]),
        toolchain,
        out: std::env::var("OUT_DIR").expect("OUT_DIR"),
        sources,
        platform,
    }
}

fn intent_flags(build: &SwiftBuild) -> Vec<String> {
    if !build.has_app_intents() {
        return Vec::new();
    }

    let protocols = format!("{}/intent-protocols.json", build.out);

    std::fs::write(&protocols, INTENT_PROTOCOLS).expect("intent protocols");

    vec![
        "-emit-const-values-path".into(),
        format!("{}/{INTENT_VALUES}", build.out),
        "-Xfrontend".into(),
        "-const-gather-protocols-file".into(),
        "-Xfrontend".into(),
        protocols,
    ]
}

fn compile_swift_object(build: &SwiftBuild) -> String {
    let object = format!("{}/native.o", build.out);
    let intent_flags = intent_flags(build);
    let mut compile = vec![
        "swiftc",
        "-swift-version",
        "5",
        "-parse-as-library",
        "-whole-module-optimization",
        "-O",
        "-target",
        &build.platform.triple,
        "-sdk",
        &build.sdk,
        "-module-name",
        SWIFT_MODULE,
        "-emit-object",
        "-o",
        &object,
    ];

    compile.extend(intent_flags.iter().map(String::as_str));
    compile.extend(&build.sources);
    run_tool(build.platform.sdk, &compile);

    object
}

fn xcode_build_number(sdk: &str) -> String {
    tool_output(sdk, &["xcodebuild", "-version"])
        .lines()
        .find_map(|line| line.strip_prefix(XCODE_BUILD_LABEL))
        .expect("Xcode build number")
        .to_owned()
}

fn extract_intent_metadata(build: &SwiftBuild) -> PathBuf {
    let SwiftBuild {
        platform, sdk, out, ..
    } = build;
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let source_list = format!("{out}/intent-sources.txt");
    let value_list = format!("{out}/intent-values.txt");
    let extracted = Path::new(out).join(INTENT_METADATA);

    std::fs::write(&source_list, format!("{manifest}/{MAC_SWIFT}")).expect("intent sources");
    std::fs::write(&value_list, format!("{out}/{INTENT_VALUES}")).expect("intent values");
    let _ = std::fs::remove_dir_all(&extracted);

    run_tool(
        platform.sdk,
        &[
            "appintentsmetadataprocessor",
            "--toolchain-dir",
            &build.toolchain.to_string_lossy(),
            "--module-name",
            SWIFT_MODULE,
            "--sdk-root",
            sdk,
            "--xcode-version",
            &xcode_build_number(platform.sdk),
            "--platform-family",
            "macOS",
            "--deployment-target",
            &macos_deployment(),
            "--output",
            out,
            "--target-triple",
            &platform.triple,
            "--source-file-list",
            &source_list,
            "--swift-const-vals-list",
            &value_list,
            "--compile-time-extraction",
            "--deployment-aware-processing",
        ],
    );

    extracted
}

fn publish_intent_metadata(extracted: &Path) {
    let published = Path::new(INTENT_METADATA_HOME).join(INTENT_METADATA);

    std::fs::create_dir_all(&published).expect("intent metadata folder");

    for name in INTENT_METADATA_FILES {
        let fresh = std::fs::read(extracted.join(name)).expect("intent metadata");

        if std::fs::read(published.join(name)).ok().as_ref() != Some(&fresh) {
            std::fs::write(published.join(name), fresh).expect("intent metadata");
        }

        println!("cargo:rerun-if-changed={}", published.join(name).display());
    }
}

fn link_swift(build: &SwiftBuild, object: &str) {
    let SwiftBuild {
        platform, sdk, out, ..
    } = build;
    let library = format!("{out}/libkladde_native.a");
    let runtime = build.toolchain.join("usr/lib/swift").join(platform.runtime);
    let _ = std::fs::remove_file(&library);

    run_tool(platform.sdk, &["ar", "rcs", &library, object]);
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=kladde_native");
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-search=native={}", runtime.display());

    for framework in [
        "AVFoundation",
        "AVFAudio",
        "Speech",
        "CoreMedia",
        "CloudKit",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }

    if platform.sdk == MAC_SDK {
        println!("cargo:rustc-link-lib=framework=AppIntents");
        println!("cargo:rustc-link-lib=framework=FileProvider");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
}

fn compile_swift(target: &str) {
    let build = swift_build(target);
    let object = compile_swift_object(&build);

    if build.has_app_intents() {
        publish_intent_metadata(&extract_intent_metadata(&build));
    }

    link_swift(&build, &object);

    for source in &build.sources {
        println!("cargo:rerun-if-changed={source}");
    }
}

fn compile_objective_c(sources: &[&str], library: &str) {
    let mut build = cc::Build::new();

    for source in sources.iter().filter(|source| source.ends_with(".m")) {
        build.file(source);
    }

    build.flag("-fobjc-arc").flag("-fmodules").compile(library);

    for source in sources {
        println!("cargo:rerun-if-changed={source}");
    }
}

fn link_frameworks(frameworks: &[&str]) {
    for framework in frameworks {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn valid_container(identifier: &str) -> bool {
    let name = identifier
        .strip_prefix(CLOUD_CONTAINER_PREFIX)
        .unwrap_or_default();

    identifier.len() <= CLOUD_CONTAINER_LIMIT
        && !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}

fn publish_cloud_container() {
    println!("cargo:rerun-if-env-changed={CLOUD_CONTAINER_ENV}");
    let Ok(identifier) = std::env::var(CLOUD_CONTAINER_ENV) else {
        return;
    };

    assert!(
        valid_container(&identifier),
        "{CLOUD_CONTAINER_ENV} is not an iCloud container"
    );
    println!("cargo:rustc-env={CLOUD_CONTAINER_ENV}={identifier}");
}

fn compile_native() {
    publish_cloud_container();
    compile_swift(&std::env::var("TARGET").expect("TARGET"));
    compile_objective_c(&DOCUMENT_SOURCES, "kladde_documents");
    link_frameworks(&["Foundation", "PDFKit", "Vision", "ImageIO", "CoreGraphics"]);
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    if target == "macos" || target == "ios" {
        compile_objective_c(&LIFECYCLE_SOURCES, "kladde_lifecycle");
        compile_objective_c(&STORAGE_SOURCES, "kladde_storage");
        link_frameworks(&["Network", "UniformTypeIdentifiers"]);
    }

    if target == "ios" {
        link_frameworks(&["UIKit", "BackgroundTasks"]);
    }

    if target == "macos" {
        compile_objective_c(&MACOS_SOURCES, "kladde_macos");
        link_frameworks(&[
            "AppKit",
            "Carbon",
            "CoreServices",
            "Quartz",
            "QuickLookThumbnailing",
            "UniformTypeIdentifiers",
        ]);
    }
}

fn build_tauri() {
    let commands = &[
        "platform",
        "shared_items",
        "shared_item",
        "finish_shared_item",
        "shared_drive_items",
        "drive_import_shared",
        "finish_shared_drive_item",
        "shared_text",
        "shared_clip",
        "share_import_attachment",
        "haptic",
        "print_page",
        "chrome",
        "remember_screen",
        "app_shortcut_requests",
        "app_shortcut_reply",
        "menu_bar_labels",
        "spaces",
        "opened_space",
        "remember_space",
        "load",
        "load_manifest",
        "load_state",
        "save",
        "search",
        "search_content",
        "drive_indexing",
        "semantic_search",
        "semantic_status",
        "semantic_set",
        "semantic_pause",
        "semantic_rebuild",
        "list_attachments",
        "read_attachment",
        "preview_attachment",
        "page_picture",
        "page_region",
        "page_text",
        "find_in_attachment",
        "find_all_in_attachment",
        "attachment_thumbnail",
        "pdf_pages",
        "edit_pdf",
        "open_web_source",
        "rows",
        "rows_changed",
        "backlinks",
        "versions",
        "version",
        "keep_version",
        "label_version",
        "delete_version",
        "share_versions",
        "shared_version",
        "drop_shared_version",
        "forget",
        "forget_notes",
        "erased_notes",
        "ai_policy",
        "ai_settings",
        "ai_key",
        "ai_server",
        "ai_server_address",
        "ai_models",
        "ai_start",
        "ai_stop",
        "ai_turn",
        "local_ai_status",
        "local_ai_start",
        "local_ai_run",
        "local_ai_tool_result",
        "local_ai_stop",
        "local_models",
        "local_model_download",
        "local_model_cancel",
        "local_model_delete",
        "connect_account",
        "icloud_status",
        "icloud_connect",
        "phrase",
        "sync_now",
        "sync_others",
        "remote_spaces",
        "sync_choices",
        "exclude_space",
        "remove_space",
        "delete_space",
        "account_info",
        "device_action",
        "sign_out",
        "sign_out_check",
        "discard_rescued",
        "repair_sync",
        "sync_watch",
        "drive_sync_status",
        "export_backup",
        "add_file",
        "read_file",
        "transfers",
        "pause_transfers",
        "resume_transfers",
        "retry_transfers",
        "transfer_jobs",
        "pause_file_transfer",
        "resume_file_transfer",
        "retry_file_transfer",
        "cancel_file_transfer",
        "cancel_downloads",
        "drive_status",
        "drive_add_part",
        "adopt_drives",
        "drive_thumbnail",
        "drive_copy_part",
        "drive_storage",
        "drive_pick_files",
        "drive_import",
        "drive_discard_picked",
        "drive_pick_photos",
        "drive_scan_document",
        "drive_can_scan",
        "drive_keep_transferring",
        "drive_pins",
        "drive_pin",
        "drive_evict",
        "drive_offline_settings",
        "drive_set_offline",
        "drive_clear_cache",
        "drive_offline_usage",
        "drive_export_folder",
        "drive_file_states",
        "drive_finder_status",
        "drive_finder_set",
        "drive_finder_reveal",
        "drive_finder_open_settings",
        "drive_finder_set_eviction",
        "drive_finder_requests",
        "drive_finder_reply",
        "drive_reuse_part",
        "drive_prune_file",
        "drive_delete_versions",
        "drive_fetch_revision",
        "drive_heads",
        "drive_linked_in",
        "drive_quick_look",
        "drive_quick_look_thumbnail",
        "drive_search",
        "drive_switch",
        "save_download",
        "export_file",
        "audio_start",
        "audio_pause",
        "audio_resume",
        "audio_stop",
        "audio_discard",
        "audio_save",
        "audio_transcribe",
        "audio_languages",
        "clip_page",
        "clip_image",
        "clip_inbox",
        "clip_inbox_item",
        "clip_inbox_preview",
        "finish_clip_inbox_item",
        "clipper_status",
        "clipper_setup",
        "clipper_remove",
        "clipper_reveal",
        "import_backup",
        "import_backup_start",
        "import_backup_part",
        "import_backup_abort",
        "snapshots",
        "take_snapshot",
        "restore_snapshot",
        "resume_storage",
    ];
    let manifest = tauri_build::AppManifest::new().commands(commands);

    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("Tauri permissions");
}

fn main() {
    compile_native();
    build_tauri();
}
