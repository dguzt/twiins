import AppKit
import Security

struct KeychainItemChange {
    let item: SecKeychainItem
    let access: SecAccess
}

func items(of service: String) -> [SecKeychainItem] {
    let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: service,
        kSecMatchLimit as String: kSecMatchLimitAll,
        kSecReturnRef as String: true,
    ]
    var found: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess else { return [] }
    return (found as? [SecKeychainItem]) ?? []
}

func path(of application: SecTrustedApplication) -> String {
    var data: CFData?
    SecTrustedApplicationCopyData(application, &data)
    return String(decoding: (data as Data?) ?? Data(), as: UTF8.self).trimmingCharacters(in: CharacterSet(charactersIn: "\0"))
}

/// Adds the copy to the item's allowed apps; nil when it is already there.
func change(for item: SecKeychainItem, app: String) -> KeychainItemChange? {
    var access: SecAccess?
    var entries: CFArray?
    guard SecKeychainItemCopyAccess(item, &access) == errSecSuccess, let access,
          SecAccessCopyACLList(access, &entries) == errSecSuccess
    else { return nil }
    var changed = false
    for entry in (entries as? [SecACL]) ?? [] {
        guard (SecACLCopyAuthorizations(entry) as? [String] ?? []).contains(kSecACLAuthorizationDecrypt as String) else { continue }
        var apps: CFArray?
        var description: CFString?
        var prompt = SecKeychainPromptSelector()
        guard SecACLCopyContents(entry, &apps, &description, &prompt) == errSecSuccess,
              let listed = apps as? [SecTrustedApplication],
              !listed.contains(where: { path(of: $0) == app })
        else { continue }
        var copy: SecTrustedApplication?
        guard SecTrustedApplicationCreateFromPath(app, &copy) == errSecSuccess, let copy,
              SecACLSetContents(entry, (listed + [copy]) as CFArray, description ?? ("" as CFString), prompt) == errSecSuccess
        else { continue }
        changed = true
    }
    return changed ? KeychainItemChange(item: item, access: access) : nil
}

func askToGoAhead(explanation: String, proceed: String, cancel: String) -> Bool {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    app.activate(ignoringOtherApps: true)
    let alert = NSAlert()
    alert.messageText = explanation
    alert.addButton(withTitle: proceed)
    alert.addButton(withTitle: cancel).keyEquivalent = "\u{1b}"
    return alert.runModal() == .alertFirstButtonReturn
}

/// Exits 0 when the copy can read every item under `service`, 1 when the person declined or macOS refused.
func shareKeychain(_ arguments: [String]) -> Never {
    guard arguments.count == 5 else {
        print("usage: twiins-link-helper --share-keychain <service> <app> <explanation> <continue> <cancel>")
        exit(2)
    }
    let changes = items(of: arguments[0]).compactMap { change(for: $0, app: arguments[1]) }
    if changes.isEmpty { exit(0) }
    guard askToGoAhead(explanation: arguments[2], proceed: arguments[3], cancel: arguments[4]) else { exit(1) }
    let failed = changes.filter { SecKeychainItemSetAccess($0.item, $0.access) != errSecSuccess }
    exit(failed.isEmpty ? 0 : 1)
}
