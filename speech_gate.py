"""Detect whether a captured audio segment contains speech."""
from array import array

from model_files import bundled_models, verify_vad

VAD_RATE = 16000
WINDOW_SIZE = 512


def resample_for_vad(samples, rate):
    if rate == VAD_RATE:
        return samples
    result = array('f')
    length = len(samples) * VAD_RATE // rate
    if rate < VAD_RATE:
        last = len(samples) - 1
        for index in range(length):
            start, offset = divmod(index * rate, VAD_RATE)
            first, next_sample = samples[start], samples[min(start + 1, last)]
            result.append(first + (next_sample - first) * offset / VAD_RATE)
        return result
    start = 0
    for index in range(1, length + 1):
        end = index * rate // VAD_RATE
        result.append(sum(samples[start:end]) / (end - start))
        start = end
    return result


class SpeechGate:
    def __init__(self):
        import sherpa_onnx
        path = verify_vad(bundled_models())
        model = sherpa_onnx.SileroVadModelConfig(
            model=str(path), threshold=0.45, min_speech_duration=0.12,
            min_silence_duration=0.15, window_size=WINDOW_SIZE,
        )
        config = sherpa_onnx.VadModelConfig(silero_vad=model, sample_rate=VAD_RATE, num_threads=1)
        self.detector = sherpa_onnx.VoiceActivityDetector(config, buffer_size_in_seconds=25)

    def contains_speech(self, samples, rate):
        self.detector.reset()
        self.detector.accept_waveform(resample_for_vad(samples, rate))
        self.detector.accept_waveform(array('f', [0]) * (2 * WINDOW_SIZE))
        self.detector.flush()
        return not self.detector.empty()
