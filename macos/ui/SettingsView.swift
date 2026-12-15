import AppKit
import SwiftUI

private enum Palette {
    static let ink = Color(red: 0.125, green: 0.208, blue: 0.247)
    static let accent = Color(red: 0.173, green: 0.333, blue: 0.384)
    static let glass = Color(red: 0.943, green: 0.965, blue: 0.965)
    static let inset = Color(red: 0.875, green: 0.932, blue: 0.932)
    static let error = Color(red: 0.68, green: 0.12, blue: 0.09)
}

private struct ControlStyle: ButtonStyle {
    private let primary: Bool
    private let recording: Bool
    private let height: CGFloat
    @Environment(\.isEnabled) private var enabled

    init(primary: Bool = false, recording: Bool = false, height: CGFloat = 34) {
        self.primary = primary
        self.recording = recording
        self.height = height
    }

    func makeBody(configuration: Configuration) -> some View {
        let color = recording ? Palette.error : Palette.accent
        return configuration.label
            .lineLimit(2)
            .minimumScaleFactor(0.8)
            .multilineTextAlignment(.center)
            .padding(.horizontal, 7)
            .frame(maxWidth: .infinity, minHeight: height)
            .foregroundStyle(primary ? Color.white : Palette.ink)
            .background(primary ? color : Color.white.opacity(0.65), in: RoundedRectangle(cornerRadius: 9))
            .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(color.opacity(primary ? 0 : 0.28)))
            .opacity(!enabled ? 0.48 : configuration.isPressed ? 0.72 : 1)
            .contentShape(Rectangle())
    }
}

@MainActor
struct SettingsView: View {
    @ObservedObject var model: AppController
    private let labelWidth: CGFloat = 154

