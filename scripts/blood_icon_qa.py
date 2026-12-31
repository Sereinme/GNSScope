#!/usr/bin/env python3
"""Check that the Blood executable embeds every size of GNSScope's ICO."""

from pathlib import Path
import struct
import sys


def verify(executable):
    root = Path(__file__).resolve().parents[1]
    ico = (root / 'packaging/windows/GNSScope.ico').read_bytes()
    if (root / 'blood/desktop/native/GNSScope.ico').read_bytes() != ico:
        raise ValueError('Stale copy of the application icon')
    image = executable.read_bytes()
    reserved, kind, count = struct.unpack_from('<HHH', ico)
    sizes = [16, 24, 32, 48, 64, 128, 256]
    if (reserved, kind, count) != (0, 1, len(sizes)) or image[:2] != b'MZ':
        raise ValueError('Expected the Windows application and a seven-image ICO')
    for i, size in enumerate(sizes):
        length, start = struct.unpack_from('<II', ico, 6 + 16*i + 8)
        pixels = ico[start:start + length]
        if (len(pixels) != length or not pixels.startswith(b'\x89PNG\r\n\x1a\n') or
                struct.unpack_from('>II', pixels, 16) != (size, size) or pixels not in image):
            raise ValueError(f'Missing or damaged {size} px application icon')
    print('Embedded Windows icons verified at', *sizes)


if __name__ == '__main__':
    verify(Path(sys.argv[1]))
