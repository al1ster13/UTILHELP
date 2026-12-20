"""Генерация иконок UTILHELP без внешних зависимостей (PNG + ICO с PNG-входом)."""
import os
import struct
import zlib

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src-tauri", "icons")
os.makedirs(OUT, exist_ok=True)


def rounded_rect(x, y, w, h, r):
    if x < 0 or y < 0 or x >= w or y >= h:
        return False
    cx = min(max(x, r), w - 1 - r)
    cy = min(max(y, r), h - 1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def draw(size):
    px = bytearray(size * size * 4)
    r = int(size * 0.22)
    # Геометрия: тёмный скруглённый квадрат, оранжевая лента-«U» и точка.
    bar_w = max(2, int(size * 0.13))
    left = int(size * 0.27)
    right = int(size * 0.73)
    top = int(size * 0.24)
    bottom = int(size * 0.72)
    for y in range(size):
        for x in range(size):
            i = (y * size + x) * 4
            # Прозрачный фон за пределами скруглённого квадрата.
            if not rounded_rect(x, y, size, size, r):
                px[i:i + 4] = b"\x00\x00\x00\x00"
                continue
            # Градиент графит → почти чёрный.
            t = y / max(1, size - 1)
            cr = int(32 - 12 * t)
            cg = int(34 - 12 * t)
            cb = int(40 - 12 * t)
            # Тонкая светлая обводка.
            if x < 1 or y < 1 or x >= size - 1 or y >= size - 1:
                cr, cg, cb = 74, 77, 86
            # Оранжевая «U»: две вертикальные стойки + нижняя дуга.
            in_left = left <= x < left + bar_w and top <= y <= bottom
            in_right = right - bar_w <= x < right and top <= y <= bottom
            in_bottom = left <= x < right and bottom - bar_w <= y <= bottom
            # Внутренняя выемка, чтобы получилась буква U, а не прямоугольник.
            in_hole = left + bar_w <= x < right - bar_w and top <= y < bottom - bar_w
            orange = (in_left or in_right or in_bottom) and not in_hole
            # Точка над правой стойкой.
            dot_cx, dot_cy, dot_r = right - bar_w / 2, size * 0.15, size * 0.045
            if (x - dot_cx) ** 2 + (y - dot_cy) ** 2 <= dot_r ** 2:
                orange = True
            if orange:
                # Лёгкий вертикальный градиент оранжевого.
                cr, cg, cb = 255, int(106 + 30 * (1 - t)), 26
            px[i:i + 4] = bytes((cr, cg, cb, 255))
    return bytes(px)


def png_bytes(size, rgba):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * stride:(y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")


def save_png(name, size):
    data = png_bytes(size, draw(size))
    with open(os.path.join(OUT, name), "wb") as f:
        f.write(data)
    return data


png32 = save_png("32x32.png", 32)
save_png("128x128.png", 128)
png256 = save_png("128x128@2x.png", 256)
save_png("icon.png", 256)
# ICO: один вход 256x256 с PNG-данными (поддерживается Windows Vista+ и tauri-build).
ico = struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png256), 22) + png256
with open(os.path.join(OUT, "icon.ico"), "wb") as f:
    f.write(ico)
print("icons written to", OUT)
