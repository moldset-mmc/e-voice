import AppKit

/// A floating window must never take the insertion point away from a document.
@MainActor
private final class MicPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

@MainActor
private final class MicSurface: NSView {
    var onHover: ((Bool) -> Void)?
    override func mouseEntered(with event: NSEvent) { onHover?(true) }
    override func mouseExited(with event: NSEvent) { onHover?(false) }
}

/// Standard button target/action and accessibility, with vector artwork in
/// the original 2x Windows coordinates. No bitmap background or focus ring.
@MainActor
private final class MicButton: NSButton {
    enum Icon { case microphone, stop, wave, waiting, more, quit }
    var icon: Icon { didSet { needsDisplay = true } }
    var onPress: (() -> Void)?
    var onMenu: (() -> Void)?
    var onDrag: ((NSPoint, NSPoint) -> Void)?
    var onTracking: ((Bool) -> Void)?
    private var down: NSPoint?
    private var origin = NSPoint.zero
    private var moved = false

    init(_ icon: Icon, frame: NSRect) {
        self.icon = icon
        super.init(frame: frame)
        title = ""
        isBordered = false
        focusRingType = .none
        target = self
        action = #selector(press)
    }

    required init?(coder: NSCoder) { fatalError("Programmatic button") }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override var acceptsFirstResponder: Bool { false }
    @objc private func press() { if isEnabled { onPress?() } }

    func label(_ text: String) {
        toolTip = text
        setAccessibilityLabel(text)
    }

    override func rightMouseDown(with event: NSEvent) { onMenu?() }
    override func mouseDown(with event: NSEvent) {
        if event.modifierFlags.contains(.control) { onMenu?(); return }
        guard let window else { return }
        down = window.convertPoint(toScreen: event.locationInWindow)
        origin = window.frame.origin
        moved = false
        onTracking?(true)
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        guard let down, let window else { return }
        let p = window.convertPoint(toScreen: event.locationInWindow)
        let dx = p.x - down.x, dy = p.y - down.y
        guard moved || dx * dx + dy * dy >= 9 else { return }
        moved = true
        onDrag?(NSPoint(x: origin.x + dx, y: origin.y + dy), p)
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        guard down != nil else { return }
        down = nil
        onTracking?(false)
        needsDisplay = true
        let end = convert(event.locationInWindow, from: nil)
        if !moved && NSBezierPath(ovalIn: bounds).contains(end) { press() }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let c = NSGraphicsContext.current?.cgContext else { return }
        c.saveGState()
        defer { c.restoreGState() }
        c.translateBy(x: bounds.midX, y: bounds.midY)
        c.scaleBy(x: 0.5, y: isFlipped ? 0.5 : -0.5)
        func color(_ rgb: Int, _ alpha: CGFloat = 1) -> CGColor {
            NSColor(srgbRed: CGFloat((rgb >> 16) & 255) / 255,
                    green: CGFloat((rgb >> 8) & 255) / 255,
                    blue: CGFloat(rgb & 255) / 255, alpha: alpha).cgColor
        }
        func disk(_ r: CGFloat, _ fill: CGColor) {
            c.setFillColor(fill)
            c.fillEllipse(in: CGRect(x: -r, y: -r, width: 2*r, height: 2*r))
        }
        let small = icon == .more
        let ink = color(0x1C3037), snow = color(0xF3FAFE)
        if icon != .quit {
            let radius: CGFloat = small ? 24 : 53
            disk(radius, color(0xE5FBF9, 0.92))
            c.setStrokeColor(color(0x567478))
            c.setLineWidth(small ? 1.5 : 2.2)
            c.addArc(center: .zero, radius: radius, startAngle: -0.90, endAngle: 3.45, clockwise: false)
            c.strokePath()
            disk(small ? 20 : 45, color(0xB8EDE8))
            disk(small ? 19 : 43, color(small ? 0x5A6E72 : icon == .stop ? 0xA82F3B : 0x475E61))
        }
        if icon != .quit && down != nil && !moved { disk(small ? 19 : 43, color(0x000000, 0.2)) }

        switch icon {
        case .microphone:
            // Outer capsule, cradle and stand share the same dark keyline.
            let path = CGMutablePath()
            path.addRoundedRect(in: CGRect(x: -6.5, y: -20.5, width: 13, height: 23),
                                cornerWidth: 6.5, cornerHeight: 6.5)
            path.move(to: CGPoint(x: -14.5, y: 1))
            path.addCurve(to: CGPoint(x: 14.5, y: 1), control1: CGPoint(x: -14.5, y: 20),
                          control2: CGPoint(x: 14.5, y: 20))
            path.move(to: CGPoint(x: 0, y: 15))
            path.addLine(to: CGPoint(x: 0, y: 25))
            path.move(to: CGPoint(x: -8, y: 24.5))
            path.addLine(to: CGPoint(x: 8, y: 24.5))
            for width: CGFloat in [9, 5] {
                c.addPath(path)
                c.setStrokeColor(width == 9 ? ink : snow)
                c.setLineWidth(width)
                c.strokePath()
            }
        case .stop:
            c.setFillColor(snow)
            c.addPath(CGPath(roundedRect: CGRect(x: -16, y: -16, width: 32, height: 32),
                             cornerWidth: 5, cornerHeight: 5, transform: nil))
            c.fillPath()
        case .wave:
            c.setLineCap(.round)
            c.setLineWidth(5)
            c.setStrokeColor(snow)
            let halfHeights: [CGFloat] = [4, 11, 21, 8, 16, 10, 4]
            for (i, h) in halfHeights.enumerated() {
                let x = CGFloat(i - 3) * 8
                c.move(to: CGPoint(x: x, y: -h))
                c.addLine(to: CGPoint(x: x, y: h))
            }
            c.strokePath()
        case .waiting, .more:
            let scale: CGFloat = small ? 1 : 1.8
            for x: CGFloat in [-8, 0, 8] {
                c.saveGState()
                c.translateBy(x: x * scale, y: 0)
                disk(4 * scale, ink)
                disk(2.5 * scale, snow)
                c.restoreGState()
            }
        case .quit:
            c.setStrokeColor(color(0x000000))
            c.setLineCap(.round)
            c.setLineWidth(3.2)
            c.strokeLineSegments(between: [CGPoint(x: -9, y: -9), CGPoint(x: 9, y: 9),
                                           CGPoint(x: -9, y: 9), CGPoint(x: 9, y: -9)])
        }
    }
}

