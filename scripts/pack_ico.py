"""Собрать многоразмерный icon.ico из PNG-файлов (PNG-входы, Vista+)."""
import os
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SIZES_DIR = os.path.join(ROOT, "src-tauri", "icons", "_ico_sizes")
OUT = os.path.join(ROOT, "src-tauri", "icons", "icon.ico")
SIZES = [256, 128, 64, 48, 32, 24, 16]

entries = []
for size in SIZES:
    path = os.path.join(SIZES_DIR, f"{size}.png")
    if not os.path.exists(path):
        print("missing", path)
        sys.exit(1)
    with open(path, "rb") as f:
        entries.append((size, f.read()))

header = struct.pack("<HHH", 0, 1, len(entries))
offset = 6 + 16 * len(entries)
directory = b""
data = b""
for size, png in entries:
    dim = 0 if size >= 256 else size
    directory += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(png), offset)
    offset += len(png)
    data += png
with open(OUT, "wb") as f:
    f.write(header + directory + data)
print("ICO written:", OUT, os.path.getsize(OUT), "bytes,", len(entries), "sizes")
