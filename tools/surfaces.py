#!/usr/bin/env python3
"""Paints the materials of Cino UI for the extension, with the code of the app.

    pip install pillow
    python3 tools/surfaces.py

Writes `extension/src/look/*.webp`. The extension puts them around its boxes as
`border-image`, so a card there is the same picture as a card in the app.
"""

import os
import pathlib
import subprocess
import tempfile

from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "extension" / "src" / "look"

# Ink draws no cards and has no edge around a well.
LEFT_OUT = {"ink-light-card", "ink-dark-card"}


def main():
    OUT.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as made:
        test = ["cargo", "test", "--locked", "-p", "vault-app", "surfaces", "--", "--ignored"]
        subprocess.run(test, cwd=ROOT, env={**os.environ, "HOME_VAULT_SURFACES": made}, check=True)
        for old in OUT.glob("*.webp"):
            old.unlink()
        for path in sorted(pathlib.Path(made).glob("*.png")):
            if path.stem in LEFT_OUT or (path.stem.endswith("-rule") and not path.stem.startswith("ink")):
                continue
            picture = Image.open(path)
            if path.stem.endswith("-ground"):
                picture = picture.convert("RGB")
            if path.stem.endswith("-scene"):
                # It stands at the foot of the page, with no room around it.
                picture = picture.crop((48, 48, picture.width - 48, picture.height - 48))
                if path.stem.startswith("porcelain"):
                    # The cloud above the water would be cut in half.
                    sky = (0, 0, picture.width * 2 // 5, picture.height // 6)
                    picture.paste((0, 0, 0, 0), sky)
            # The grain of a page is so faint that a strong squeeze makes squares of it.
            quality = 97 if path.stem.endswith("-ground") else 82
            picture.save(OUT / f"{path.stem}.webp", quality=quality, alpha_quality=90, method=6)

    noel()


# In units of the picture: its size, and the room around it.
LARGE, MARGIN = 2.4, 18


def put(scene, picture, left, foot, high):
    """Lets a picture, `high` without its margin, stand on `foot`. The scene has
    two pixels for each point."""
    part = 2 * high / (picture.height / LARGE - 2 * MARGIN)
    size = [round(side / LARGE * part) for side in picture.size]
    x, y = round(2 * left - MARGIN * part), round(2 * (foot - high) - MARGIN * part)
    box = (x, y, x + size[0], y + size[1])
    small = picture.convert("RGBa").resize(size, Image.LANCZOS).convert("RGBA")
    scene.paste(Image.alpha_composite(scene.crop(box), small), box)


def noel():
    """What stands at the foot of the pop-up, and beside the lock, at Christmas."""
    with tempfile.TemporaryDirectory() as made:
        paint = ["cargo", "run", "--locked", "-p", "vault-town", "--example", "noel", "--", made]
        subprocess.run(paint, cwd=ROOT, check=True)
        for shade in ("light", "dark"):
            of = {name: Image.open(pathlib.Path(made) / f"{name}-{shade}.png") for name in ("sleigh", "tree", "snowman", "presents", "snow")}
            foot = Image.new("RGBA", (720, 216))
            # Only the crest of the hill.
            snow = of["snow"].crop((100, 60, 820, 160))
            foot.alpha_composite(snow, (0, 150))
            put(foot, of["tree"], 14, 100, 88)
            put(foot, of["presents"], 58, 101, 20)
            put(foot, of["snowman"], 96, 101, 36)
            put(foot, of["sleigh"], 130, 70, 58)
            yard = Image.new("RGBA", (560, 460))
            put(yard, of["tree"], 16, 214, 190)
            put(yard, of["presents"], 114, 214, 42)
            put(yard, of["snowman"], 184, 214, 64)
            for name, picture in (("foot", foot), ("yard", yard)):
                picture.save(OUT / f"wool-{shade}-{name}.webp", quality=88, alpha_quality=90, method=6)


if __name__ == "__main__":
    main()
