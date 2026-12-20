"""Генерация монохромной иконки UTILHELP (монограмма UH на графитовой плитке).

Иконка намеренно без цветового акцента: графит, сталь и белый.
Рендер выполняется headless-Edge; затем scripts/build_icons.ps1 нарезает PNG/ICO.
"""
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "assets")
SRC_ASSETS = os.path.join(ROOT, "src", "assets")
EDGE = r"C:\Program Files (x86)\Microsoft\EdgeCore\159.0.4402.55\msedge.exe"


def build_svg() -> str:
    u = "M 112 194 L 172 158 L 172 338 L 242 378 L 242 100 L 302 100 L 302 416 L 232 462 L 112 396 Z"
    h_bar = "M 302 240 L 362 205 L 362 269 L 302 304 Z"
    h_stem = "M 362 174 L 422 140 L 422 404 L 362 404 Z"
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 512 512">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#30333a"/>
      <stop offset="0.48" stop-color="#1c1e22"/>
      <stop offset="1" stop-color="#0d0e10"/>
    </linearGradient>
    <radialGradient id="sheen" cx="0.34" cy="0.24" r="0.82">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.13"/>
      <stop offset="0.55" stop-color="#ffffff" stop-opacity="0.03"/>
      <stop offset="1" stop-color="#ffffff" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="steel" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#ffffff"/>
      <stop offset="1" stop-color="#e1e4e9"/>
    </linearGradient>
    <linearGradient id="rim" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.34"/>
      <stop offset="0.38" stop-color="#ffffff" stop-opacity="0.05"/>
      <stop offset="1" stop-color="#ffffff" stop-opacity="0.14"/>
    </linearGradient>
    <clipPath id="clip"><rect x="10" y="10" width="492" height="492" rx="112"/></clipPath>
  </defs>
  <rect x="10" y="10" width="492" height="492" rx="112" fill="url(#tile)"/>
  <g clip-path="url(#clip)">
    <rect x="10" y="10" width="492" height="492" fill="url(#sheen)"/>
    <path d="M10 372 L372 10 L492 10 L10 492 Z" fill="#ffffff" opacity="0.03"/>
    <g transform="translate(256 256) scale(1.08) translate(-267 -281)">
      <g fill="url(#steel)">
        <path d="{u}"/>
        <path d="{h_bar}"/>
        <path d="{h_stem}"/>
      </g>
    </g>
  </g>
  <rect x="13" y="13" width="486" height="486" rx="109" fill="none" stroke="url(#rim)" stroke-width="4"/>
</svg>'''


def main() -> int:
    os.makedirs(ASSETS, exist_ok=True)
    os.makedirs(SRC_ASSETS, exist_ok=True)
    svg = build_svg()
    svg_path = os.path.join(ASSETS, "icon.svg")
    src_svg_path = os.path.join(SRC_ASSETS, "icon.svg")
    html_path = os.path.join(ASSETS, "icon.html")
    out_path = os.path.join(ASSETS, "icon-source.png")
    with open(svg_path, "w", encoding="utf-8") as f:
        f.write(svg)
    with open(src_svg_path, "w", encoding="utf-8") as f:
        f.write(svg)
    html = f'''<!doctype html><html><head><meta charset="utf-8"><style>
    html,body{{margin:0;padding:0;background:transparent;width:1024px;height:1024px;overflow:hidden}}
    svg{{display:block;width:1024px;height:1024px}}
    </style></head><body>{svg}</body></html>'''
    with open(html_path, "w", encoding="utf-8") as f:
        f.write(html)
    edge = EDGE if os.path.exists(EDGE) else r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
    if not os.path.exists(edge):
        print("Edge не найден; SVG сохранён в", svg_path)
        return 1
    if os.path.exists(out_path):
        os.remove(out_path)
    args = [
        edge,
        "--headless=new",
        "--disable-gpu",
        "--hide-scrollbars",
        "--force-device-scale-factor=1",
        "--window-size=1024,1024",
        "--default-background-color=00000000",
        "--allow-file-access-from-files",
        f"--screenshot={out_path}",
        "file:///" + html_path.replace("\\", "/"),
    ]
    subprocess.run(args, check=False, timeout=90)
    if not os.path.exists(out_path):
        print("Не удалось отрендерить PNG через Edge; SVG сохранён в", svg_path)
        return 1
    print("icon source:", out_path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
