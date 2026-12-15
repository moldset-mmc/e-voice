import AppKit
import ApplicationServices
import Carbon

enum ShortcutChoice: String, CaseIterable {
    case controlOption, controlShift

    var title: String {
        self == .controlOption ? "Ctrl+Option+Space" : "Ctrl+Shift+Space"
    }

    var modifiers: NSEvent.ModifierFlags {
        self == .controlOption ? [.control, .option] : [.control, .shift]
    }

    var carbonModifiers: UInt32 {
        self == .controlOption ? UInt32(controlKey | optionKey) : UInt32(controlKey | shiftKey)
    }

    var identifier: UInt32 { self == .controlOption ? 1 : 2 }
}

struct DesktopPreferences: Equatable {
    var uiLanguage = "auto"
    var speechLanguage = "auto"
    var deviceID = ""
    var shortcut = ShortcutChoice.controlOption
    var tripleClick = true
    var autoHide = true
    var paste = false

    static func load() -> Self {
        let defaults = UserDefaults.standard
        var result = Self()
        result.uiLanguage = L10n.language
        if let saved = defaults.string(forKey: "EVoice.speechLanguage"), L10n.languages.contains(saved) {
            result.speechLanguage = saved
        }
        result.deviceID = defaults.string(forKey: "EVoice.deviceID") ?? ""
        if let raw = defaults.string(forKey: "EVoice.shortcut"), let value = ShortcutChoice(rawValue: raw) {
            result.shortcut = value
        } else if defaults.bool(forKey: "EVoice.welcomeShown") {
            // Preserve the shortcut on upgrades from the earlier Mac app.
            result.shortcut = .controlShift
        }
        result.tripleClick = defaults.object(forKey: "EVoice.tripleClick") as? Bool ?? true
        result.autoHide = defaults.object(forKey: "EVoice.autoHide") as? Bool ?? true
        result.paste = defaults.bool(forKey: "EVoice.paste")
        return result
    }

    func persist() {
        let defaults = UserDefaults.standard
        L10n.language = uiLanguage
        defaults.set(speechLanguage, forKey: "EVoice.speechLanguage")
        defaults.set(deviceID, forKey: "EVoice.deviceID")
        defaults.set(shortcut.rawValue, forKey: "EVoice.shortcut")
        defaults.set(tripleClick, forKey: "EVoice.tripleClick")
        defaults.set(autoHide, forKey: "EVoice.autoHide")
        defaults.set(paste, forKey: "EVoice.paste")
    }
}

/// During a shortcut change, both registrations share one Carbon handler.
/// The existing shortcut remains usable if either registration or Save fails.
final class DictationShortcut {
    private final class Handler {
        private var reference: EventHandlerRef?
        private let action: () -> Void

        init?(_ action: @escaping () -> Void) {
            self.action = action
            var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard),
                                     eventKind: UInt32(kEventHotKeyReleased))
            let result = InstallEventHandler(GetApplicationEventTarget(), { _, event, pointer in
                guard let pointer, let event else { return OSStatus(eventNotHandledErr) }
                let listener = Unmanaged<Handler>.fromOpaque(pointer).takeUnretainedValue()
                var token = EventHotKeyID()
                let status = GetEventParameter(event, EventParamName(kEventParamDirectObject),
                                               EventParamType(typeEventHotKeyID), nil,
                                               MemoryLayout<EventHotKeyID>.size, nil, &token)
                guard status == noErr, token.signature == 0x45564F49,
                      ShortcutChoice.allCases.contains(where: { $0.identifier == token.id })
                else { return OSStatus(eventNotHandledErr) }
                DispatchQueue.main.async { [weak listener] in listener?.action() }
                return noErr
            }, 1, &spec, Unmanaged.passUnretained(self).toOpaque(), &reference)
            guard result == noErr else { return nil }
        }

        deinit {
            if let reference { RemoveEventHandler(reference) }
        }
    }

    private let handler: Handler
    private var key: EventHotKeyRef?

    init?(_ choice: ShortcutChoice, sharing current: DictationShortcut?, action: @escaping () -> Void) {
        guard let listener = current?.handler ?? Handler(action) else { return nil }
        handler = listener
        let identifier = EventHotKeyID(signature: 0x45564F49, id: choice.identifier)
        guard RegisterEventHotKey(UInt32(kVK_Space), choice.carbonModifiers, identifier,
                                  GetApplicationEventTarget(), 0, &key) == noErr else { return nil }
    }

    deinit {
        if let key { UnregisterEventHotKey(key) }
    }
}

/// Keep a reference to the focused *field*, without reading its contents.
/// Falling back to the clipboard is safer than redirecting a paste.
@MainActor
struct PasteDestination {
    let app: NSRunningApplication
    let field: AXUIElement
    private let selection: CFRange

    private static func selectedRange(of field: AXUIElement) -> CFRange? {
        var raw: CFTypeRef?
        guard AXUIElementCopyAttributeValue(field, kAXSelectedTextRangeAttribute as CFString, &raw) == .success,
              let raw, CFGetTypeID(raw) == AXValueGetTypeID() else { return nil }
        let value = raw as! AXValue
        var range = CFRange(location: 0, length: 0)
        guard AXValueGetType(value) == .cfRange, AXValueGetValue(value, .cfRange, &range),
              range.location >= 0, range.length >= 0 else { return nil }
        return range
    }

    private static func focusedField(of app: NSRunningApplication) -> AXUIElement? {
        guard AXIsProcessTrusted(), !IsSecureEventInputEnabled(),
              app.processIdentifier != ProcessInfo.processInfo.processIdentifier,
              !app.isTerminated, app.isActive,
              NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier
        else { return nil }
        let application = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(application, 0.15)
        func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
            var value: CFTypeRef?
            guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else { return nil }
            return value
        }
        guard let value = attribute(application, kAXFocusedUIElementAttribute),
              CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        let field = value as! AXUIElement
        AXUIElementSetMessagingTimeout(field, 0.15)
        guard let role = attribute(field, kAXRoleAttribute) as? String,
              ["AXTextField", "AXTextArea", "AXComboBox"].contains(role),
              attribute(field, kAXSubroleAttribute) as? String != "AXSecureTextField"
        else { return nil }
        return field
    }

    init?() {
        guard let target = NSWorkspace.shared.frontmostApplication,
              let textField = Self.focusedField(of: target),
              let range = Self.selectedRange(of: textField) else { return nil }
        selection = range
        app = target
        field = textField
    }

    func requestPaste(changeCount: Int) -> Bool {
        guard let current = Self.focusedField(of: app), CFEqual(field, current),
              let range = Self.selectedRange(of: current),
              range.location == selection.location, range.length == selection.length,
              let source = CGEventSource(stateID: .privateState),
              let down = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(kVK_ANSI_V), keyDown: true),
              let up = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(kVK_ANSI_V), keyDown: false),
              NSPasteboard.general.changeCount == changeCount, app.isActive, !IsSecureEventInputEnabled()
        else { return false }
        down.flags = .maskCommand
        up.flags = .maskCommand
        down.postToPid(app.processIdentifier)
        up.postToPid(app.processIdentifier)
        return true
    }

    // Never read the text in the destination. The caret is a best-effort
    // acknowledgement. A missing or ambiguous update exposes manual recovery.
    func caretMoved(afterUTF16Count count: Int) -> Bool {
        guard count > 0, selection.location <= Int.max - count,
              let current = Self.focusedField(of: app), CFEqual(field, current),
              let range = Self.selectedRange(of: current) else { return false }
        return range.length == 0 && range.location == selection.location + count
    }
}
