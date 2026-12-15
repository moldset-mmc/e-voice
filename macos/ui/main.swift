import AppKit
import Foundation

enum LaunchMode {
    case normal
    case check(URL?)
}

func fail(_ reason: String, code: Int32 = 1) -> Never {
    FileHandle.standardError.write(Data((reason + "\n").utf8))
    exit(code)
}

@main
struct EVoiceMain {
    @MainActor
    static func main() {
        let args = CommandLine.arguments
        let mode: LaunchMode
        switch args.dropFirst().first {
        case "--transcribe":
            guard (3...4).contains(args.count) else { fail("Expected WAV path and optional language", code: 2) }
            let language = args.count == 4 ? args[3] : "auto"
            guard language == "auto" || L10n.languages.contains(language) else { fail("Unsupported language", code: 2) }
            do {
                let text = try Recognition.run(URL(fileURLWithPath: args[2]), language: language)
                guard !text.isEmpty else { fail("No speech detected", code: 3) }
                print(text)
                exit(0)
            } catch DictationError.engine(let reason) { fail(reason) }
            catch { fail("Transcription failed") }
        case "--smoke-test":
            mode = .check(nil)
        case "--preview-screenshot":
            guard args.count >= 3 else { fail("Expected output PNG path", code: 2) }
            mode = .check(URL(fileURLWithPath: args[2]))
        default:
            mode = .normal
        }

        let app = NSApplication.shared
        let controller = AppController(mode: mode)
        app.setActivationPolicy(.accessory)
        app.delegate = controller
        withExtendedLifetime(controller) { app.run() }
    }
}
