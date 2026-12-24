"""Draws icon.svg and claunch1ms.ico: a graphite tile with four keys, one lit.

Each size of the .ico is drawn on its own, so that edges fall on whole pixels.
Needs rsvg-convert and Pillow:  python assets/make_icons.py
"""

import io
import struct
import subprocess
from pathlib import Path

HERE = Path(__file__).parent
SIZES = [16, 20, 24, 28, 32, 40, 48, 64, 128, 256]


def svg(size: int, comment: str = "") -> str:
    """The icon on a grid of `size` pixels, with whole numbers where it matters."""
    unit = size / 32
    tile = 0 if size < 24 else round(1.25 * unit)
    side = size - 2 * tile
    gap = max(1, round(3 * unit))
    # The four keys and the gap between them, centred on the tile.
    key = int(9.2 * unit + 0.5)
    if (side - 2 * key - gap) % 2:
        gap += 1
    start = tile + (side - 2 * key - gap) // 2
    second = start + key + gap
    round_key = round(2.4 * unit, 2)
    keys = "\n  ".join(
        f'<rect x="{x}" y="{y}" width="{key}" height="{key}" rx="{round_key}" fill="url(#{fill})"/>'
        for x, y, fill in [
            (start, start, "lit"),
            (second, start, "key"),
            (start, second, "key"),
            (second, second, "key"),
        ]
    )
    glow = (
        f'<rect x="{start}" y="{start}" width="{key}" height="{key}" rx="{round_key}" '
        f'fill="#4c97ff" opacity="0.75" filter="url(#glow)"/>\n  '
        if size >= 32
        else ""
    )
    line = max(0.5, 0.5 * unit)
    return f"""{comment}<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#2b3038"/>
      <stop offset="1" stop-color="#0f1216"/>
    </linearGradient>
    <linearGradient id="key" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#f4f6f9"/>
      <stop offset="1" stop-color="#c3cad4"/>
    </linearGradient>
    <linearGradient id="lit" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#7db4ff"/>
      <stop offset="1" stop-color="#2f7df0"/>
    </linearGradient>
    <filter id="glow" x="-60%" y="-60%" width="220%" height="220%">
      <feGaussianBlur stdDeviation="{round(1.6 * unit, 2)}"/>
    </filter>
  </defs>
  <rect x="{tile}" y="{tile}" width="{side}" height="{side}" rx="{round(7 * unit, 2)}" fill="url(#tile)"/>
  <rect x="{tile + line / 2}" y="{tile + line / 2}" width="{side - line}" height="{side - line}" rx="{round(6.75 * unit, 2)}" fill="none" stroke="#fff" stroke-opacity="0.14" stroke-width="{line}"/>
  {glow}{keys}
</svg>
"""


def png(size: int) -> bytes:
    made = subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size)], input=svg(size).encode(), capture_output=True, check=True
    )
    return made.stdout


def bitmap(data: bytes) -> bytes:
    """An icon image the old way, as pixels: every program can read those."""
    from PIL import Image

    image = Image.open(io.BytesIO(data)).convert("RGBA").transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    size = image.width
    red, green, blue, alpha = image.split()
    pixels = Image.merge("RGBA", (blue, green, red, alpha)).tobytes()
    mask = bytes(((size + 31) // 32) * 4 * size)
    return struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, len(pixels), 0, 0, 0, 0) + pixels + mask


def main() -> None:
    comment = "<!-- The icon of claunch1ms: four keys, one lit. Drawn by make_icons.py. -->\n"
    (HERE / "icon.svg").write_text(svg(32, comment), encoding="utf-8", newline="\n")
    images = [(size, png(size)) for size in SIZES]
    images = [(size, data if size >= 128 else bitmap(data)) for size, data in images]
    head = struct.pack("<HHH", 0, 1, len(images))
    offset = len(head) + 16 * len(images)
    entries = b""
    for size, data in images:
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    (HERE / "claunch1ms.ico").write_bytes(head + entries + b"".join(data for _, data in images))


if __name__ == "__main__":
    main()