@MainActor
final class FloatingMic: NSObject {
    private struct Clicks {
        var count = 0
        var first = NSPoint.zero
        var last: TimeInterval = 0
        mutating func accept(_ point: NSPoint, time: TimeInterval, interval: TimeInterval) -> Bool {
            let dx = point.x - first.x, dy = point.y - first.y
            if count == 0 || time <= last || time - last > interval || dx * dx + dy * dy > 25 {
                first = point
                count = 0
            }
            last = time
            count += 1
            if count < 3 { return false }
            count = 0
            return true
        }
    }

    private let surface: MicSurface
    private let mic = MicButton(.microphone, frame: NSRect(x: 29.5, y: 0, width: 56, height: 56))
    private let more = MicButton(.more, frame: NSRect(x: 0, y: 27.5, width: 26, height: 26))
    private let quit = MicButton(.quit, frame: NSRect(x: 3, y: 0, width: 26, height: 26))
    private let panel: MicPanel
    private let makeMenu: () -> NSMenu
    private var phase = AppController.Phase.idle
    private var autoHide = false
    private var tracking = false
    private var stopped = false
    private var hide: Timer?
    private var clicks = Clicks()
    private var globalMonitor: Any?
    private var localMonitor: Any?

    init(toggle: @escaping () -> Void, menu: @escaping () -> NSMenu, quit: @escaping () -> Void) {
        makeMenu = menu
        let bounds = NSRect(x: 0, y: 0, width: 86, height: 56)
        surface = MicSurface(frame: bounds)
        panel = MicPanel(contentRect: bounds, styleMask: [.borderless, .nonactivatingPanel],
                         backing: .buffered, defer: false)
        super.init()
        panel.isReleasedWhenClosed = false
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = false
        panel.becomesKeyOnlyIfNeeded = true
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.contentView = surface
        panel.title = "E-Voice"
        mic.onPress = toggle
        more.onPress = { [weak self] in self?.openMenu() }
        self.quit.onPress = quit
        for button in [mic, more, self.quit] {
            button.onMenu = { [weak self] in self?.openMenu() }
            button.onDrag = { [weak self] in self?.move($0, pointer: $1) }
            button.onTracking = { [weak self] pressed in
                self?.tracking = pressed
                self?.clicks = Clicks()
                self?.resetTimer()
            }
            surface.addSubview(button)
        }
        surface.onHover = { [weak self] _ in self?.resetTimer() }
        surface.addTrackingArea(NSTrackingArea(rect: .zero, options: [.activeAlways, .mouseEnteredAndExited,
                                                                    .inVisibleRect], owner: surface, userInfo: nil))
        if let area = NSScreen.main?.visibleFrame {
            panel.setFrameOrigin(NSPoint(x: area.maxX - panel.frame.width - 24, y: area.minY + 24))
        }
        NotificationCenter.default.addObserver(self, selector: #selector(screensChanged(_:)),
            name: NSApplication.didChangeScreenParametersNotification, object: nil)
        update(phase: .idle, tripleClick: false, autoHide: false)
    }

