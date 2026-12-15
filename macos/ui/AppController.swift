import AppKit
import SwiftUI
import AVFoundation
import ApplicationServices
import ServiceManagement

@MainActor
final class AppController: NSObject, NSApplicationDelegate, ObservableObject {
    enum Phase { case idle, requesting, recording, processing }

    @Published private(set) var phase = Phase.idle
    @Published private(set) var message = "ready"
    @Published private(set) var clock = "0:00"
    @Published private(set) var shortcutAvailable = true
    @Published private(set) var shortcutConflict = false
    @Published private(set) var trusted = false
    @Published private(set) var hitLimit = false
    @Published private(set) var lastText = ""
    @Published private(set) var devices: [Capture.Input] = []
    @Published private(set) var loginProblem = false
    @Published var wantsLogin = false
    @Published var draft = DesktopPreferences()
    private var saved = DesktopPreferences()
    private var loginRegistered = false
    private var utterance = UUID()
    private var speechLanguage = "auto"

    private let mode: LaunchMode
    private var status: NSStatusItem?
    private var settings: NSWindow?
    private var lastPanel: NSPanel?
    private var floating: FloatingMic?
    private var shortcut: DictationShortcut?
    private var deviceObservers: [NSObjectProtocol] = []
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
    var missingDevice: Bool {
        !draft.deviceID.isEmpty && !devices.contains { $0.id == draft.deviceID }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        switch mode {
        case .normal:
            saved = .load()
            draft = saved
            // Preserve fresh-install defaults after the welcome flag changes.
            UserDefaults.standard.set(saved.shortcut.rawValue, forKey: "EVoice.shortcut")
            shortcut = makeShortcut(saved.shortcut)
            shortcutAvailable = shortcut != nil
            status = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            for event in [AVCaptureDevice.wasConnectedNotification, AVCaptureDevice.wasDisconnectedNotification] {
                let observer = NotificationCenter.default.addObserver(forName: event, object: nil, queue: .main) {
                    [weak self] _ in
                    DispatchQueue.main.async {
                        guard let self, self.settings?.isVisible == true else { return }
                        self.devices = Capture.devices()
                    }
                }
                deviceObservers.append(observer)
            }
            floating = FloatingMic(toggle: { [weak self] in self?.toggle() },
                                   menu: { [weak self] in self?.makeMenu() ?? NSMenu() },
                                   quit: { [weak self] in self?.quit() })
            refresh()
            floating?.show()
            if !UserDefaults.standard.bool(forKey: "EVoice.welcomeShown") || !shortcutAvailable {
                showSettings()
                UserDefaults.standard.set(true, forKey: "EVoice.welcomeShown")
            }
        case .check(let image):
            if image == nil { checkDesktop() }
            let menu = makeMenu()
            let window = makeWindow()
            settings = window
            guard menu.items.count >= 9, L10n.validate(), (try? Capture.selfTest()) == true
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
                    do {
                        try data.write(to: image, options: .atomic)
                        try FloatingMic.previewPNG(to: image.deletingLastPathComponent().appendingPathComponent("mic.png"))
                    } catch { fail("Unable to write previews") }
                }
                print("SMOKE_OK locales=\(L10n.languages.count) menu=\(menu.items.count) pcm16=16000")
                exit(0)
            }
        }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        guard case .normal = mode, settings?.isVisible == true else { return }
        refreshInputs()
        refreshLogin(reset: false)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        showSettings()
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        utterance = UUID()
        timer?.invalidate()
        if phase == .recording { capture?.cancel() }
        capture?.removeFiles()
        for observer in deviceObservers { NotificationCenter.default.removeObserver(observer) }
        deviceObservers.removeAll()
        floating?.shutdown()
        shortcut = nil
    }

    private func makeShortcut(_ choice: ShortcutChoice) -> DictationShortcut? {
        DictationShortcut(choice, sharing: shortcut) { [weak self] in self?.toggle() }
    }

    private func makeWindow() -> NSWindow {
        let content = NSHostingView(rootView: SettingsView(model: self))
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: content.fittingSize),
                              styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.title = "E-Voice · " + L10n.text("settings")
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.appearance = NSAppearance(named: .aqua)
        window.isReleasedWhenClosed = false
        window.isRestorable = false
        window.contentView = content
        window.center()
        return window
    }

    private func refreshInputs() {
        trusted = AXIsProcessTrusted()
        devices = Capture.devices()
    }

    private func refreshLogin(reset: Bool) {
        let current = SMAppService.mainApp.status
        let edited = wantsLogin != loginRegistered
        loginRegistered = current == .enabled || current == .requiresApproval
        loginProblem = current == .requiresApproval
        if reset || !edited { wantsLogin = loginRegistered }
    }

    func openLoginSettings() { SMAppService.openSystemSettingsLoginItems() }

    @objc func showSettings() {
        guard case .normal = mode else { return }
        let reset = settings?.isVisible != true
        if reset {
            draft = saved
            shortcutConflict = false
        }
        refreshInputs()
        refreshLogin(reset: reset)
        if settings == nil { settings = makeWindow() }
        NSApp.activate(ignoringOtherApps: true)
        settings?.deminiaturize(nil)
        settings?.makeKeyAndOrderFront(nil)
    }

    func closeSettings() { settings?.close() }

    func chooseShortcut(_ choice: ShortcutChoice) {
        draft.shortcut = choice
        shortcutConflict = false
    }

    func saveSettings() {
        guard case .normal = mode, phase == .idle, !missingDevice else { return }
        // Retain the active shortcut until the new one is known to be usable.
        var candidate = shortcut
        if draft.shortcut != saved.shortcut || shortcut == nil {
            candidate = makeShortcut(draft.shortcut)
            if candidate == nil && draft.shortcut != saved.shortcut {
                shortcutConflict = true
                return
            }
        }
        if wantsLogin != loginRegistered {
            do {
                if wantsLogin { try SMAppService.mainApp.register() }
                else { try SMAppService.mainApp.unregister() }
                refreshLogin(reset: false)
                guard wantsLogin == loginRegistered else {
                    loginProblem = true
                    return
                }
            } catch {
                loginProblem = true
                return
            }
        }
        shortcut = candidate
        shortcutAvailable = candidate != nil
        shortcutConflict = false
        saved = draft
        saved.persist()
        refresh()
        if !saved.autoHide { showMic() }
        if !loginProblem && shortcutAvailable { closeSettings() }
    }

    @objc func showMic() { floating?.show() }
    @objc private func quit() { NSApp.terminate(nil) }

    @objc private func switchTriple() {
        saved.tripleClick.toggle()
        draft.tripleClick = saved.tripleClick
        saved.persist()
        refresh()
    }

    @objc private func switchHide() {
        saved.autoHide.toggle()
        draft.autoHide = saved.autoHide
        saved.persist()
        refresh()
        if !saved.autoHide { showMic() }
    }

    @objc func openPrivacy() {
        let pane = message == "micError" ? "Microphone" : "Accessibility"
        if pane == "Accessibility", draft.paste, !AXIsProcessTrusted() {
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
            button.keyEquivalentModifierMask = saved.shortcut.modifiers
        }
        if phase == .recording { _ = item(L10n.text("cancel"), #selector(cancel), key: ".") }
        if message == "micError" { _ = item(L10n.text("openMicrophone"), #selector(openPrivacy)) }
        _ = item(L10n.text("showMic"), #selector(showMic))
        item(L10n.text("tripleClick"), #selector(switchTriple)).state = saved.tripleClick ? .on : .off
        item(L10n.text("autoHide"), #selector(switchHide)).state = saved.autoHide ? .on : .off
        menu.addItem(.separator())
        item(L10n.text("lastText"), #selector(showLastText)).isEnabled = !lastText.isEmpty
        _ = item(L10n.text("settings") + "…", #selector(showSettings), key: ",")
        _ = item(L10n.text("quit"), #selector(quit), key: "q")
        return menu
    }

    private func refresh() {
        settings?.title = "E-Voice · " + L10n.text("settings")
        lastPanel?.title = L10n.text("lastText")
        floating?.update(phase: phase, tripleClick: saved.tripleClick, autoHide: saved.autoHide)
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

    @objc func toggle() { toggleRecording(using: saved) }
    func tryInput() { toggleRecording(using: draft) }

    private func toggleRecording(using selection: DesktopPreferences) {
        guard case .normal = mode, canToggle else { return }
        if phase == .recording {
            finish()
            return
        }
        hitLimit = false
        utterance = UUID()
        lastPanel?.orderOut(nil)
        destination = saved.paste ? PasteDestination() : nil
        speechLanguage = selection.speechLanguage
        transition(.requesting, "permission")
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: begin(deviceID: selection.deviceID)
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .audio) { [weak self] allowed in
                DispatchQueue.main.async {
                    if allowed { self?.begin(deviceID: selection.deviceID) } else { self?.problem("micError") }
                }
            }
        default: problem("micError")
        }
    }

    private func begin(deviceID: String) {
        let token = utterance
        Task { @MainActor [weak self] in
            do {
                let recorder = try await Task.detached(priority: .userInitiated) {
                    try Capture(deviceID: deviceID)
                }.value
                guard let self, self.utterance == token, self.phase == .requesting else {
                    recorder.cancel()
                    return
                }
                self.capture = recorder
                self.clock = "0:00"
                self.started = ProcessInfo.processInfo.systemUptime
                let tick = Timer(timeInterval: 0.25, target: self, selector: #selector(AppController.updateClock(_:)),
                                 userInfo: nil, repeats: true)
                RunLoop.main.add(tick, forMode: .common)
                self.timer = tick
                self.transition(.recording, "recording")
            } catch { self?.problem("audioError") }
        }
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
        if phase == .recording { capture?.cancel() }
        capture = nil
        destination = nil
    }

    private func problem(_ text: String) {
        cleanup()
        transition(.idle, text)
        if text == "micError" || text == "audioError" { showSettings() }
    }

    private func finish() {
        guard let capture, phase == .recording else { return }
        timer?.invalidate()
        timer = nil
        capture.stop()
        transition(.processing, "working")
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

    @objc func showLastText() {
        guard case .normal = mode, !lastText.isEmpty else { return }
        if lastPanel == nil {
            let content = NSHostingView(rootView: LastTextView(model: self))
            let panel = NSPanel(contentRect: NSRect(origin: .zero, size: content.fittingSize),
                                styleMask: [.titled, .closable, .nonactivatingPanel],
                                backing: .buffered, defer: false)
            panel.title = L10n.text("lastText")
            panel.isReleasedWhenClosed = false
            panel.isRestorable = false
            panel.isFloatingPanel = true
            panel.level = .floating
            panel.becomesKeyOnlyIfNeeded = true
            panel.hidesOnDeactivate = false
            panel.contentView = content
            panel.center()
            lastPanel = panel
        }
        lastPanel?.orderFrontRegardless()
    }

    func closeLastText() { lastPanel?.close() }

    func copyLastText() {
        guard case .normal = mode, !lastText.isEmpty else { return }
        let copied = writeLastText(to: .general)
        if phase == .idle { transition(.idle, copied ? "copied" : "clipboardError") }
        if copied { closeLastText() }
    }

    private func writeLastText(to board: NSPasteboard) -> Bool {
        guard !lastText.isEmpty else { return false }
        board.clearContents()
        return board.setString(lastText, forType: .string)
    }

    // No microphone, login item, global mouse monitor, permission prompts or
    // general clipboard during CI. Exercise both registrations and recovery.
    private func checkDesktop() {
        let defaults = DesktopPreferences()
        guard defaults.tripleClick, defaults.autoHide, !defaults.paste, defaults.deviceID.isEmpty,
              defaults.uiLanguage == "auto", defaults.speechLanguage == "auto",
              Bundle.main.image(forResource: "EVECTUM") != nil,
              defaults.shortcut == .controlOption, ShortcutChoice.allCases.count == 2,
              FloatingMic.selfTest() else { fail("Desktop defaults or microphone panel failed") }
        // A changed device, shortcut or language must not leak into the live
        // settings until Save. Never write into the user's defaults in CI.
        draft.deviceID = "nonexistent-test-input"
        draft.speechLanguage = "ro"
        chooseShortcut(.controlShift)
        guard missingDevice, saved == defaults, draft != saved else { fail("Settings draft isolation failed") }
        draft = defaults
        guard !missingDevice else { fail("System microphone fallback failed") }
        print("FLOATING_MIC_OK")
        for choice in ShortcutChoice.allCases {
            guard let registered = makeShortcut(choice) else { fail("Could not register " + choice.title) }
            shortcut = registered
        }
        shortcut = nil
        let privateBoard = NSPasteboard.withUniqueName()
        defer { privateBoard.releaseGlobally() }
        let sample = "Bună ziua. Hello. Привет."
        commit(sample, board: privateBoard)
        let field = NSTextView(frame: NSRect(x: 0, y: 0, width: 360, height: 50))
        field.isRichText = false
        guard message == "copied", lastText == sample, field.readSelection(from: privateBoard),
              field.string == sample else { fail("Local text insertion failed") }
        privateBoard.clearContents()
        guard writeLastText(to: privateBoard), privateBoard.string(forType: .string) == sample
        else { fail("Last text recovery failed") }
        commit("", board: privateBoard)
        guard message == "empty", lastText == sample, privateBoard.string(forType: .string) == sample
        else { fail("Empty input changed prior text") }
        print("DESKTOP_OK hotkey=registered pasteboard=private textview=matched")
        print("CONTROLS_OK shortcut=2 lastText=matched floating=ok")
        lastText = ""
        transition(.idle, "ready")
    }

    private func commit(_ text: String, board: NSPasteboard) {
        guard !text.isEmpty else { problem("empty"); return }
        lastText = text // RAM only, never serialized to preferences.
        guard writeLastText(to: board) else {
            problem("clipboardError")
            showLastText()
            return
        }
        let target = destination
        let requested = saved.paste && target?.requestPaste(changeCount: board.changeCount) == true
        cleanup()
        transition(.idle, requested ? "pasteSent" : "copied")
        guard case .normal = mode else { return }
        guard requested, let target else {
            if settings?.isVisible != true || NSApp.isActive == false { showLastText() }
            return
        }
        let token = utterance
        let count = text.utf16.count
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
            guard let self, self.utterance == token, self.phase == .idle,
                  !target.caretMoved(afterUTF16Count: count) else { return }
            self.showLastText()
        }
    }
}
