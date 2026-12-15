import AVFoundation
import Foundation

enum DictationError: Error {
    case audio, engine(String)
}

/// Keep the CLI and microphone on the exact same recognition path.
enum Recognition {
    static func run(_ wav: URL, language: String) throws -> String {
        guard let resources = Bundle.main.resourcePath,
              let response = evoice_transcribe(wav.path, language, resources)
        else { throw DictationError.engine("Recognizer not available") }
        defer { evoice_free(response) }
        let value = String(cString: response)
        guard value.hasPrefix("OK:") else {
            throw DictationError.engine(value.hasPrefix("ERR:") ? String(value.dropFirst(4)) : "Bad recognizer response")
        }
        return String(value.dropFirst(3)).trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

/// Keep recordings in a per-dictation private directory, never in Documents or iCloud.
final class Capture {
    let folder: URL
    private let recorder: AVAudioRecorder
    static let maxSeconds = 300
    static let rate = 16_000
    var isRecording: Bool { recorder.isRecording }
    var elapsed: TimeInterval { recorder.currentTime }

    static func privateDirectory() throws -> URL {
        let location = FileManager.default.temporaryDirectory
            .appendingPathComponent("EVoice-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: location, withIntermediateDirectories: false,
                                               attributes: [.posixPermissions: 0o700])
        return location
    }

    init() throws {
        let location = try Self.privateDirectory()
        folder = location
        do {
            recorder = try AVAudioRecorder(url: location.appendingPathComponent("capture.wav"), settings: [
                AVFormatIDKey: kAudioFormatLinearPCM,
                AVSampleRateKey: Double(Self.rate),
                AVNumberOfChannelsKey: 1,
                AVLinearPCMBitDepthKey: 16,
                AVLinearPCMIsBigEndianKey: false,
                AVLinearPCMIsFloatKey: false
            ])
            guard recorder.record(forDuration: TimeInterval(Self.maxSeconds)) else {
                throw DictationError.audio
            }
        } catch {
            try? FileManager.default.removeItem(at: location)
            throw error
        }
    }

    func stop() {
        recorder.stop()
    }

    static func transcribe(folder: URL, language: String) throws -> String {
        // AVFoundation can include variable-length metadata chunks. Normalize to
        // the canonical PCM16 header before handing this file to the Rust core.
        let wav = folder.appendingPathComponent("speech.wav")
        let samples = try Self.pcm16(folder.appendingPathComponent("capture.wav"))
        try Self.wave(samples).write(to: wav)
        return try Recognition.run(wav, language: language)
    }

    func removeFiles() {
        try? FileManager.default.removeItem(at: folder)
    }

    deinit { removeFiles() }

    private static func pcm16(_ url: URL) throws -> Data {
        let file = try AVAudioFile(forReading: url, commonFormat: .pcmFormatInt16, interleaved: false)
        let format = file.processingFormat
        guard format.channelCount == 1, format.sampleRate == Double(rate),
              file.length > 0, file.length <= Int64(rate * (maxSeconds + 1)),
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(file.length))
        else { throw DictationError.audio }
        try file.read(into: buffer)
        guard buffer.frameLength > 0, let samples = buffer.int16ChannelData?[0]
        else { throw DictationError.audio }
        return Data(bytes: samples, count: Int(buffer.frameLength) * 2)
    }

    private static func wave(_ payload: Data) -> Data {
        var result = Data()
        func put<T: FixedWidthInteger>(_ value: T) {
            var le = value.littleEndian
            withUnsafeBytes(of: &le) { result.append(contentsOf: $0) }
        }
        result.append(contentsOf: "RIFF".utf8)
        put(UInt32(36 + payload.count))
        result.append(contentsOf: "WAVEfmt ".utf8)
        put(UInt32(16))
        put(UInt16(1))  // PCM
        put(UInt16(1))  // mono
        put(UInt32(rate))
        put(UInt32(rate * 2))
        put(UInt16(2))
        put(UInt16(16))
        result.append(contentsOf: "data".utf8)
        put(UInt32(payload.count))
        result.append(payload)
        return result
    }

    /// Verify the WAV path on both architectures without touching the microphone.
    static func selfTest() throws -> Bool {
        let directory = try privateDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("roundtrip.wav")
        let samples = Data((0..<3200).map { UInt8(truncatingIfNeeded: $0) })
        try wave(samples).write(to: url)
        return try pcm16(url) == samples
    }
}