    func update(phase: AppController.Phase, tripleClick: Bool, autoHide: Bool) {
        guard !stopped else { return }
        let reveal = phase != .idle || (self.autoHide && !autoHide)
        self.phase = phase
        self.autoHide = autoHide
        switch phase {
        case .idle: mic.icon = .microphone; mic.label(L10n.text("start"))
        case .recording: mic.icon = .stop; mic.label(L10n.text("stop"))
        case .requesting: mic.icon = .waiting; mic.label(L10n.text("permission"))
        case .processing: mic.icon = .wave; mic.label(L10n.text("working"))
        }
        mic.isEnabled = phase == .idle || phase == .recording
        more.label(L10n.text("settings"))
        quit.label(L10n.text("quit"))
        observeClicks(tripleClick)
        if reveal && !panel.isVisible { show() } else { resetTimer() }
    }

    private func openMenu() {
        tracking = true
        resetTimer()
        defer { tracking = false; resetTimer() }
        makeMenu().popUp(positioning: nil, at: NSPoint(x: more.frame.midX, y: more.frame.minY), in: surface)
    }

    private func resetTimer() {
        hide?.invalidate()
        hide = nil
        guard !stopped, autoHide, phase == .idle, panel.isVisible, !tracking else { return }
        hide = Timer.scheduledTimer(timeInterval: 10, target: self, selector: #selector(hideIfIdle(_:)),
                                    userInfo: nil, repeats: false)
    }

    @objc private func hideIfIdle(_ timer: Timer) {
        guard timer === hide, autoHide, phase == .idle, !tracking, !stopped else { return }
        hide = nil
        if panel.frame.contains(NSEvent.mouseLocation) { resetTimer(); return }
        panel.orderOut(nil)
    }

    private static func clamp(_ point: NSPoint, size: NSSize, area: NSRect) -> NSPoint {
        NSPoint(x: max(area.minX, min(point.x, area.maxX - size.width)),
                y: max(area.minY, min(point.y, area.maxY - size.height)))
    }

    private func move(_ origin: NSPoint, pointer: NSPoint) {
        guard let screen = NSScreen.screens.first(where: { $0.frame.contains(pointer) }) ?? panel.screen ?? NSScreen.main
        else { return }
        panel.setFrameOrigin(Self.clamp(origin, size: panel.frame.size, area: screen.visibleFrame))
    }

    @objc private func screensChanged(_ notification: Notification) { constrainToScreen() }

    private func constrainToScreen() {
        move(panel.frame.origin, pointer: NSPoint(x: panel.frame.midX, y: panel.frame.midY))
    }

    func show() {
        guard !stopped else { return }
        constrainToScreen()
        panel.orderFrontRegardless()
        resetTimer()
    }

    private static func summonOrigin(_ point: NSPoint, mic: NSRect, size: NSSize, area: NSRect) -> NSPoint {
        let gap: CGFloat = 12
        let above = point.y + gap - mic.minY
        let below = point.y - gap - mic.maxY
        let y = above + size.height <= area.maxY || below < area.minY ? above : below
        return clamp(NSPoint(x: point.x - mic.midX, y: y), size: size, area: area)
    }

    private func click(_ event: NSEvent) {
        guard !stopped, !tracking, event.window !== panel else { return }
        let point = NSEvent.mouseLocation
        guard clicks.accept(point, time: event.timestamp, interval: NSEvent.doubleClickInterval),
              let screen = NSScreen.screens.first(where: { $0.frame.contains(point) }) else { return }
        let origin = Self.summonOrigin(point, mic: mic.frame, size: panel.frame.size,
                                      area: screen.visibleFrame)
        move(origin, pointer: point)
        show()
    }

