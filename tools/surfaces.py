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


if __name__ == "__main__":
    main()
