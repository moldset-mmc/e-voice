"""Verify the linked x64 PE RT_GROUP_ICON/101 and every RT_ICON against the source ICO.

Does not load or execute the PE. Uses only Python's standard library.
"""
import struct
import sys
from pathlib import Path


def verify_icon(exe: Path, ico: Path) -> int:
    pe, icon = exe.read_bytes(), ico.read_bytes()

    def require(condition, why):
        if not condition:
            raise ValueError(why)

    def unpack(data, fmt, offset):
        return struct.unpack_from('<' + fmt, data, offset)

    header, = unpack(pe, 'I', 0x3C)
    require(pe[:2] == b'MZ' and pe[header:header+4] == b'PE\0\0', 'not PE')
    machine, section_count = unpack(pe, 'HH', header + 4)
    optional = header + 24
    optional_len, = unpack(pe, 'H', header + 20)
    require(machine == 0x8664 and unpack(pe, 'H', optional)[0] == 0x20B, 'not x64 PE32+')
    rsrc_rva, rsrc_size = unpack(pe, 'II', optional + 112 + 2 * 8)
    sections = [unpack(pe, 'IIII', optional + optional_len + i*40 + 8) for i in range(section_count)]

    def offset(rva, size):
        for _, va, raw_len, raw in sections:
            if va <= rva and rva + size <= va + raw_len and raw + rva-va+size <= len(pe):
                return raw + rva - va
        raise ValueError('resource RVA outside section')

    require(rsrc_size > 16, 'resource data missing')
    base = offset(rsrc_rva, rsrc_size)

    def entries(rel):
        require(0 <= rel <= rsrc_size - 16, 'resource directory out of range')
        named, numbered = unpack(pe, 'HH', base + rel + 12)
        require(rel + 16 + 8*(named+numbered) <= rsrc_size, 'resource directory truncated')
        return dict(unpack(pe, 'II', base + rel + 16 + 8*i) for i in range(named+numbered))

    def directory(raw):
        require(raw >> 31, 'directory expected')
        return raw & 0x7FFFFFFF

    def resource(kind, identifier):
        name = entries(directory(entries(0)[kind]))[identifier]
        variants = entries(directory(name)).values()
        require(len(variants) == 1, 'unexpected resource languages')
        leaf = next(iter(variants))
        require(leaf <= rsrc_size - 16, 'invalid data leaf')
        rva, size = unpack(pe, 'II', base + leaf)
        begin = offset(rva, size)
        return pe[begin:begin+size]

    group = resource(14, 101)
    header_ico = unpack(icon, 'HHH', 0)
    require(header_ico == unpack(group, 'HHH', 0) and header_ico[:2] == (0, 1) and header_ico[2], 'ICO group mismatch')
    for i in range(header_ico[2]):
        src, dest = 6+16*i, 6+14*i
        size, start = unpack(icon, 'II', src+8)
        group_size, image_id = unpack(group, 'IH', dest+8)
        require(icon[src:src+2] == group[dest:dest+2] and size == group_size and start+size <= len(icon), 'icon dimensions or size differ')
        require(resource(3, image_id) == icon[start:start+size], f'image {i+1} differs from source')
    return header_ico[2]


if __name__ == '__main__':
    print(f'OK: RT_GROUP_ICON/101, проверено изображений: {verify_icon(Path(sys.argv[1]), Path(sys.argv[2]))}')
