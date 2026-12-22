"""Round the nine MP3 clips to their pinned PCM16 representation.

Different FFmpeg SIMD implementations can round a few samples differently.
Store modular sums, not recordings. A bucket with just one differing sample
gives the correction from its sum and the position from its first moment.
Require two independent partitions to agree, and never change a sample by
more than one unit. The caller always verifies the exact original WAV SHA-256.
"""
from array import array
from base64 import b64decode
from collections import Counter
import json
from pathlib import Path
import struct
import sys

WIDTHS = (509, 521, 523, 541)


def sums(samples, width):
    for i in range(width):
        block = samples[i::width]
        yield sum(block) % 256, sum(k * x for k, x in enumerate(block)) % 65536


def restore_pcm(name, pcm):
    table = json.loads(Path(__file__).with_name("rounding.json").read_text(encoding="ascii"))
    checks = iter(struct.iter_unpack("<BH", b64decode(table[name], validate=True)))
    expected = {width: [next(checks) for _ in range(width)] for width in WIDTHS}
    samples = array("h", pcm)
    if sys.byteorder != "little":
        samples.byteswap()
    touched = set()
    for _ in range(12):
        votes = Counter()
        for width in WIDTHS:
            for i, ((a, b), (x, y)) in enumerate(zip(expected[width], sums(samples, width))):
                delta = (a - x + 128) % 256 - 128
                if abs(delta) != 1:
                    continue
                k = ((b - y) * delta) % 65536
                pos = i + k * width
                if pos < len(samples) and pos not in touched:
                    votes[(pos, delta)] += 1
        changes = [(i, d) for (i, d), count in votes.items() if count >= 2]
        if not changes:
            break
        for i, d in changes:
            if i in touched:
                raise ValueError("conflicting rounding data")
            samples[i] += d
            touched.add(i)
    if sys.byteorder != "little":
        samples.byteswap()
    print(f"{name}: reconciled {len(touched)} one-unit PCM rounding differences")
    return samples.tobytes()
