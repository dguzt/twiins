import AppKit

struct Candidate: Decodable {
    let account_id: String
    let name: String
    let label: String
    let pid: Int32
}

struct ChooserTexts: Decodable {
    let title: String
    let detail: String
    let cancel: String
}

struct Route: Decodable {
    let candidates: [Candidate]
    let fallback_account_id: String?
    let texts: ChooserTexts
}

let helperBundleId = Bundle.main.bundleIdentifier ?? "dev.twiins.linkhelper"
let twiinsTool = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/twiins")

/// Link type -> bundle id of the app that owns it, generated from the recipes at build time.
let schemeOwners: [String: String] = {
    guard let url = Bundle.main.url(forResource: "schemes", withExtension: "json"),
          let data = try? Data(contentsOf: url),
          let owners = try? JSONDecoder().decode([String: String].self, from: data)
    else { return [:] }
    return owners
}()

func runTwiins(_ arguments: [String]) -> Data? {
    let tool = Process()
    tool.executableURL = twiinsTool
    tool.arguments = arguments
    let output = Pipe()
    tool.standardOutput = output
    tool.standardError = FileHandle.nullDevice
    guard (try? tool.run()) != nil else { return nil }
    let data = output.fileHandleForReading.readDataToEndOfFile()
    tool.waitUntilExit()
    return tool.terminationStatus == 0 ? data : nil
}

func route(for scheme: String) -> Route? {
    runTwiins(["route", "--scheme", scheme]).flatMap { try? JSONDecoder().decode(Route.self, from: $0) }
}

func currentHandler(of scheme: String) -> String? {
    guard let probe = URL(string: "\(scheme)://probe"),
          let app = NSWorkspace.shared.urlForApplication(toOpen: probe)
    else { return nil }
    return Bundle(url: app)?.bundleIdentifier
}

func setHandler(of scheme: String, to bundleId: String) -> Bool {
    LSSetDefaultHandlerForURLScheme(scheme as CFString, bundleId as CFString) == noErr
}

func runCommandLineMode(_ mode: String) -> Never {
    switch mode {
    case "--register":
        LSRegisterURL(Bundle.main.bundleURL as CFURL, true)
        let failed = schemeOwners.keys.filter { !setHandler(of: $0, to: helperBundleId) }
        print(failed.isEmpty
            ? "Twiins now receives these links: \(schemeOwners.keys.sorted().joined(separator: ", "))"
            : "macOS refused the change for: \(failed.joined(separator: ", "))")
        exit(failed.isEmpty ? 0 : 1)
    case "--restore":
        let failed = schemeOwners.filter { !setHandler(of: $0.key, to: $0.value) }.keys
        print(failed.isEmpty ? "Links go straight to their apps again" : "macOS refused the change for: \(failed.joined(separator: ", "))")
        exit(failed.isEmpty ? 0 : 1)
    case "--status":
        for scheme in schemeOwners.keys.sorted() {
            let handledByTwiins = currentHandler(of: scheme) == helperBundleId
            print("\(scheme): \(handledByTwiins ? "handled by Twiins" : "goes straight to the app")")
        }
        exit(0)
    case "--share-keychain":
        shareKeychain(Array(CommandLine.arguments.dropFirst(2)))
    default:
        print("usage: twiins-link-helper [--register | --restore | --status | --share-keychain]")
        exit(2)
    }
}

func deliver(_ link: String, to pid: Int32) {
    let openUrlEvent = NSAppleEventDescriptor(
        eventClass: AEEventClass(kInternetEventClass),
        eventID: AEEventID(kAEGetURL),
        targetDescriptor: NSAppleEventDescriptor(processIdentifier: pid),
        returnID: AEReturnID(kAutoGenerateReturnID),
        transactionID: AETransactionID(kAnyTransactionID)
    )
    openUrlEvent.setParam(NSAppleEventDescriptor(string: link), forKeyword: keyDirectObject)
    _ = try? openUrlEvent.sendEvent(options: .noReply, timeout: 5)
    NSRunningApplication(processIdentifier: pid)?.activate(options: [])
}

func handOverToOwner(_ link: URL, scheme: String) {
    guard let owner = schemeOwners[scheme],
          let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: owner)
    else { return }
    NSWorkspace.shared.open([link], withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration())
}

func choose(among candidates: [Candidate], texts: ChooserTexts) -> Candidate? {
    NSApp.activate(ignoringOtherApps: true)
    let chooser = NSAlert()
    chooser.messageText = texts.title
    chooser.informativeText = texts.detail
    for candidate in candidates {
        chooser.addButton(withTitle: candidate.label)
    }
    let cancel = chooser.addButton(withTitle: texts.cancel)
    cancel.keyEquivalent = "\u{1b}"
    let picked = chooser.runModal().rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
    return candidates.indices.contains(picked) ? candidates[picked] : nil
}

func openFallbackAndWait(accountId: String, scheme: String) -> Candidate? {
    guard runTwiins(["open", accountId]) != nil else { return nil }
    for _ in 0..<30 {
        Thread.sleep(forTimeInterval: 1)
        if let started = route(for: scheme)?.candidates.first(where: { $0.account_id == accountId }) {
            // The app needs a moment after its process appears before it accepts links.
            Thread.sleep(forTimeInterval: 4)
            return started
        }
    }
    return nil
}

final class HelperDelegate: NSObject, NSApplicationDelegate {
    private var handlingLink = false

    func applicationWillFinishLaunching(_ notification: Notification) {
        NSAppleEventManager.shared().setEventHandler(
            self,
            andSelector: #selector(handleOpenUrl(_:reply:)),
            forEventClass: AEEventClass(kInternetEventClass),
            andEventID: AEEventID(kAEGetURL)
        )
        DispatchQueue.main.asyncAfter(deadline: .now() + 10) { [weak self] in
            if self?.handlingLink == false { NSApp.terminate(nil) }
        }
    }

    @objc func handleOpenUrl(_ event: NSAppleEventDescriptor, reply: NSAppleEventDescriptor) {
        handlingLink = true
        defer { NSApp.terminate(nil) }
        guard let link = event.paramDescriptor(forKeyword: keyDirectObject)?.stringValue,
              let url = URL(string: link),
              let scheme = url.scheme
        else { return }
        guard let route = route(for: scheme) else {
            handOverToOwner(url, scheme: scheme)
            return
        }
        switch route.candidates.count {
        case 0:
            if let fallback = route.fallback_account_id,
               let started = openFallbackAndWait(accountId: fallback, scheme: scheme) {
                deliver(link, to: started.pid)
            } else {
                handOverToOwner(url, scheme: scheme)
            }
        case 1:
            deliver(link, to: route.candidates[0].pid)
        default:
            if let chosen = choose(among: route.candidates, texts: route.texts) {
                deliver(link, to: chosen.pid)
            }
        }
    }
}

if CommandLine.arguments.count > 1, CommandLine.arguments[1].hasPrefix("--") {
    runCommandLineMode(CommandLine.arguments[1])
}

let app = NSApplication.shared
let delegate = HelperDelegate()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