    init(model: AppController) {
        self.model = model
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            monitor
            ScrollView {
                VStack(alignment: .leading, spacing: 7) {
                    inputs
                    switches
                    recovery
                }
                .padding(.trailing, 6)
                .padding(.vertical, 3)
            }
            .frame(height: 408)
            Divider()
            footer
        }
        .font(.system(size: 15))
        .foregroundStyle(Palette.ink)
        .padding(.horizontal, 23)
        .padding(.top, 30)
        .padding(.bottom, 20)
        .frame(width: 552)
        .fixedSize(horizontal: true, vertical: true)
        .background(Palette.glass)
        .tint(Palette.accent)
    }

    private var header: some View {
        HStack(spacing: 14) {
            Text(L10n.text("settings")).font(.system(size: 26, weight: .semibold))
                .lineLimit(1).minimumScaleFactor(0.65)
            Spacer(minLength: 5)
            if let url = URL(string: "https://t.me/evectum_updates") {
                Link("Telegram", destination: url)
            }
            Button(L10n.text("close")) { model.closeSettings() }
                .keyboardShortcut(.cancelAction)
                .buttonStyle(.plain)
        }
    }

    private var monitor: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 9) {
                if model.phase == .requesting || model.phase == .processing {
                    ProgressView().controlSize(.small)
                }
                Text(model.statusText)
                    .foregroundStyle(model.hasError ? Palette.error : Palette.accent)
                    .fixedSize(horizontal: false, vertical: true)
                if model.phase == .recording { Text(model.clock).monospacedDigit() }
                Spacer(minLength: 0)
                Button(model.toggleText) { model.tryInput() }
                    .buttonStyle(ControlStyle(primary: true, recording: model.phase == .recording, height: 38))
                    .disabled(!model.canToggle || (model.missingDevice && model.phase == .idle))
                    .frame(width: 230)
            }
            if model.phase == .recording {
                Button(L10n.text("cancel")) { model.cancel() }.buttonStyle(.link)
            }
            if model.hitLimit { Text(L10n.text("limit")).font(.callout) }
            if model.message == "micError" {
                Button(L10n.text("openMicrophone")) { model.openPrivacy() }.buttonStyle(.link)
            }
        }
        .padding(.horizontal, 13)
        .padding(.vertical, 8)
        .background(Palette.inset, in: RoundedRectangle(cornerRadius: 14))
    }

    private func row<Control: View>(_ key: String, @ViewBuilder control: () -> Control) -> some View {
        HStack(spacing: 9) {
            Text(L10n.text(key))
                .lineLimit(2).minimumScaleFactor(0.78)
                .frame(width: labelWidth, alignment: .leading)
            control()
        }
    }

    private func popUp<Choices: View>(_ key: String, value: String,
                                       @ViewBuilder choices: () -> Choices) -> some View {
        Menu {
            choices()
        } label: {
            HStack {
                Text(verbatim: value).lineLimit(1).truncationMode(.tail).minimumScaleFactor(0.78)
                Spacer(minLength: 4)
                Image(systemName: "chevron.down").font(.system(size: 12, weight: .bold))
                    .foregroundStyle(Palette.accent)
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 31, alignment: .leading)
            .background(Color.white.opacity(0.65), in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Palette.accent.opacity(0.5)))
            .contentShape(Rectangle())
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .accessibilityLabel(Text(L10n.text(key)))
        .accessibilityValue(Text(verbatim: value))
    }

    private func language(_ key: String, selection: Binding<String>) -> some View {
        let automatic = L10n.text(key == "interface" ? "systemUI" : "auto")
        return row(key) {
            popUp(key, value: selection.wrappedValue == "auto" ? automatic : L10n.name(selection.wrappedValue)) {
                Button(automatic) { selection.wrappedValue = "auto" }
                Divider()
                ForEach(L10n.languages, id: \.self) { code in
                    Button(L10n.name(code)) { selection.wrappedValue = code }
                }
            }
        }
    }

    private var deviceTitle: String {
        if model.draft.deviceID.isEmpty { return L10n.text("systemDefault") }
        return model.devices.first { $0.id == model.draft.deviceID }?.name ?? "—"
    }

    private var inputs: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(L10n.text("dictation")).font(.system(size: 17, weight: .semibold))
            row("microphone") {
                popUp("microphone", value: deviceTitle) {
                    Button(L10n.text("systemDefault")) { model.draft.deviceID = "" }
                    ForEach(model.devices) { device in
                        Button(device.name) { model.draft.deviceID = device.id }
                    }
                }
            }
            if model.missingDevice {
                Text(L10n.text("audioError")).font(.callout).foregroundStyle(Palette.error)
            }
            language("interface", selection: $model.draft.uiLanguage)
            language("speech", selection: $model.draft.speechLanguage)
            row("shortcut") {
                popUp("shortcut", value: model.draft.shortcut.title) {
                    ForEach(ShortcutChoice.allCases, id: \.self) { choice in
                        Button(choice.title) { model.chooseShortcut(choice) }
                    }
                }
                Button(L10n.text("reset")) { model.chooseShortcut(.controlOption) }
                    .buttonStyle(ControlStyle()).frame(width: 112)
            }
            if !model.shortcutAvailable || model.shortcutConflict {
                Text(L10n.text("shortcutError")).font(.callout).foregroundStyle(Palette.error)
            }
            row("tripleClick") {
                Button(L10n.text(model.draft.tripleClick ? "disableTriple" : "enableTriple")) {
                    model.draft.tripleClick.toggle()
                }
                .buttonStyle(ControlStyle())
            }
        }
        .disabled(model.phase != .idle)
    }

    private var switches: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .top, spacing: 19) {
                Toggle(L10n.text("launchAtLogin"), isOn: $model.wantsLogin)
                VStack(alignment: .trailing, spacing: 3) {
                    Toggle(L10n.text("autoHide"), isOn: $model.draft.autoHide)
                    if model.draft.tripleClick && model.draft.autoHide {
                        Text(L10n.text("tripleHelp")).font(.callout).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            if model.loginProblem {
                Text(L10n.text("loginError")).font(.callout).foregroundStyle(Palette.error)
                Button(L10n.text("loginSettings")) { model.openLoginSettings() }.buttonStyle(.link)
            }
            HStack(spacing: 12) {
                Toggle(L10n.text("automaticPaste"), isOn: $model.draft.paste)
                    .help(L10n.text("pasteHelp"))
                Spacer(minLength: 0)
                Button(L10n.text("showMic")) { model.showMic() }.buttonStyle(.link)
            }
            if model.draft.paste && !model.trusted && model.message != "micError" {
                Text(L10n.text("pasteHelp")).font(.callout).foregroundStyle(.secondary)
                Button(L10n.text("openAccess")) { model.openPrivacy() }.buttonStyle(.link)
            }
        }
        .toggleStyle(.switch)
        .font(.system(size: 14))
    }

    private var recovery: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text(L10n.text("lastText")).font(.system(size: 17, weight: .semibold))
                Spacer()
                Button(L10n.text("copy")) { model.copyLastText() }
                    .buttonStyle(ControlStyle(height: 32))
                    .frame(width: 139)
                    .disabled(model.lastText.isEmpty)
            }
            ScrollView {
                Text(verbatim: model.lastText)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
            }
            .frame(height: 54)
            .background(Color.white.opacity(0.65), in: RoundedRectangle(cornerRadius: 9))
            .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(Palette.accent.opacity(0.5)))
        }
    }

    private var footer: some View {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "2.0.0"
        return HStack(spacing: 12) {
            Text(L10n.text("version") + " " + version)
                .font(.system(size: 13))
                .help(L10n.text("onDevice"))
                .frame(width: 136, alignment: .leading)
            Spacer(minLength: 0)
            if let logo = Bundle.main.image(forResource: "EVECTUM") {
                Image(nsImage: logo).resizable().scaledToFit().frame(width: 136, height: 27)
                    .accessibilityLabel("EVECTUM")
            } else {
                Text("EVECTUM").font(.headline).tracking(3).frame(width: 136)
            }
            Spacer(minLength: 0)
            Button(L10n.text("save")) { model.saveSettings() }
                .buttonStyle(ControlStyle(primary: true, height: 38))
                .keyboardShortcut(.defaultAction)
                .disabled(model.phase != .idle || model.missingDevice)
                .frame(width: 136)
        }
    }
}

@MainActor
struct LastTextView: View {
    @ObservedObject var model: AppController

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ScrollView {
                Text(verbatim: model.lastText)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(height: 104)
            HStack {
                if model.message == "clipboardError" {
                    Text(model.statusText).foregroundStyle(.red)
                }
                Spacer()
                Button(L10n.text("close")) { model.closeLastText() }
                Button(L10n.text("copy")) { model.copyLastText() }
                    .buttonStyle(.borderedProminent)
            }
        }
        .padding(16)
        .frame(width: 406)
        .fixedSize(horizontal: true, vertical: true)
        .tint(Palette.accent)
    }
}
