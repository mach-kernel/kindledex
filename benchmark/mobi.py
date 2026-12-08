"""Read the PalmDOC text that a Kindledex lookup offset points to."""

from pathlib import Path
import struct


def unpack_text(block):
    text = bytearray()
    i = 0
    while i < len(block):
        c = block[i]
        i += 1
        if 1 <= c <= 8:
            text.extend(block[i:i+c])
            i += c
        elif c < 128:
            text.append(c)
        elif c >= 192:
            text.extend((32, c ^ 128))
        else:
            pair = (c << 8) | block[i]
            i += 1
            distance = (pair >> 3) & 2047
            if distance == 0 or distance > len(text):
                raise ValueError("Invalid PalmDOC back-reference")
            for _ in range((pair & 7) + 3):
                text.append(text[-distance])
    return text


def mobi_text(path, edition=None):
    data = Path(path).read_bytes()
    count, = struct.unpack_from(">H", data, 76)
    offsets = [struct.unpack_from(">I", data, 78 + 8*i)[0] for i in range(count)] + [len(data)]
    header = data[offsets[0]:offsets[1]]
    compression, _, length, records = struct.unpack_from(">HHIH", header)
    if data[60:68] != b"BOOKMOBI" or compression != 2:
        raise ValueError("Expected a PalmDOC dictionary")
    if edition is not None:
        locale, source, target = struct.unpack_from(">III", header, 92)
        required = 24 if edition == "ro" else 9
        if (locale & 255, source & 255, target & 255) != (24, 24, required):
            raise ValueError(f"Incorrect lookup languages for RO-{edition.upper()}")
        orth, = struct.unpack_from(">I", header, 40)
        if orth >= count or data[offsets[orth]:offsets[orth]+4] != b"INDX":
            raise ValueError("MOBI header does not point at its orthographic index")
    flags, = struct.unpack_from(">I", header, 240)
    text = bytearray()
    for n in range(1, records + 1):
        block = data[offsets[n]:offsets[n+1]]
        end = len(block)
        for _ in range((flags >> 1).bit_count()):
            size = 0
            for b in block[max(0,end-4):end]:
                if b & 128:
                    size = 0
                size = (size << 7) | (b & 127)
            if size == 0 or size > end:
                raise ValueError("Invalid MOBI trailing record size")
            end -= size
        if flags & 1:
            end -= (block[end-1] & 3) + 1
        text.extend(unpack_text(block[:end]))
    if len(text) != length:
        raise ValueError(f"Decoded {len(text)} text bytes, header declares {length}")
    return text
