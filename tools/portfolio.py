"""Draws the sample folder for the pictures of Kept: the work of an invented design studio for an invented coffee
roaster. Everything is drawn here, nothing is taken from anywhere. Run: python3 tools/portfolio.py tests/portfolio"""
import io, math, struct, subprocess, sys, zipfile
from PIL import Image, ImageDraw, ImageFont, ImageFilter

out = sys.argv[1] if len(sys.argv) > 1 else "tests/portfolio"
F = "/usr/share/fonts/opentype/inter/"
SERIF = "/usr/share/fonts/opentype/urw-base35/C059-"
def inter(size, weight="Bold", display=True): return ImageFont.truetype(f"{F}{'InterDisplay' if display else 'Inter'}-{weight}.otf", size)
def serif(size, style="Italic"): return ImageFont.truetype(f"{SERIF}{style}.otf", size)

SAND, CLAY, INK, CREAM, SAGE, SUN, NIGHT = (232, 207, 170), (196, 98, 58), (28, 24, 22), (247, 240, 228), (92, 122, 98), (242, 178, 62), (24, 38, 52)

def canvas(w, h, colour):
    im = Image.new("RGB", (w * 2, h * 2), colour)
    return im, ImageDraw.Draw(im)
def done(im): return im.resize((im.width // 2, im.height // 2), Image.LANCZOS)
def spaced(d, xy, text, font, fill, gap):
    x, y = xy
    for ch in text:
        d.text((x, y), ch, font=font, fill=fill)
        x += d.textlength(ch, font=font) + gap
def dunes(d, w, h, top, colours):
    for k, colour in enumerate(colours):
        base = top + k * (h - top) / len(colours)
        pts = [(0, h)] + [(x, base + math.sin(x / w * math.pi * (1.3 + k * 0.6) + k * 1.7) * h * 0.035 + math.sin(x / w * 9 + k) * h * 0.008) for x in range(0, w + 1, 8)] + [(w, h)]
        d.polygon(pts, fill=colour)

def poster():
    w, h = 1200, 1700
    im, d = canvas(w, h, CREAM); W, H = im.size
    d.ellipse((W * 0.5 - 420, 420, W * 0.5 + 420, 1260), fill=SUN)
    dunes(d, W, H, H * 0.52, [(214, 150, 96), CLAY, (150, 68, 44), (96, 44, 34)])
    spaced(d, (150, 150), "DUNE", inter(360, "Black"), INK, 26)
    d.text((158, 640), "coffee roasters", font=serif(132), fill=INK)
    d.text((150, H - 300), "Slow roasted, small batches.", font=inter(72, "Medium"), fill=CREAM)
    d.text((150, H - 200), "Riyadh  ·  Jeddah  ·  AlUla", font=inter(54, "Regular"), fill=(240, 214, 190))
    d.text((W - 150 - d.textlength("No. 07", font=inter(54, "SemiBold")), 190), "No. 07", font=inter(54, "SemiBold"), fill=INK)
    return done(im)

def square():
    w = 1400
    im, d = canvas(w, w, SAGE); W = im.width
    for k in range(7):
        r = 300 + k * 190
        d.arc((W - r, W - r, W + r, W + r), 180, 270, fill=(120, 150, 124) if k % 2 else (74, 102, 80), width=44)
    d.text((170, 200), "Slow", font=serif(520), fill=CREAM)
    d.text((170, 700), "mornings", font=serif(520), fill=CREAM)
    d.rounded_rectangle((170, W - 520, 1010, W - 380), 70, fill=SUN)
    d.text((230, W - 506), "New: single origin", font=inter(84, "SemiBold"), fill=INK)
    d.text((170, W - 260), "DUNE", font=inter(110, "Black"), fill=CREAM)
    return done(im)

def bag(d, x, y, w, h, body, label, word):
    d.rounded_rectangle((x, y, x + w, y + h), 46, fill=body)
    d.rectangle((x, y, x + w, y + 90), fill=tuple(max(0, c - 26) for c in body))
    d.rounded_rectangle((x + w * 0.14, y + h * 0.3, x + w * 0.86, y + h * 0.78), 24, fill=label)
    d.ellipse((x + w * 0.38, y + h * 0.35, x + w * 0.62, y + h * 0.35 + w * 0.24), fill=SUN)
    f = inter(int(w * 0.17), "Black")
    d.text((x + w / 2 - d.textlength("DUNE", font=f) / 2, y + h * 0.52), "DUNE", font=f, fill=INK)
    f = serif(int(w * 0.085))
    d.text((x + w / 2 - d.textlength(word, font=f) / 2, y + h * 0.66), word, font=f, fill=INK)

def mockup():
    w, h = 1800, 1200
    im, d = canvas(w, h, (226, 214, 198)); W, H = im.size
    d.rectangle((0, H * 0.7, W, H), fill=(206, 190, 170))
    shade = Image.new("RGBA", im.size, (0, 0, 0, 0)); s = ImageDraw.Draw(shade)
    for x in (520, 1420, 2320): s.ellipse((x - 80, H * 0.7 - 40, x + 840, H * 0.7 + 130), fill=(60, 40, 30, 90))
    im.paste(Image.alpha_composite(im.convert("RGBA"), shade.filter(ImageFilter.GaussianBlur(40))).convert("RGB"))
    d = ImageDraw.Draw(im)
    bag(d, 520, 520, 760, 1200, CLAY, CREAM, "Ethiopia")
    bag(d, 1420, 420, 760, 1300, NIGHT, CREAM, "Yemen")
    bag(d, 2320, 520, 760, 1200, SAGE, CREAM, "Colombia")
    return done(im)

def moodboard():
    w, h = 1800, 1200
    im, d = canvas(w, h, (238, 232, 222)); W, H = im.size
    tiles = [(80, 80, 1240, 1120, CLAY), (1320, 80, 2300, 760, SAND), (2380, 80, 3520, 760, NIGHT), (1320, 840, 1900, 1120, SUN), (1980, 840, 3520, 1120, SAGE),
             (80, 1200, 900, 2320, SAND), (980, 1200, 2300, 2320, INK), (2380, 1200, 3520, 1700, CREAM), (2380, 1780, 3520, 2320, CLAY)]
    for l, t, r, b, c in tiles: d.rounded_rectangle((l, t, r, b), 28, fill=c)
    d.ellipse((300, 240, 1020, 960), fill=SUN)
    dunes(ImageDraw.Draw(im), 1240, 1120, 760, [(150, 68, 44), (96, 44, 34)]); d.rectangle((0, 0, 79, H), fill=(238, 232, 222)); d.rectangle((0, 1121, 1240, 1199), fill=(238, 232, 222))
    d.text((1100, 1420), "Aa", font=serif(560), fill=CREAM)
    d.text((1100, 2060), "Inter Display", font=inter(76, "Medium"), fill=SAND); d.text((1100, 2160), "& a warm serif", font=serif(76), fill=SAND)
    for k, c in enumerate([CLAY, SUN, SAGE, NIGHT, INK]): d.ellipse((2460 + k * 200, 1310, 2620 + k * 200, 1470), fill=c)
    d.text((2460, 1540), "Palette v3", font=inter(64, "SemiBold"), fill=INK)
    d.text((2460, 240), "warm,\nquiet,\nhonest.", font=serif(150), fill=CREAM, spacing=10)
    return done(im)

def social():
    w, h = 1080, 1350
    im, d = canvas(w, h, NIGHT); W, H = im.size
    d.ellipse((W - 900, 200, W + 300, 1400), fill=CLAY); d.ellipse((W - 640, 460, W + 40, 1140), fill=SUN)
    d.text((120, H - 1000), "Open", font=inter(330, "Black"), fill=CREAM)
    d.text((120, H - 660), "till late.", font=serif(300), fill=CREAM)
    d.text((120, H - 240), "Thursdays and Fridays, until 1 am", font=inter(64, "Medium"), fill=SAND)
    return done(im)

def logo(w=1600, h=1000, ground=CREAM, ink=INK):
    im, d = canvas(w, h, ground); W, H = im.size
    d.ellipse((W / 2 - 300, 330, W / 2 + 300, 930), fill=SUN)
    d.polygon([(W / 2 - 520, 930)] + [(W / 2 - 520 + x, 930 - math.sin(x / 1040 * math.pi) * 150 - math.sin(x / 1040 * math.pi * 3) * 26) for x in range(0, 1041, 8)] + [(W / 2 + 520, 930)], fill=CLAY)
    f = inter(380, "Black"); tw = d.textlength("DUNE", font=f) + 3 * 30
    spaced(d, (W / 2 - tw / 2, 1010), "DUNE", f, ink, 30)
    f = serif(120); d.text((W / 2 - d.textlength("coffee roasters", font=f) / 2, 1450), "coffee roasters", font=f, fill=ink)
    return done(im)

def guide_page(n, title, body):
    w, h = 1240, 1754
    im, d = canvas(w, h, CREAM if n else CLAY); W, H = im.size
    if n == 0:
        d.ellipse((W / 2 - 520, 700, W / 2 + 520, 1740), fill=SUN); dunes(d, W, H, H * 0.5, [(150, 68, 44), (96, 44, 34), INK])
        spaced(d, (200, 240), "DUNE", inter(420, "Black"), CREAM, 30)
        d.text((210, H - 520), "Brand guidelines", font=serif(190), fill=CREAM); d.text((210, H - 280), "Version 3  ·  December 2026", font=inter(64, "Medium"), fill=SAND)
        return done(im)
    d.text((200, 190), f"0{n}", font=inter(64, "SemiBold"), fill=CLAY); d.text((200, 290), title, font=serif(220), fill=INK)
    d.line((200, 600, W - 200, 600), fill=INK, width=4)
    y = 680
    for line in body:
        d.text((200, y), line, font=inter(58, "Regular", False), fill=(60, 54, 50)); y += 92
    y += 80
    if n == 1:
        small = logo(1000, 620).resize((2000, 1240)); im.paste(small, (240, y)); d.rectangle((240, y, 2240, y + 1240), outline=(210, 200, 186), width=4)
        dark = logo(480, 300, NIGHT, CREAM).resize((960, 600)); im.paste(dark, (240, y + 1320)); lightc = logo(480, 300, SAND, INK).resize((960, 600)); im.paste(lightc, (1280, y + 1320))
    if n == 2:
        for k, (c, name, code) in enumerate([(CLAY, "Clay", "#C4623A"), (SUN, "Sun", "#F2B23E"), (SAGE, "Sage", "#5C7A62"), (NIGHT, "Night", "#182634"), (SAND, "Sand", "#E8CFAA"), (INK, "Ink", "#1C1816")]):
            x, yy = 200 + (k % 3) * 700, y + (k // 3) * 900
            d.rounded_rectangle((x, yy, x + 640, yy + 640), 36, fill=c)
            d.text((x, yy + 670), name, font=inter(72, "SemiBold"), fill=INK); d.text((x, yy + 760), code, font=inter(54, "Regular", False), fill=(110, 100, 94))
    if n == 3:
        d.text((200, y), "Aa", font=inter(700, "Black"), fill=INK); d.text((1250, y + 40), "Aa", font=serif(700), fill=CLAY)
        d.text((200, y + 900), "Inter Display Black", font=inter(100, "Black"), fill=INK); d.text((1250, y + 900), "A warm serif, italic", font=serif(100), fill=CLAY)
        d.text((200, y + 1100), "Slow roasted, small batches.", font=inter(150, "Bold"), fill=INK)
        d.text((200, y + 1320), "From the highlands to your cup, with nothing in a hurry.", font=serif(84), fill=(60, 54, 50))
    if n == 4:
        p = poster().resize((960, 1360)); im.paste(p, (200, y)); s = square().resize((1000, 1000)); im.paste(s, (1260, y)); m = social().resize((1000, 1250)); im.paste(m, (1260, y + 1080))
    f = inter(44, "Medium", False); d.text((200, H - 190), "Dune Coffee Roasters  ·  Brand guidelines", font=f, fill=(130, 120, 112)); d.text((W - 200 - d.textlength(str(n + 1), font=f), H - 190), str(n + 1), font=f, fill=(130, 120, 112))
    return done(im)

def psd(art, path):
    w, t = art.size
    def pack(row):
        o, i = bytearray(), 0
        while i < len(row):
            run = 1
            while i + run < len(row) and run < 128 and row[i + run] == row[i]: run += 1
            if run > 1: o += bytes([257 - run, row[i]]); i += run
            else:
                j = i
                while j < len(row) and j - i < 128 and (j + 1 >= len(row) or row[j + 1] != row[j]): j += 1
                o += bytes([j - i - 1]) + row[i:j]; i = j
        return bytes(o)
    rows = [pack(ch.tobytes()[y * w:(y + 1) * w]) for ch in art.split() for y in range(t)]
    small = art.copy(); small.thumbnail((160, 160)); j = io.BytesIO(); small.save(j, "JPEG", quality=88); j = j.getvalue()
    sw, sh = small.size; line = (sw * 24 + 31) // 32 * 4
    thumb = struct.pack(">IIIIIIHH", 1, sw, sh, line, line * sh, len(j), 24, 1) + j
    res = b"8BIM" + struct.pack(">H", 1036) + b"\0\0" + struct.pack(">I", len(thumb)) + thumb + (b"\0" if len(thumb) % 2 else b"")
    open(path, "wb").write(b"8BPS" + struct.pack(">H6xHIIHH", 1, 3, t, w, 8, 3) + struct.pack(">I", 0) + struct.pack(">I", len(res)) + res + struct.pack(">I", 0) + struct.pack(">H", 1) + b"".join(struct.pack(">H", len(r)) for r in rows) + b"".join(rows))

P, S, M, B, O, L = poster(), square(), mockup(), moodboard(), social(), logo()
P.save(f"{out}/Poster A2.png"); S.save(f"{out}/Square poster.png"); M.save(f"{out}/Packaging mockup.jpg", quality=92); B.save(f"{out}/Moodboard.jpg", quality=92); O.save(f"{out}/Social post.png")
L.save(f"{out}/Logo.ai", "PDF", resolution=150); L.save(f"{out}/Logo.png")
pages = [guide_page(0, "", []), guide_page(1, "The logo", ["The sun over a dune, with the name set wide below it.", "Keep clear space of one sun around it. Never stretch it."]),
         guide_page(2, "Colour", ["Six colours, taken from sand, clay and the evening sky.", "Clay and Sun lead. Night and Ink carry the words."]),
         guide_page(3, "Type", ["Two voices: a strong sans for names and facts,", "and a warm italic serif for everything said softly."]),
         guide_page(4, "In use", ["Posters, social posts and packaging share one rule:", "one big shape, one line of type, and room to breathe."])]
pages[0].save(f"{out}/Brand guidelines.pdf", "PDF", resolution=150, save_all=True, append_images=pages[1:])
psd(P.resize((900, 1275)), f"{out}/Poster.psd"); psd(M.resize((1200, 800)), f"{out}/Packaging.psd")
# A short film: the sun rises behind the dunes. Twelve seconds, small.
frames = []
for k in range(48):
    im, d = canvas(640, 360, tuple(int(a + (b - a) * k / 47) for a, b in zip(NIGHT, CREAM))); W, H = im.size
    d.ellipse((W / 2 - 150, H * 0.75 - k * 9, W / 2 + 150, H * 0.75 + 300 - k * 9), fill=SUN); dunes(d, W, H, H * 0.55, [CLAY, (150, 68, 44), (96, 44, 34)])
    f = inter(150, "Black"); d.text((W / 2 - d.textlength("DUNE", font=f) / 2, 90), "DUNE", font=f, fill=CREAM if k < 24 else INK)
    frames.append(done(im))
ff = subprocess.Popen(["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "640x360", "-r", "4", "-i", "-", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-r", "24", "-movflags", "+faststart", f"{out}/Launch film.mp4"], stdin=subprocess.PIPE)
for f in frames: ff.stdin.write(f.tobytes())
ff.stdin.close(); ff.wait()
with zipfile.ZipFile(f"{out}/Exports for print.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for name, im in [("Print/Poster A2.png", P), ("Print/Square poster.png", S), ("Print/Packaging mockup.png", M), ("Social/Social post.png", O), ("Social/Logo.png", L)]:
        b = io.BytesIO(); im.save(b, "PNG"); z.writestr(name, b.getvalue())
    z.writestr("Read me.txt", "Print files at 300 dpi, CMYK proofs to follow.\n")