    // Observe only mouse-downs. Never consume clicks, access typed keys, or
    // send events to another application. The status menu always offers Show.
    private func observeClicks(_ enabled: Bool) {
        if !enabled {
            if let globalMonitor { NSEvent.removeMonitor(globalMonitor) }
            if let localMonitor { NSEvent.removeMonitor(localMonitor) }
            globalMonitor = nil
            localMonitor = nil
            clicks = Clicks()
            return
        }
        if globalMonitor == nil {
            globalMonitor = NSEvent.addGlobalMonitorForEvents(matching: .leftMouseDown) { [weak self] in
                self?.click($0)
            }
        }
        if localMonitor == nil {
            localMonitor = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] event in
                self?.click(event)
                return event
            }
        }
    }

    func shutdown() {
        guard !stopped else { return }
        stopped = true
        observeClicks(false)
        NotificationCenter.default.removeObserver(self)
        resetTimer()
        panel.close()
    }

    static func selfTest() -> Bool {
        var clicks = Clicks()
        let p = NSPoint(x: 40, y: 80)
        guard !clicks.accept(.zero, time: 1, interval: 0.4),
              !clicks.accept(p, time: 1.1, interval: 0.4),
              !clicks.accept(p, time: 1.2, interval: 0.4),
              !clicks.accept(p, time: 2, interval: 0.4),
              !clicks.accept(p, time: 2.1, interval: 0.4),
              clicks.accept(p, time: 2.2, interval: 0.4),
              !clicks.accept(p, time: 2.3, interval: 0.4) else { return false }
        var presses = 0
        let widget = FloatingMic(toggle: { presses += 1 }, menu: { NSMenu() }, quit: {})
        defer { widget.shutdown() }
        let area = NSRect(x: -1280, y: 20, width: 1280, height: 700)
        let size = widget.panel.frame.size
        let origin = clamp(NSPoint(x: 50, y: -100), size: size, area: area)
        guard area.contains(NSRect(origin: origin, size: size)), !widget.panel.canBecomeKey,
              !widget.panel.canBecomeMain, widget.surface.subviews.count == 3,
              widget.mic.icon == .microphone, widget.quit.frame.maxX < widget.mic.frame.minX,
              widget.quit.frame.midX > widget.more.frame.midX else { return false }
        let target = NSPoint(x: -640, y: 300)
        let mic = widget.mic.frame
        let above = summonOrigin(target, mic: mic, size: size, area: area)
        let top = NSPoint(x: -640, y: area.maxY - 1)
        let below = summonOrigin(top, mic: mic, size: size, area: area)
        guard above.x + mic.midX == target.x, above.y + mic.minY == target.y + 12,
              below.y + mic.maxY == top.y - 12,
              area.contains(NSRect(origin: above, size: size)),
              area.contains(NSRect(origin: below, size: size)) else { return false }
        widget.show()
        widget.mic.performClick(nil)
        widget.update(phase: .recording, tripleClick: false, autoHide: true)
        guard widget.hide == nil, widget.mic.icon == .stop, widget.mic.isEnabled else { return false }
        widget.update(phase: .processing, tripleClick: false, autoHide: true)
        guard widget.hide == nil, widget.mic.icon == .wave, !widget.mic.isEnabled else { return false }
        widget.update(phase: .idle, tripleClick: false, autoHide: true)
        return presses == 1 && widget.hide?.isValid == true && !widget.panel.isKeyWindow
    }

    static func previewPNG(to url: URL) throws {
        let widget = FloatingMic(toggle: {}, menu: { NSMenu() }, quit: {})
        defer { widget.shutdown() }
        widget.show()
        let view = widget.surface
        view.layoutSubtreeIfNeeded()
        view.displayIfNeeded()
        guard let image = NSBitmapImageRep(bitmapDataPlanes: nil,
                   pixelsWide: Int(view.bounds.width * 2), pixelsHigh: Int(view.bounds.height * 2),
                   bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                   colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 32)
        else { throw CocoaError(.fileWriteUnknown) }
        image.size = view.bounds.size
        view.cacheDisplay(in: view.bounds, to: image)
        guard let png = image.representation(using: .png, properties: [:])
        else { throw CocoaError(.fileWriteUnknown) }
        try png.write(to: url, options: .atomic)
    }
}
