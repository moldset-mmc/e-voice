import AppKit
import SwiftUI
import AVFoundation
import ApplicationServices

@MainActor
final class AppController: NSObject, NSApplicationDelegate, ObservableObject {
    enum Phase { case idle, requesting, recording, processing }

    @Published private(set) var phase = Phase.idle
    @Published private(set) var message = "ready"
    @Published private(set) var clock = "0:00"
    @Published private(set) var shortcutAvailable = true
    @Published private(set) var trusted = false
    @Published private(set) var hitLimit = false
    @Published var uiLanguage = L10n.language {
        didSet {
            L10n.language = uiLanguage
            refresh()
        }
    }
    @Published var speechLanguage: String = {
        let saved = UserDefaults.standard.string(forKey: "EVoice.speechLanguage") ?? "auto"
        return L10n.languages.contains(saved) ? saved : "auto"
    }() {
        didSet { UserDefaults.standard.set(speechLanguage, forKey: "EVoice.speechLanguage") }
    }
    @Published var paste = UserDefaults.standard.bool(forKey: "EVoice.paste") {
        didSet {
            UserDefaults.standard.set(paste, forKey: "EVoice.paste")
            if !paste { destination = nil }
            refreshTrust()
        }
    }

    private let mode: LaunchMode
    private var status: NSStatusItem?
    private var settings: NSWindow?
    private var shortcut: DictationShortcut?
    private var capture: Capture?
    private var destination: PasteDestination?
    private var timer: Timer?
    private var started = ProcessInfo.processInfo.systemUptime

    init(mode: LaunchMode) {
        self.mode = mode
        super.init()
    }

    var statusText: String { L10n.text(message) }
    var toggleText: String { L10n.text(phase == .recording ? "stop" : "start") }
    var canToggle: Bool { phase == .idle || phase == .recording }
    var hasError: Bool { ["audioError", "micError", "engineError", "clipboardError", "empty"].contains(message) }

