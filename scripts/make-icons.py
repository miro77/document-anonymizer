"""Draws the app icons in web/icons: a page with text lines, one of them
blacked out. Run once; the PNGs are in git.  python3 scripts/make-icons.py"""
from pathlib import Path
from PIL import Image, ImageDraw

out = Path(__file__).resolve().parent.parent / "web" / "icons"
out.mkdir(exist_ok=True)
NAVY, PAGE, LINE, BAR = "#1f3a5f", "#ffffff", "#b8c2cf", "#111111"

def icon(size, maskable=False):
    s = size / 512
    img = Image.new("RGBA", (size, size), NAVY if maskable else (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    if not maskable:
        d.rounded_rectangle([0, 0, size - 1, size - 1], radius=96 * s, fill=NAVY)
    # Maskable icons must keep their content inside the central 80 %.
    k = 0.78 if maskable else 1.0
    def box(x0, y0, x1, y1):
        c = 256
        return [((c + (v - c) * k) * s) for v in (x0, y0, x1, y1)]
    d.rounded_rectangle(box(136, 96, 376, 416), radius=18 * s * k, fill=PAGE)
    for i, y in enumerate(range(150, 380, 44)):
        x1 = 330 if i % 2 else 336
        d.rounded_rectangle(box(176, y, x1, y + 16), radius=8 * s * k, fill=BAR if i == 2 else LINE)
    d.rounded_rectangle(box(176, 238 - 6, 336, 238 + 22), radius=6 * s * k, fill=BAR)
    return img

for size in (180, 192, 512):
    icon(size).save(out / f"{size}.png", optimize=True)
icon(512, maskable=True).save(out / "512-maskable.png", optimize=True)
print("icons written to", out)
