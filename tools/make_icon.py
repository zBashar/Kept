# Draws res/app.ico: a folder in the shape of a tab. Only a placeholder until there is a real logo.
import os
from PIL import Image, ImageDraw

def draw(size):
    s = size * 8
    im = Image.new("RGBA", (s, s))
    d = ImageDraw.Draw(im)
    u = s / 32
    d.rounded_rectangle([3 * u, 5 * u, 17 * u, 20 * u], 2.5 * u, fill=(0, 95, 184, 255))
    d.rounded_rectangle([3 * u, 9 * u, 29 * u, 27 * u], 2.5 * u, fill=(0, 95, 184, 255))
    d.rounded_rectangle([3 * u, 13 * u, 29 * u, 27 * u], 2.5 * u, fill=(96, 205, 255, 255))
    return im.resize((size, size), Image.LANCZOS)

sizes = [16, 20, 24, 32, 48, 64, 256]
images = [draw(n) for n in sizes]
images[-1].save(os.path.join(os.path.dirname(__file__), "..", "res", "app.ico"), sizes=[(n, n) for n in sizes], append_images=images[:-1])