    func applicationDidFinishLaunching(_ notification: Notification) {
        switch mode {
        case .normal:
            shortcut = DictationShortcut { [weak self] in self?.toggle() }
            shortcutAvailable = shortcut != nil
            status = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            refresh()
            if !UserDefaults.standard.bool(forKey: "EVoice.welcomeShown") || !shortcutAvailable {
                showSettings()
                UserDefaults.standard.set(true, forKey: "EVoice.welcomeShown")
            }
        case .check(let image):
            if image == nil { checkDesktop() }
            let menu = makeMenu()
            let window = makeWindow()
            settings = window
            guard menu.items.count >= 5, L10n.validate(), (try? Capture.selfTest()) == true
            else { fail("Menu, localization or PCM validation failed") }
            if image != nil { window.orderFrontRegardless() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.45) {
                guard let view = window.contentView, view.bounds.width > 100, view.bounds.height > 100
                else { fail("Missing settings view") }
                if let image {
                    view.layoutSubtreeIfNeeded()
                    view.displayIfNeeded()
                    guard let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds)
                    else { fail("Unable to allocate preview") }
                    view.cacheDisplay(in: view.bounds, to: bitmap)
                    guard let data = bitmap.representation(using: .png, properties: [:])
                    else { fail("Unable to encode preview") }
                    do { try data.write(to: image, options: .atomic) }
                    catch { fail("Unable to write preview") }
                }
                print("SMOKE_OK locales=\(L10n.languages.count) menu=\(menu.items.count) pcm16=16000")
                exit(0)
            }
        }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        if case .normal = mode { refreshTrust() }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        showSettings()
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        timer?.invalidate()
        if phase == .recording { capture?.stop() }
        capture?.removeFiles()
        shortcut = nil
    }

    private func makeWindow() -> NSWindow {
        let content = NSHostingView(rootView: SettingsView(model: self))
        let size = content.fittingSize
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: size),
                              styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.title = "E-Voice · " + L10n.text("settings")
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isReleasedWhenClosed = false
        window.contentView = content
        window.center()
        return window
    }

    @objc func showSettings() {
        refreshTrust()
        if settings == nil { settings = makeWindow() }
        NSApp.activate(ignoringOtherApps: true)
        settings?.makeKeyAndOrderFront(nil)
    }

    func closeSettings() { settings?.close() }
    @objc private func quit() { NSApp.terminate(nil) }

    private func refreshTrust() {
        trusted = paste && AXIsProcessTrusted()
        resizeSettings()
    }

    private func resizeSettings() {
        guard let window = settings else { return }
        DispatchQueue.main.async {
            guard let content = window.contentView else { return }
            let desired = content.fittingSize
            if abs(content.bounds.height - desired.height) > 1 {
                window.setContentSize(desired)
            }
        }
    }

    @objc func openPrivacy() {
        let pane = message == "micError" ? "Microphone" : "Accessibility"
        if pane == "Accessibility", paste, !AXIsProcessTrusted() {
            // Ask only after a direct click. This also registers the bundle
            // in the macOS list where the user can grant or revoke access.
            let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
            _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)
        }
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_" + pane) {
            NSWorkspace.shared.open(url)
        }
    }

    private func makeMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        func item(_ title: String, _ action: Selector?, key: String = "") -> NSMenuItem {
            let row = NSMenuItem(title: title, action: action, keyEquivalent: key)
            row.target = self
            row.isEnabled = action != nil
            menu.addItem(row)
            return row
        }
        _ = item("E-Voice   ·   " + statusText, nil)
        if hitLimit { _ = item(L10n.text("limit"), nil) }
        menu.addItem(.separator())
        let button = item(toggleText, #selector(toggle))
        button.isEnabled = canToggle
        if shortcutAvailable {
            button.keyEquivalent = " "
            button.keyEquivalentModifierMask = [.control, .shift]
        }
        if phase == .recording { _ = item(L10n.text("cancel"), #selector(cancel), key: ".") }
        if message == "micError" { _ = item(L10n.text("openMicrophone"), #selector(openPrivacy)) }
        menu.addItem(.separator())
        _ = item(L10n.text("settings") + "…", #selector(showSettings), key: ",")
        _ = item(L10n.text("quit"), #selector(quit), key: "q")
        return menu
    }

    private func refresh() {
        if let window = settings { window.title = "E-Voice · " + L10n.text("settings") }
        resizeSettings()
        guard let status, let button = status.button else { return }
        let glyph: String
        switch phase {
        case .recording: glyph = "record.circle.fill"
        case .processing, .requesting: glyph = "ellipsis.circle"
        case .idle:
            glyph = hasError ? "exclamationmark.triangle" :
                (message == "ready" ? "waveform" : "checkmark.circle")
        }
        button.image = NSImage(systemSymbolName: glyph, accessibilityDescription: "E-Voice")
        button.imagePosition = .imageLeading
        button.contentTintColor = phase == .recording ? .systemRed : nil
        button.title = phase == .recording ? " " + clock : ""
        button.toolTip = "E-Voice · " + statusText
        button.setAccessibilityLabel("E-Voice · " + statusText)
        status.menu = makeMenu()
    }

    private func transition(_ next: Phase, _ text: String) {
        phase = next
        message = text
        refresh()
    }

    @objc func toggle() {
        guard canToggle else { return }
        if phase == .recording {
            finish()
            return
        }
        hitLimit = false
        destination = paste ? PasteDestination() : nil
        transition(.requesting, "permission")
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: begin()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .audio) { [weak self] allowed in
                DispatchQueue.main.async {
                    if allowed { self?.begin() } else { self?.problem("micError") }
                }
            }
        default: problem("micError")
        }
    }

    private func begin() {
        do {
            capture = try Capture()
            clock = "0:00"
            started = ProcessInfo.processInfo.systemUptime
            let tick = Timer(timeInterval: 0.25, target: self, selector: #selector(updateClock(_:)),
                             userInfo: nil, repeats: true)
            RunLoop.main.add(tick, forMode: .common)
            timer = tick
            transition(.recording, "recording")
        } catch { problem("audioError") }
    }

    @objc private func updateClock(_ timer: Timer) {
        guard let capture, phase == .recording else { return }
        let wall = ProcessInfo.processInfo.systemUptime - started
        if wall >= Double(Capture.maxSeconds) || (!capture.isRecording && wall >= Double(Capture.maxSeconds - 1)) {
            hitLimit = true
            finish()
            return
        }
        guard capture.isRecording else { problem("audioError"); return }
        let seconds = Int(capture.elapsed)
        let label = String(format: "%d:%02d", seconds / 60, seconds % 60)
        if label != clock {
            clock = label
            status?.button?.title = " " + label
        }
    }

    @objc func cancel() {
        guard phase == .recording else { return }
        cleanup()
        transition(.idle, "ready")
    }

    private func cleanup() {
        timer?.invalidate()
        timer = nil
        if phase == .recording { capture?.stop() }
        capture = nil
        destination = nil
    }

    private func problem(_ text: String) {
        cleanup()
        transition(.idle, text)
        if text == "micError" { showSettings() }
    }

    private func finish() {
        guard let capture, phase == .recording else { return }
        timer?.invalidate()
        timer = nil
        capture.stop()
        transition(.processing, "working")
        // Keep the stopped recorder and directory lifetime on MainActor.
        // Only immutable values cross into the decoding task.
        let language = speechLanguage
        let folder = capture.folder
        Task { @MainActor [weak self] in
            do {
                let text = try await Task.detached(priority: .userInitiated) {
                    try Capture.transcribe(folder: folder, language: language)
                }.value
                self?.commit(text, board: .general)
            } catch DictationError.engine(_) {
                self?.problem("engineError")
            } catch {
                self?.problem("audioError")
            }
        }
    }

    // Exercise AppKit in an isolated pasteboard. Do not read the user's
    // clipboard, send events to another process or request extra permissions.
    private func checkDesktop() {
        guard let registered = DictationShortcut(action: {}) else {
            fail("Could not register Control-Shift-Space")
        }
        let privateBoard = NSPasteboard.withUniqueName()
        defer { privateBoard.releaseGlobally() }
        let sample = "Bună ziua. Hello. Привет."
        commit(sample, board: privateBoard)
        let field = NSTextView(frame: NSRect(x: 0, y: 0, width: 360, height: 50))
        field.isRichText = false
        guard message == "copied", field.readSelection(from: privateBoard),
              field.string == sample else { fail("Local text insertion failed") }
        withExtendedLifetime(registered) {
            print("DESKTOP_OK hotkey=registered pasteboard=private textview=matched")
        }
        transition(.idle, "ready")
    }

    private func commit(_ text: String, board: NSPasteboard) {
        guard !text.isEmpty else { problem("empty"); return }
        board.clearContents()
        guard board.setString(text, forType: .string) else { problem("clipboardError"); return }
        let requested = paste && destination?.requestPaste(changeCount: board.changeCount) == true
        cleanup()
        transition(.idle, requested ? "pasteSent" : "copied")
    }
}
