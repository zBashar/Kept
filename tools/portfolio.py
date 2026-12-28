"""Puts together the sample folder for the pictures of Kept from the mockups of the invented brand DUNE (made in the
project, free of rights): the pictures as they are, a Photoshop and an Illustrator file made from them so that their
icons show the same work, and a ZIP. Run: python3 -I tools/portfolio.py <folder of mockups> tests/portfolio"""
import io, shutil, struct, sys, zipfile
from PIL import Image

src, out = sys.argv[1], sys.argv[2]
names = {"DUNE products wide.jpg": "Products.jpg", "DUNE banner.jpg": "Web banner.jpg", "DUNE bag House.jpg": "Bag House.jpg", "DUNE bag No 07.jpg": "Bag No 07.jpg",
         "DUNE bag Slow mornings.jpg": "Bag Slow mornings.jpg", "DUNE cups.jpg": "Cups.jpg", "DUNE box.jpg": "Shipping box.jpg", "DUNE poster framed.jpg": "Poster in frame.jpg",
         "DUNE poster art.png": "Poster A2.png", "DUNE brand guidelines.pdf": "Brand guidelines.pdf", "DUNE products.mp4": "Launch film.mp4"}
for a, b in names.items(): shutil.copyfile(f"{src}/{a}", f"{out}/{b}")

def psd(art, path):
    art = art.convert("RGB"); w, t = art.size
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

poster = Image.open(f"{src}/DUNE poster art.png").convert("RGB")
psd(Image.open(f"{src}/DUNE products wide.jpg").resize((1280, 720)), f"{out}/Packaging.psd")
psd(Image.open(f"{src}/DUNE cups.jpg").resize((900, 900)), f"{out}/Cups retouch.psd")
poster.save(f"{out}/Poster artwork.ai", "PDF", resolution=150)
with zipfile.ZipFile(f"{out}/Exports for print.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for folder, files in {"Print": ["Poster A2.png", "Poster in frame.jpg", "Shipping box.jpg"], "Social": ["Web banner.jpg", "Cups.jpg", "Products.jpg"]}.items():
        for f in files: z.write(f"{out}/{f}", f"{folder}/{f}")
    z.writestr("Read me.txt", "Print files at 300 dpi, proofs to follow.\n")
