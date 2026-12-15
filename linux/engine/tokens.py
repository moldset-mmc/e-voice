"""Extract E2E pieces from the exact SHA-256-pinned SentencePiece model."""
from pathlib import Path
import sys


def vocab(binary: bytes):
    # Only the leading ModelProto.pieces and SentencePiece.piece are needed.
    # Both use one-byte lengths in this 4,026-piece vocabulary. Fail closed
    # if the export format ever changes rather than decoding the wrong IDs.
    offset = 0
    while binary[offset:offset+1] == b"\x0a":
        size = binary[offset+1]
        piece = binary[offset+2:offset+2+size]
        if size >= 128 or len(piece) != size or size < 3 or piece[0] != 10:
            raise ValueError("Unexpected SentencePiece field")
        n = piece[1]
        if n == 0 or n > size - 2:
            raise ValueError("Unexpected SentencePiece size")
        token = piece[2:2+n].decode("utf-8")
        if any(c in token for c in "\r\n\0"):
            raise ValueError("Illegal control character")
        yield token.replace("▁", " ")
        offset += 2 + size


if __name__ == "__main__":
    directory = Path(sys.argv[1])
    lexicon = list(vocab((directory / "rnnt_e2e_tokenizer.model").read_bytes()))
    if len(lexicon) != 4026 or lexicon[:2] != ["<unk>", " "]:
        raise ValueError("Expected GigaAM Multilingual v2 E2E vocabulary")
    (directory / "e2e.txt").write_text("\n".join(lexicon) + "\n", encoding="utf-8")
