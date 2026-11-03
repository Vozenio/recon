#!/usr/bin/env python3
"""Regenerate the checked-in macOS and Windows icons on macOS."""

from pathlib import Path
import shutil
import subprocess
import tempfile

from PIL import Image, ImageDraw


ROOT = Path(__file__).resolve().parent
SIZES = (16, 24, 32, 48, 64, 128, 256, 512, 1024)
# macOS icon grid: an 824px rounded tile centred on a 1024px canvas.
CANVAS, TILE, OFFSET, RADIUS = 1024, 824, 100, 185
# Square around the face, in master-canvas pixels, used where the whole
# portrait would collapse into a blur.
FACE = (220, 190, 820, 790)
# The supplied artwork includes a white presentation background and drop shadow.
ARTWORK_SIZE = (1254, 1254)
ARTWORK_TILE = (118, 110, 1134, 1126)


def tile_mask():
    scale = 4
    mask = Image.new("L", (TILE * scale, TILE * scale), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, TILE * scale - 1, TILE * scale - 1), radius=RADIUS * scale, fill=255
    )
    return mask.resize((TILE, TILE), Image.LANCZOS)


def application_master():
    artwork = Image.open(ROOT / "artwork.png").convert("RGBA")
    if artwork.size != ARTWORK_SIZE:
        raise SystemExit(f"artwork.png must be {ARTWORK_SIZE[0]}x{ARTWORK_SIZE[1]}")
    tile = artwork.crop(ARTWORK_TILE).resize((TILE, TILE), Image.LANCZOS)
    tile.putalpha(tile_mask())
    canvas = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    canvas.paste(tile, (OFFSET, OFFSET))
    return canvas


def face_closeup(master):
    tile = master.crop(FACE).resize((TILE, TILE), Image.LANCZOS)
    tile.putalpha(tile_mask())
    canvas = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    canvas.paste(tile, (OFFSET, OFFSET), tile)
    return canvas


def main():
    if not shutil.which("iconutil"):
        raise SystemExit("Missing iconutil; see icon/README.md")
    master = application_master()
    closeup = face_closeup(master)
    # Detail follows physical pixels: @2x assets retain more detail than @1x.
    images = {
        size: (closeup if size <= 32 else master).resize((size, size), Image.LANCZOS)
        for size in SIZES
    }
    with tempfile.TemporaryDirectory(prefix="recon-icons-") as staging:
        staging = Path(staging)
        iconset = staging / "Recon.iconset"
        iconset.mkdir()
        for logical in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                suffix = "@2x" if scale == 2 else ""
                images[logical * scale].save(
                    iconset / f"icon_{logical}x{logical}{suffix}.png", optimize=True
                )
        ico_sizes = [(size, size) for size in SIZES if size <= 256]
        images[256].save(
            staging / "Recon.ico",
            sizes=ico_sizes,
            append_images=[images[size] for size in SIZES if size < 256],
        )
        subprocess.run(
            ["iconutil", "-c", "icns", str(iconset), "-o", str(staging / "Recon.icns")],
            check=True,
        )
        master.save(staging / "recon.png", optimize=True)
        # Publish only after both platform containers have been generated.
        shutil.copytree(iconset, ROOT / "Recon.iconset", dirs_exist_ok=True)
        for name in ("recon.png", "Recon.icns", "Recon.ico"):
            shutil.copyfile(staging / name, ROOT / name)
    print("Updated recon.png, Recon.iconset, Recon.icns and Recon.ico from artwork.png")


if __name__ == "__main__":
    main()
