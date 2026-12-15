import SwiftUI

@MainActor
struct SettingsView: View {
    @ObservedObject var model: AppController
    private var accent: Color { Color(red: 0.16, green: 0.36, blue: 0.82) }

    var body: some View {
        VStack(alignment: .leading, spacing: 17) {
            header
            monitor
            VStack(spacing: 0) {
                language("speech", symbol: "mic", selection: $model.speechLanguage)
                Divider()
                language("interface", symbol: "globe", selection: $model.uiLanguage)
                Divider()
                HStack {
                    rowTitle("shortcut", symbol: "keyboard")
                    Spacer()
                    if model.shortcutAvailable {
                        HStack(spacing: 5) {
                            ForEach(["⌃", "⇧", "␣"], id: \.self) { key in
                                Text(key)
                                    .font(.system(size: 15, weight: .medium, design: .rounded))
                                    .frame(width: key == "␣" ? 46 : 29, height: 24)
                                    .background(Color.primary.opacity(0.065), in: RoundedRectangle(cornerRadius: 5))
                            }
                        }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(Text(DictationShortcut.label))
                    } else {
                        Text(L10n.text("shortcutError")).foregroundStyle(.orange)
                    }
                }
                .frame(minHeight: 46)
                Divider()
                paste
            }
            .padding(.horizontal, 16)
            .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 14))
            .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Color.primary.opacity(0.10)))
            HStack {
                Label(L10n.text("onDevice"), systemImage: "lock.shield")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Spacer()
                Button(L10n.text("done")) { model.closeSettings() }
                    .controlSize(.large)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(.horizontal, 24)
        .padding(.top, 32)
        .padding(.bottom, 20)
        .frame(width: 540)
        .fixedSize(horizontal: true, vertical: true)
        .background(Color(nsColor: .windowBackgroundColor))
        .tint(accent)
    }

    private var header: some View {
        HStack(spacing: 11) {
            Image(systemName: "waveform")
                .font(.system(size: 23, weight: .medium))
                .foregroundStyle(.white)
                .frame(width: 42, height: 42)
                .background(LinearGradient(colors: [.indigo, accent], startPoint: .topLeading,
                                           endPoint: .bottomTrailing), in: RoundedRectangle(cornerRadius: 12))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text("E-Voice").font(.system(size: 21, weight: .semibold, design: .rounded))
                Text(L10n.text("settings")).font(.callout).foregroundStyle(.secondary)
            }
            Spacer()
            Text(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "2.0.0")
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(.secondary)
        }
    }

    private var monitor: some View {
        VStack(alignment: .leading, spacing: 11) {
            HStack(spacing: 9) {
                if model.phase == .processing || model.phase == .requesting {
                    ProgressView().controlSize(.small).colorScheme(.dark)
                } else {
                    Circle()
                        .fill(model.hasError ? Color.orange : model.phase == .recording ? Color.red : Color.mint)
                        .frame(width: 9, height: 9)
                        .accessibilityHidden(true)
                }
                Text(model.statusText)
                    .font(.system(size: 15, weight: .medium))
                    .fixedSize(horizontal: false, vertical: true)
                Spacer()
                if model.phase == .recording {
                    Text(model.clock).monospacedDigit().font(.title3)
                }
            }
            if model.hitLimit {
                Text(L10n.text("limit")).font(.callout)
            }
            HStack(spacing: 12) {
                Button(action: { model.toggle() }) {
                    Label(model.toggleText, systemImage: model.phase == .recording ? "stop.fill" : "mic.fill")
                        .font(.system(size: 13, weight: .semibold))
                        .padding(.horizontal, 13).padding(.vertical, 8)
                        .foregroundStyle(Color(red: 0.08, green: 0.14, blue: 0.28))
                        .background(Color.white, in: Capsule())
                }
                .buttonStyle(.plain)
                .disabled(!model.canToggle)
                if model.phase == .recording {
                    Button(L10n.text("cancel")) { model.cancel() }.buttonStyle(.plain)
                }
                Spacer(minLength: 0)
                if !model.hasError {
                    HStack(spacing: 3) {
                        let heights: [CGFloat] = [7, 12, 18, 12, 25, 31, 17, 10, 15, 22, 15, 9, 12, 7]
                        ForEach(heights.indices, id: \.self) { i in
                            Capsule().fill(Color.mint.opacity(0.85)).frame(width: 3, height: heights[i])
                        }
                    }.accessibilityHidden(true)
                }
            }
            if model.message == "micError" {
                Button(L10n.text("openMicrophone")) { model.openPrivacy() }.buttonStyle(.plain)
            }
        }
        .padding(17)
        .foregroundStyle(.white)
        .background(LinearGradient(colors: [Color(red: 0.08, green: 0.13, blue: 0.26),
                                            Color(red: 0.14, green: 0.26, blue: 0.42)],
                                   startPoint: .leading, endPoint: .trailing), in: RoundedRectangle(cornerRadius: 14))
    }

    private func rowTitle(_ key: String, symbol: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: symbol)
                .foregroundStyle(.secondary)
                .frame(width: 20)
                .accessibilityHidden(true)
            Text(L10n.text(key)).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func language(_ key: String, symbol: String, selection: Binding<String>) -> some View {
        HStack {
            rowTitle(key, symbol: symbol)
            Spacer()
            Picker(L10n.text(key), selection: selection) {
                ForEach(["auto"] + L10n.languages, id: \.self) { code in
                    Text(L10n.name(code)).tag(code)
                }
            }
            .accessibilityLabel(Text(L10n.text(key)))
            .labelsHidden()
            .pickerStyle(.menu)
            .frame(width: 191)
            .disabled(model.phase != .idle)
        }
        .frame(minHeight: 46)
    }

    private var paste: some View {
        VStack(alignment: .leading, spacing: 6) {
            Toggle(isOn: $model.paste) {
                rowTitle("automaticPaste", symbol: "doc.on.clipboard")
                    .frame(maxWidth: .infinity, alignment: .leading)
            }.toggleStyle(.switch)
            VStack(alignment: .leading, spacing: 7) {
                Text(L10n.text("pasteHelp"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if model.paste && !model.trusted && model.message != "micError" {
                    Button(L10n.text("openAccess")) { model.openPrivacy() }
                        .buttonStyle(.link)
                }
            }
            .padding(.leading, 30)
        }
        .padding(.vertical, 12)
    }
}
