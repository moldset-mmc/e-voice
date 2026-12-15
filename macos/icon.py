"""Pack existing E-Voice PNG payloads from the desktop icon without resampling."""
import struct
import sys
from pathlib import Path

def chunk(tag, data):
    return tag + struct.pack(">I", len(data) + 8) + data

ico = Path(sys.argv[1]).read_bytes()
assert ico[:4] == b"\0\0\1\0"
icons = {}
for i in range(struct.unpack_from("<H", ico, 4)[0]):
    width, _, size, start = struct.unpack_from("<BB6xII", ico, 6 + i * 16)
    image = ico[start:start+size]
    if image.startswith(b"\x89PNG"):
        icons[width or 256] = image
assert 256 in icons
types = {16: b"icp4", 32: b"icp5", 64: b"icp6", 128: b"ic07", 256: b"ic08"}
Path(sys.argv[2]).write_bytes(chunk(b"icns", b"".join(
    chunk(tag, icons[size]) for size, tag in types.items() if size in icons)))
