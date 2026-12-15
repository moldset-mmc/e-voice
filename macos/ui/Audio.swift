import AVFoundation
import CoreMedia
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
    struct Input: Identifiable, Hashable {
        let id: String
        let name: String
    }

    /// Never use a device's position in a menu or its (possibly duplicate) name.
    /// Discovery does not create an input, start recording or request permission.
    static func devices() -> [Input] {
        let types: [AVCaptureDevice.DeviceType]
        if #available(macOS 14.0, *) {
            types = [.microphone, .external]
        } else {
            types = [.builtInMicrophone, .externalUnknown]
        }
        let discovery = AVCaptureDevice.DiscoverySession(
            deviceTypes: types, mediaType: .audio, position: .unspecified)
        return distinctInputs(discovery.devices.filter { $0.isConnected }
            .map { Input(id: $0.uniqueID, name: $0.localizedName) })
    }

    /// Two devices can have the same model name. Give them stable display
    /// numbers without exposing a hardware identifier in the UI.
    private static func distinctInputs(_ all: [Input]) -> [Input] {
        var ids = Set<String>()
        let inputs = all.filter { !$0.id.isEmpty && ids.insert($0.id).inserted }.sorted {
            $0.name == $1.name ? $0.id < $1.id : $0.name.localizedStandardCompare($1.name) == .orderedAscending
        }
        let groups = Dictionary(grouping: inputs, by: { $0.name })
        var indices = [String: Int]()
        return inputs.map { input in
            guard (groups[input.name]?.count ?? 0) > 1 else { return input }
            indices[input.name, default: 0] += 1
            return Input(id: input.id, name: input.name + " · " + String(indices[input.name, default: 0]))
        }
    }

    private enum Source {
        case system(AVAudioRecorder)
        case selected(DeviceRecording)
    }

    let folder: URL
    private let source: Source
    static let maxSeconds = 300
    static let rate = 16_000
    private static let pcmSettings: [String: Any] = [
        AVFormatIDKey: kAudioFormatLinearPCM,
        AVSampleRateKey: Double(rate),
        AVNumberOfChannelsKey: 1,
        AVLinearPCMBitDepthKey: 16,
        AVLinearPCMIsBigEndianKey: false,
        AVLinearPCMIsFloatKey: false
    ]

    var isRecording: Bool {
        switch source {
        case .system(let recorder): return recorder.isRecording
        case .selected(let recording): return recording.isRecording
        }
    }

    var elapsed: TimeInterval {
        switch source {
        case .system(let recorder): return recorder.currentTime
        case .selected(let recording): return recording.elapsed
        }
    }

    static func privateDirectory() throws -> URL {
        let location = FileManager.default.temporaryDirectory
            .appendingPathComponent("EVoice-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: location, withIntermediateDirectories: false,
                                               attributes: [.posixPermissions: 0o700])
        return location
    }

    /// The caller has already requested microphone access. Start the potentially
    /// blocking capture session off the main thread, then transfer ownership to UI.
    init(deviceID: String = "") throws {
        let location = try Self.privateDirectory()
        folder = location
        do {
            if deviceID.isEmpty {
                let recorder = try AVAudioRecorder(url: location.appendingPathComponent("capture.wav"),
                                                   settings: Self.pcmSettings)
                guard recorder.record(forDuration: TimeInterval(Self.maxSeconds)) else {
                    throw DictationError.audio
                }
                source = .system(recorder)
            } else {
                // A disconnected selection is an error. Silently recording a
                // different microphone would violate the user's device choice.
                guard let device = AVCaptureDevice(uniqueID: deviceID),
                      device.hasMediaType(.audio), device.isConnected else { throw DictationError.audio }
                source = .selected(try DeviceRecording(device))
            }
        } catch {
            try? FileManager.default.removeItem(at: location)
            throw error
        }
    }

    func stop() {
        switch source {
        case .system(let recorder): recorder.stop()
        case .selected(let recording):
            guard let payload = recording.finish() else { return }
            // Only publish a complete WAV. A missing file propagates through
            // transcribe() as an audio error, never as a partial transcription.
            let output = folder.appendingPathComponent("capture.wav")
            try? Self.wave(payload).write(to: output, options: .atomic)
        }
    }

    func cancel() {
        switch source {
        case .system(let recorder): if recorder.isRecording { recorder.stop() }
        case .selected(let recording): _ = recording.finish()
        }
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

    deinit {
        cancel()
        removeFiles()
    }

    /// Own exactly one audio input for this session. The system's input and
    /// settings of other applications are untouched.
    private final class DeviceRecording {
        private let device: AVCaptureDevice
        private let session = AVCaptureSession()
        private let output = AVCaptureAudioDataOutput()
        private let sink = PCMSink()
        private var stopped = false

        init(_ device: AVCaptureDevice) throws {
            self.device = device
            let input = try AVCaptureDeviceInput(device: device)
            guard session.canAddInput(input) else { throw DictationError.audio }
            session.addInput(input)
            output.audioSettings = Capture.pcmSettings
            guard session.canAddOutput(output) else { throw DictationError.audio }
            session.addOutput(output)
            output.setSampleBufferDelegate(sink, queue: sink.queue)
            session.startRunning()
            guard session.isRunning else {
                output.setSampleBufferDelegate(nil, queue: nil)
                throw DictationError.audio
            }
        }

        var elapsed: TimeInterval { sink.queue.sync { Double(sink.bytes.count) / Double(Capture.rate * 2) } }
        var isRecording: Bool {
            !stopped && device.isConnected && session.isRunning && sink.queue.sync { !sink.failed }
        }

        func finish() -> Data? {
            guard !stopped else { return nil }
            stopped = true
            let valid = session.isRunning && device.isConnected
            session.stopRunning()
            output.setSampleBufferDelegate(nil, queue: nil)
            // Drain pending callbacks before transcribe() can read the file.
            return sink.queue.sync {
                defer { sink.bytes = Data() }
                return valid && !sink.failed && !sink.bytes.isEmpty ? sink.bytes : nil
            }
        }
    }

    /// All mutable sample state is confined to this serial delegate queue.
    private final class PCMSink: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate {
        let queue = DispatchQueue(label: "online.evectum.evoice.pcm", qos: .userInitiated)
        var bytes = Data()
        var failed = false
        static let capacity = Capture.rate * 2 * Capture.maxSeconds

        static func accepts(_ stream: AudioStreamBasicDescription) -> Bool {
            stream.mFormatID == kAudioFormatLinearPCM &&
            stream.mSampleRate == Double(Capture.rate) && stream.mChannelsPerFrame == 1 &&
            stream.mBitsPerChannel == 16 && stream.mBytesPerFrame == 2 &&
            stream.mFormatFlags & kAudioFormatFlagIsSignedInteger != 0 &&
            stream.mFormatFlags & (kAudioFormatFlagIsFloat | kAudioFormatFlagIsBigEndian) == 0
        }

        func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
                           from connection: AVCaptureConnection) {
            guard !failed, bytes.count < Self.capacity, CMSampleBufferGetNumSamples(sample) > 0 else { return }
            guard CMSampleBufferDataIsReady(sample),
                  let description = CMSampleBufferGetFormatDescription(sample),
                  let stream = CMAudioFormatDescriptionGetStreamBasicDescription(description),
                  Self.accepts(stream.pointee),
                  let block = CMSampleBufferGetDataBuffer(sample) else { failed = true; return }
            let size = min((Self.capacity - bytes.count) / 2, CMSampleBufferGetNumSamples(sample)) * 2
            var chunk = Data(count: size)
            let result = chunk.withUnsafeMutableBytes { (buffer: UnsafeMutableRawBufferPointer) in
                CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: size, destination: buffer.baseAddress!)
            }
            if result == noErr { bytes.append(chunk) } else { failed = true }
        }
    }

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
        let a = Input(id: "a", name: "Mic"), b = Input(id: "b", name: "Mic")
        let names = distinctInputs([b, a, b, Input(id: "", name: "Ignored")])
        guard names == distinctInputs([a, b]), names.count == 2,
              names[0].id == a.id, names[1].id == b.id, names[0].name != names[1].name
        else { return false }
        // Validate the selected input contract with synthetic buffers alone.
        var stream = AudioStreamBasicDescription()
        stream.mFormatID = kAudioFormatLinearPCM
        stream.mFormatFlags = kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked
        stream.mChannelsPerFrame = 1
        stream.mBitsPerChannel = 16
        stream.mBytesPerFrame = 2
        stream.mSampleRate = Double(rate)
        guard PCMSink.accepts(stream), PCMSink.capacity == 9_600_000 else { return false }
        stream.mChannelsPerFrame = 2
        guard !PCMSink.accepts(stream) else { return false }
        stream.mChannelsPerFrame = 1
        stream.mSampleRate = 48_000
        guard !PCMSink.accepts(stream) else { return false }
        let url = directory.appendingPathComponent("roundtrip.wav")
        let samples = Data((0..<3200).map { UInt8(truncatingIfNeeded: $0) })
        try wave(samples).write(to: url)
        return try pcm16(url) == samples
    }
}
