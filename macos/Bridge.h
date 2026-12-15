#pragma once
// The return value is UTF-8, prefixed with OK: or ERR:. Release it once via evoice_free.
char *evoice_transcribe(const char *wavPath, const char *language, const char *resourcesPath);
void evoice_free(char *result);
