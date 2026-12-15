import AppKit
import ApplicationServices
import Carbon

/// Carbon registers exactly one combination. It requires no global key logger,
/// event tap or Input Monitoring permission. Toggle on key-up to avoid repeats.
final class DictationShortcut {
    static let label = "⌃ ⇧ ␣"
    private var handler: EventHandlerRef?
    private var key: EventHotKeyRef?
    private let action: () -> Void
    private let identifier = EventHotKeyID(signature: 0x45564F49, id: 1)

    init?(_ action: @escaping () -> Void) {
        self.action = action
        var eventSpec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard),
                                      eventKind: UInt32(kEventHotKeyReleased))
        let target = GetApplicationEventTarget()
        let result = InstallEventHandler(target, { _, event, pointer in
            guard let pointer, let event else { return OSStatus(eventNotHandledErr) }
            let listener = Unmanaged<DictationShortcut>.fromOpaque(pointer).takeUnretainedValue()
            var token = EventHotKeyID()
            let status = GetEventParameter(event, EventParamName(kEventParamDirectObject),
                                           EventParamType(typeEventHotKeyID), nil,
                                           MemoryLayout<EventHotKeyID>.size, nil, &token)
            guard status == noErr, token.signature == listener.identifier.signature,
                  token.id == listener.identifier.id else { return OSStatus(eventNotHandledErr) }
            DispatchQueue.main.async { listener.action() }
            return noErr
        }, 1, &eventSpec, Unmanaged.passUnretained(self).toOpaque(), &handler)
        guard result == noErr else { return nil }
        guard RegisterEventHotKey(UInt32(kVK_Space), UInt32(controlKey | shiftKey),
                                  identifier, target, 0, &key) == noErr else { return nil }
    }

    deinit {
        if let key { UnregisterEventHotKey(key) }
        if let handler { RemoveEventHandler(handler) }
    }
}

/// Keep a reference to the focused *field*, without reading its contents.
/// Falling back to the clipboard is safer than redirecting a paste.
@MainActor
struct PasteDestination {
    let app: NSRunningApplication
    let field: AXUIElement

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
              let textField = Self.focusedField(of: target) else { return nil }
        app = target
        field = textField
    }

    func requestPaste(changeCount: Int) -> Bool {
        guard let current = Self.focusedField(of: app), CFEqual(field, current),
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
}
