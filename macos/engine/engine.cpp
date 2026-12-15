#include "engine.h"
#include <onnxruntime_cxx_api.h>

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <iterator>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace {
constexpr int window = 320;
constexpr int hop = 160;
constexpr int bins = window / 2 + 1;
constexpr int bands = 64;
constexpr double pi = 3.14159265358979323846;

// Slot indices are part of the model format. Do not sort by display name.
constexpr const char *languages[] = {
    "auto", "ru", "en", "kk", "ky", "uz", "be", "fr", "es", "ba", "ka",
    "hy", "ro", "tk", "az", "tg", "de", "it", "nl", "pl", "pt", "tt",
};
std::array<float, 32> conditioning(const std::string &code) {
    std::array<float, 32> slots{};
    for (size_t i = 0; i < std::size(languages); ++i) {
        if (code == languages[i]) {
            slots[i] = 1;
            return slots;
        }
    }
    throw std::invalid_argument("Unsupported dictation language");
}

// torchaudio-compatible uncentered, unnormalized log-power mel spectrum.
// Fold the periodic Hann window into the DFT tables and vectorize across
// bins. The fixed 320-point transform needs no third-party FFT dependency.
class Features {
    using Spectrum = std::array<float, bins>;
    std::array<Spectrum, window> real{}, imag{};
    std::array<Spectrum, bands> filters{};

public:
    Features() {
        for (int t = 0; t < window; ++t) {
            const double phase = 2 * pi * t / window;
            const double hann = 0.5 - 0.5 * std::cos(phase);
            for (int k = 0; k < bins; ++k) {
                real[t][k] = static_cast<float>(hann * std::cos(phase * k));
                imag[t][k] = static_cast<float>(-hann * std::sin(phase * k));
            }
        }
        // Uniform HTK mel spacing, triangular filters, no area normalization.
        std::array<double, bands + 2> edges{};
        for (int i = 0; i < bands + 2; ++i) {
            edges[i] = 700 * (std::pow(1 + 8000.0 / 700, double(i) / (bands + 1)) - 1);
        }
        for (int b = 0; b < bands; ++b) {
            for (int k = 0; k < bins; ++k) {
                const double hz = k * (16000.0 / window);
                const double up = (hz - edges[b]) / (edges[b+1] - edges[b]);
                const double down = (edges[b+2] - hz) / (edges[b+2] - edges[b+1]);
                filters[b][k] = static_cast<float>(std::max(0.0, std::min(up, down)));
            }
        }
    }

    std::vector<float> compute(const float *pcm, size_t frames) const {
        std::vector<float> mel(bands * frames);
        for (size_t i = 0; i < frames; ++i) {
            Spectrum re{}, im{}, power{};
            for (int t = 0; t < window; ++t) {
                const float x = pcm[i * hop + t];
                for (int k = 0; k < bins; ++k) {
                    re[k] += x * real[t][k];
                    im[k] += x * imag[t][k];
                }
            }
            for (int k = 0; k < bins; ++k) {
                power[k] = re[k] * re[k] + im[k] * im[k];
            }
            for (int b = 0; b < bands; ++b) {
                float energy = 0;
                for (int k = 0; k < bins; ++k) energy += filters[b][k] * power[k];
                mel[b * frames + i] = std::log(std::clamp(energy, 1e-9f, 1e9f));
            }
        }
        return mel;
    }
};

std::vector<std::string> read_tokens(const std::string &path) {
    std::ifstream stream(path);
    if (!stream) throw std::runtime_error("Missing E2E token table");
    std::vector<std::string> vocab;
    std::string piece;
    while (std::getline(stream, piece)) {
        if (piece.empty() || piece.size() > 128 || vocab.size() >= 4026 ||
            piece.find('\0') != std::string::npos) {
            throw std::runtime_error("Malformed E2E token table");
        }
        vocab.push_back(piece);
    }
    if (vocab.size() != 4026 || vocab[0] != "<unk>" || vocab[1] != " ") {
        throw std::runtime_error("Unexpected E2E token vocabulary");
    }
    vocab[0] = "⁇";
    return vocab;
}

Ort::SessionOptions options(int threads) {
    Ort::SessionOptions opts;
    opts.SetIntraOpNumThreads(threads);
    opts.SetInterOpNumThreads(1);
    opts.AddConfigEntry("session.intra_op.allow_spinning", "0");
    return opts;
}

class Engine {
    Features features;
    std::vector<std::string> vocab;
    Ort::Env env{ORT_LOGGING_LEVEL_ERROR, "EVoice"};
    Ort::Session encoder;
    Ort::Session advance;

public:
    explicit Engine(const std::string &dir)
        : vocab(read_tokens(dir + "/e2e.txt")),
          encoder(env, (dir + "/rnnt_encoder.onnx").c_str(), options(4)),
          advance(env, (dir + "/rnnt_advance.onnx").c_str(), options(1)) {}

    std::string transcribe(const float *pcm, size_t count, const char *lang) {
        auto slots = conditioning(lang);
        // The caller splits long dictation at pauses. Bound input memory even
        // if the caller provides an invalid frame count through the C ABI.
        if (count > 16000 * 30) throw std::invalid_argument("Utterance exceeds 30 s");
        float peak = 0;
        for (size_t i = 0; i < count; ++i) {
            if (!std::isfinite(pcm[i])) throw std::invalid_argument("Invalid PCM sample");
            peak = std::max(peak, std::abs(pcm[i]));
        }
        if (count < 1600 || peak < 0.0001f) return {};
        int64_t n = static_cast<int64_t>((count - window) / hop + 1);
        auto mel = features.compute(pcm, n);
        auto cpu = Ort::MemoryInfo::CreateCpu(OrtArenaAllocator, OrtMemTypeDefault);
        const int64_t shape[] = {1, bands, n};
        const int64_t len_shape[] = {1};
        const int64_t tag_shape[] = {1, 32};
        Ort::Value inputs[] = {
            Ort::Value::CreateTensor<float>(cpu, mel.data(), mel.size(), shape, 3),
            Ort::Value::CreateTensor<int64_t>(cpu, &n, 1, len_shape, 1),
            Ort::Value::CreateTensor<float>(cpu, slots.data(), slots.size(), tag_shape, 2),
        };
        const char *names[] = {"audio_signal", "length", "language_vector"};
        const char *projections[] = {"head_outputs", "encoded_len"};
        auto encoded = encoder.Run(Ort::RunOptions{nullptr}, names, inputs, 3, projections, 2);
        const char *advance_inputs[] = {"projected", "lengths"};
        const char *advance_outputs[] = {"tokens"};
        auto result = advance.Run(Ort::RunOptions{nullptr}, advance_inputs, encoded.data(),
                                  2, advance_outputs, 1);
        // [step, head, batch]. Only the punctuated E2E head is needed.
        const auto spec = result[0].GetTensorTypeAndShapeInfo();
        const auto dims = spec.GetShape();
        if (spec.GetElementType() != ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64 ||
            dims.size() != 3 || dims[1] != 2 || dims[2] != 1) {
            throw std::runtime_error("Unexpected decoder output type or shape");
        }
        const auto *tokens = result[0].GetTensorData<int64_t>();
        std::string text;
        for (int64_t step = 0; step < dims[0]; ++step) {
            const int64_t token = tokens[2 * step];
            if (token < 0) continue;
            text += vocab.at(static_cast<size_t>(token));
        }
        const auto start = text.find_first_not_of(' ');
        return start == std::string::npos ? "" : text.substr(start, text.find_last_not_of(' ') - start + 1);
    }
};

thread_local std::string transcript;
thread_local char last_error[1024];

template<class Fn>
auto protect(Fn fn) noexcept -> decltype(fn()) {
    last_error[0] = '\0';
    try { return fn(); }
    catch (const std::exception &ex) { std::snprintf(last_error, sizeof(last_error), "%s", ex.what()); }
    catch (...) { std::snprintf(last_error, sizeof(last_error), "Unknown inference exception"); }
    return nullptr;
}
} // namespace

extern "C" void *ev_open(const char *dir) {
    return protect([&] {
        if (!dir || !*dir) throw std::invalid_argument("Model directory is required");
        return new Engine(dir);
    });
}

extern "C" const char *ev_transcribe(void *handle, const float *pcm, size_t n, const char *lang) {
    return protect([&] {
        if (!handle || !pcm || !lang) throw std::invalid_argument("Missing dictation input");
        transcript = static_cast<Engine *>(handle)->transcribe(pcm, n, lang);
        return transcript.c_str();
    });
}

extern "C" const char *ev_error() { return last_error; }

extern "C" void ev_close(void *handle) { delete static_cast<Engine *>(handle); }
