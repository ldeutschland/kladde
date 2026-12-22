import Foundation
import Security

enum FinderLink {
    static let extensionSuffix = ".drive"
    static let domain = "drive"
    static let service = "de.kladde.drive.finder"
    private static let knockSuffix = ".finder.knock"
    static let incoming = "in"
    static let outgoing = "out"
    static let content = "content"
    private static let groupEntitlement = "com.apple.security.application-groups"

    static func groupIdentifier() -> String? {
        guard let task = SecTaskCreateFromSelf(nil),
              let value = SecTaskCopyValueForEntitlement(task, groupEntitlement as CFString, nil),
              let groups = value as? [String] else { return nil }
        return groups.first
    }

    static func groupFolder() -> URL? {
        guard let group = groupIdentifier() else { return nil }
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    }

    static func knockName() -> String? {
        groupIdentifier().map { $0 + knockSuffix }
    }
}

enum FinderTrust {
    private static let storeMarker = "1.2.840.113635.100.6.1.9"
    private static let testMarker = "1.2.840.113635.100.6.1.25.1"
    private static let plain = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.-")

    private static func isPlain(_ text: String) -> Bool {
        !text.isEmpty && text.unicodeScalars.allSatisfy(plain.contains)
    }

    private static func ownTeam() -> String? {
        var code: SecCode?
        var fixed: SecStaticCode?
        var details: CFDictionary?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
              SecCodeCopyStaticCode(code, [], &fixed) == errSecSuccess, let fixed,
              SecCodeCopySigningInformation(fixed, SecCSFlags(rawValue: kSecCSSigningInformation), &details) == errSecSuccess,
              let signing = details as? [String: Any] else { return nil }
        return signing[kSecCodeInfoTeamIdentifier as String] as? String
    }

    static func requirement(for identifier: String) -> String? {
        guard let team = ownTeam(), isPlain(team), isPlain(identifier) else { return nil }
        let signer = "certificate leaf[subject.OU] = \"\(team)\" or certificate leaf[field.\(storeMarker)] exists or certificate leaf[field.\(testMarker)] exists"
        let text = "anchor apple generic and identifier \"\(identifier)\" and (\(signer))"
        var requirement: SecRequirement?
        guard SecRequirementCreateWithString(text as CFString, [], &requirement) == errSecSuccess else { return nil }
        return text
    }
}

@objc(KladdeFinderAnswering)
protocol FinderAnswering {
    func answer(_ request: Data, reply: @escaping (Data?) -> Void)
}

@objc(KladdeFinderGreeting)
protocol FinderGreeting {
    func greet(done: @escaping () -> Void)
}
