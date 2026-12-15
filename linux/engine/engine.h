#pragma once

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

// model_dir points to the pinned INT4 files next to the executable.
// Returns NULL on failure. Dispose of each successful open once with ev_close.
void *ev_open(const char *model_dir);

// One independent utterance of mono PCM at 16 kHz, normalized to [-1, 1].
// Pass "auto" or an exact language code listed in engine.cpp.
// NULL indicates failure. The empty string indicates no recognized speech.
// Copy both returned UTF-8 strings before any subsequent API call on this thread.
// The caller must serialize use and destruction of any one handle.
const char *ev_transcribe(void *handle, const float *samples, size_t count,
                          const char *lang);
const char *ev_error(void);
void ev_close(void *handle);

#ifdef __cplusplus
}
#endif
