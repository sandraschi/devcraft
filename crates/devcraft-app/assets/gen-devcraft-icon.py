"""Generate DevCraft window/exe icon assets from an original mark.

Draws the same design as devcraft-icon.svg (deep teal board, cream
diamond outline, coral node dot), then writes:
  - icon-256.png (runtime window icon, RGBA)
  - app.ico (Explorer exe icon, 16/32/48/256)
Run: python gen-devcraft-icon.py  (from this directory)
"""
from PIL import Image, ImageDraw

SIZE = 256
TEAL = (31, 58, 68, 255)
CREAM = (245, 239, 224, 255)
CORAL = (255, 107, 74, 255)

TOP = (128, 84)
RIGHT = (172, 152)
BOTTOM = (128, 220)
LEFT = (84, 152)

img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle([8, 8, 248, 248], radius=52, fill=TEAL)
d.line([TOP, RIGHT, BOTTOM, LEFT, TOP], fill=CREAM, width=26, joint="curve")
d.ellipse([TOP[0] - 12, TOP[1] - 12, TOP[0] + 12, TOP[1] + 12], fill=CORAL)

img.save("icon-256.png")
img.convert("RGBA").save("app.ico", sizes=[(16, 16), (32, 32), (48, 48), (256, 256)])
print("wrote icon-256.png and app.ico")
