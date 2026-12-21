"""Generate the monochrome 888Player icon (PNG + multi-size ICO)."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icons"
OUT.mkdir(parents=True, exist_ok=True)

S = 512
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)

# Rounded black tile with a thin light rim.
d.rounded_rectangle((8, 8, S - 8, S - 8), radius=96, fill=(16, 16, 16, 255),
                    outline=(235, 235, 235, 255), width=10)

# Three white "8" digits with increasing brightness, plus a dark inner cut.
font_path = Path("C:/Windows/Fonts/segoeuib.ttf")
font = ImageFont.truetype(str(font_path), 250) if font_path.exists() else ImageFont.load_default()
text = "888"
d.text((S / 2, S / 2 - 18), text, font=font, fill=(245, 245, 245, 255),
       anchor="mm")

# Small play glyph under the wordmark.
d.polygon([(S / 2 - 26, 400), (S / 2 - 26, 460), (S / 2 + 34, 430)],
          fill=(200, 200, 200, 255))

img.save(OUT / "app.png")
img.save(OUT / "app.ico", sizes=[(256, 256), (128, 128), (64, 64), (48, 48),
                                 (32, 32), (16, 16)])
print(OUT / "app.png")
