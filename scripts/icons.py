"""Prepares the application icons from docs/design/icone: `python scripts/icons.py`.

Needs Pillow. The same head is used on light and dark taskbars; the "action needed" badge changes color
and keeps a transparent edge, to stay readable at 16 pixels.
"""
import shutil
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "docs/design/icone"
OUT = ROOT / "src-tauri/icons"
SIZES = [16, 20, 24, 32, 40, 48]
BADGES = {"dark": (255, 176, 46), "light": (201, 74, 0)}
ZOOM = 16


def disc(size, radius):
    """Smooth disc, in the bottom right corner of an icon of side `size`."""
    mask = Image.new("L", (size * ZOOM, size * ZOOM))
    c = size * 0.73 * ZOOM
    r = radius * ZOOM
    ImageDraw.Draw(mask).ellipse((c - r, c - r, c + r, c + r), fill=255)
    return mask.resize((size, size), Image.Resampling.BOX)


def alert(head, color):
    size = head.width
    radius = size * 0.27
    cut = head.copy()
    ring = disc(size, radius + size / 16)
    cut.putalpha(ImageChops.multiply(head.getchannel("A"), ImageChops.invert(ring)))
    badge = Image.new("RGBA", head.size, color)
    badge.putalpha(disc(size, radius))
    return Image.alpha_composite(cut, badge)


def main():
    master = Image.open(SOURCE / "razzia-tete-1024.png").convert("RGBA")
    # Every bit of space counts at 16 pixels: empty margins are removed.
    box = master.getchannel("A").point(lambda a: 255 if a > 16 else 0).getbbox()
    side = max(box[2] - box[0], box[3] - box[1])
    square = Image.new("RGBA", (side, side))
    crop = master.crop(box)
    square.paste(crop, ((side - crop.width) // 2, (side - crop.height) // 2))

    shutil.copyfile(SOURCE / "razzia.ico", OUT / "icon.ico")
    sheet = Image.new("RGBA", (4 * 52, len(SIZES) * 52))
    for row, size in enumerate(SIZES):
        head = square.resize((size, size), Image.Resampling.LANCZOS)
        for col, (theme, color) in enumerate(BADGES.items()):
            marked = alert(head, color)
            head.save(OUT / f"tray/{theme}-{size}.png", optimize=True)
            marked.save(OUT / f"tray/{theme}-alert-{size}.png", optimize=True)
            back = (32, 32, 32, 255) if theme == "dark" else (238, 238, 238, 255)
            for i, image in enumerate((head, marked)):
                cell = Image.new("RGBA", (52, 52), back)
                cell.alpha_composite(image, (2, 2))
                sheet.paste(cell, ((col * 2 + i) * 52, row * 52))
    # Control sheet, outside the repository.
    if len(sys.argv) > 1:
        sheet.resize((sheet.width * 5, sheet.height * 5), Image.Resampling.NEAREST).save(sys.argv[1])


main()
