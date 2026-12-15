#!/usr/bin/env python3
"""Makes the iPad app's fonts from the desktop's own (frontend/node_modules/@fontsource-variable):
Source Sans 3 and Source Serif 4, SIL Open Font License 1.1. The web files are split by alphabet and
hold every weight; iOS wants one file for each weight. Needs `pip install fonttools brotli` and
`pnpm install` in frontend/.

The licence keeps the name "Source" for Adobe's own releases, so these changed copies are called
Quire Sans and Quire Serif. Their copyright and licence text stay inside the files.
"""
import pathlib
import shutil
import tempfile

from fontTools.merge import Merger
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ROOT = pathlib.Path(__file__).resolve().parents[2]
WEB = ROOT / "frontend/node_modules/@fontsource-variable"
OUT = ROOT / "ios/Quire/Fonts"
ALPHABETS = ["latin", "latin-ext", "vietnamese", "greek", "greek-ext", "cyrillic", "cyrillic-ext"]
NAMES = {400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold"}


def make(source, family, weight, italic):
    style = "italic" if italic else "normal"
    with tempfile.TemporaryDirectory() as tmp:
        parts = []
        for alphabet in ALPHABETS:
            web = WEB / source / "files" / f"{source}-{alphabet}-wght-{style}.woff2"
            if not web.exists():
                continue
            font = instantiateVariableFont(TTFont(web), {"wght": weight})
            font.flavor = None
            for table in ("STAT", "HVAR", "MVAR"):
                if table in font:
                    del font[table]
            part = f"{tmp}/{alphabet}.ttf"
            font.save(part)
            parts.append(part)
        font = Merger().merge(parts)
    name = ("Italic" if weight == 400 else NAMES[weight] + " Italic") if italic else NAMES[weight]
    postscript = f"{family.replace(' ', '')}-{name.replace(' ', '')}"
    table = font["name"]
    table.names = [n for n in table.names if n.nameID in (0, 5, 8, 9, 11, 12, 13, 14)]
    for i, value in {1: family if weight in (400, 700) else f"{family} {NAMES[weight]}", 2: name if weight in (400, 700) else ("Italic" if italic else "Regular"),
                     3: postscript, 4: f"{family} {name}", 6: postscript, 16: family, 17: name}.items():
        table.setName(value, i, 3, 1, 0x409)
        table.setName(value, i, 1, 0, 0)
    font["OS/2"].usWeightClass = weight
    font["OS/2"].fsSelection = (1 if italic else 0) | (32 if weight == 700 else 0) or 64
    font["head"].macStyle = (1 if weight == 700 else 0) | (2 if italic else 0)
    font.save(OUT / f"{postscript}.ttf")
    print(postscript, len(font.getBestCmap()), "characters", round((OUT / f"{postscript}.ttf").stat().st_size / 1024), "KB",
          "tnum" if any(f.FeatureTag == "tnum" for f in font["GSUB"].table.FeatureList.FeatureRecord) else "NO tnum")


OUT.mkdir(exist_ok=True)
for weight in NAMES:
    make("source-sans-3", "Quire Sans", weight, False)
make("source-sans-3", "Quire Sans", 400, True)
for weight in (400, 600):
    make("source-serif-4", "Quire Serif", weight, False)
shutil.copy(WEB / "source-sans-3/LICENSE", OUT / "OFL-Source-Sans-3.txt")
shutil.copy(WEB / "source-serif-4/LICENSE", OUT / "OFL-Source-Serif-4.txt")
