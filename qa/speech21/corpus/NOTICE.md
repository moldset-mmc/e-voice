# E-Voice speech acceptance fixtures

63 unique recordings of read speech, three per locale. The selection is independent of any E-Voice predictions. Use for smoke and regression tests. Three utterances cannot establish an accuracy guarantee or the quality of recording through a physical microphone.

* 54 items, all locales except ba, tk and tt. Google FLEURS test set, Alexis Conneau, Min Ma, Simran Khanuja, Yu Zhang, Vera Axelrod, Siddharth Dalmia, Jason Riesa, Clara Rivera and Ankur Bapna (2022), [FLEURS](https://arxiv.org/abs/2205.12446), [dataset](https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Each reference uses the normalized transcription field of the test metadata.
* 9 items, ba, tk and tt. Mozilla Common Voice Corpus 17.0 test, [fsicoli mirror](https://huggingface.co/datasets/fsicoli/common_voice_17_0/tree/8262c16bf297c87a9cd88c51997c4758ed7a8ba2), [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). Attribution to the volunteer contributors and Ardila et al., Common Voice, LREC 2020. References use the sentence field. All selected entries have at least two positive votes and zero negative votes.

Only the audio format was changed. FFmpeg 7.1.6 converted float WAV or MP3 to 16 kHz signed 16-bit mono PCM WAV. No noise filtering, speed change, silence trimming or voice synthesis. The manifest records original archive URL and member, reference URL, SHA-256 of each original audio member, converted WAV checksum and length. No speaker identifiers are included.

Selection from complete archive members in a fixed prefix (4 MiB per FLEURS language or 1,000,000 bytes per Common Voice language) required unique sentence text, at least four space-delimited tokens, duration 1.4–25 seconds and RMS ≥ 30 in 16-bit units. FLEURS candidates were prioritized by original file size closest to eight seconds; Common Voice candidates followed archive order. The quoted punctuation may affect the token count. No model output was used to select, replace or discard any sentence.

The text and speech are test inputs. No third party endorsement is implied. A signed production release need not include the corpus.
