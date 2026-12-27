"""Makes the files in tests/samples: real files of the kinds designers keep, all made up here.
Run once by hand (needs reportlab, pypdf, Pillow with raqm); the files it makes are kept in the repository."""
import io, struct, sys
from PIL import Image, ImageDraw, ImageFont
from reportlab.pdfgen import canvas
from reportlab.lib.utils import ImageReader
from reportlab.lib import colors
from pypdf import PdfReader, PdfWriter

out = sys.argv[1]
ARABIC = "/usr/share/fonts/truetype/noto/NotoNaskhArabic-Bold.ttf"


def words(text, size, colour=(20, 20, 20)):
    """Arabic set properly, as a picture with nothing behind it."""
    font = ImageFont.truetype(ARABIC, size)
    box = font.getbbox(text, direction="rtl", language="ar")
    im = Image.new("RGBA", (box[2] + 20, box[3] + 30), (255, 255, 255, 0))
    ImageDraw.Draw(im).text((10, 10), text, font=font, fill=colour, direction="rtl", language="ar")
    return im


def page(c, w, t, number, title, arabic, colour):
    c.setPageSize((w, t))
    c.setFillColor(colour)
    c.rect(0, t - 150, w, 150, stroke=0, fill=1)
    c.setFillColor(colors.white)
    c.setFont("Helvetica-Bold", 34)
    c.drawString(48, t - 92, title)
    ar = words(arabic, 96)
    c.drawImage(ImageReader(ar), w - 48 - ar.width / 2.6, t - 250, ar.width / 2.6, ar.height / 2.6, mask="auto")
    c.setFillColor(colors.HexColor("#333333"))
    c.setFont("Helvetica", 12)
    y = t - 290
    for i in range(int((t - 380) / 18)):
        c.drawString(48, y, f"Line {i + 1} of page {number}: a quiet sentence that fills the page the way a real report does.")
        y -= 18
    c.setFillColor(colour)
    c.circle(w - 110, 110, 60, stroke=0, fill=1)
    c.setFillColor(colors.HexColor("#888888"))
    c.drawRightString(w - 48, 30, f"{number}")
    c.showPage()


c = canvas.Canvas(f"{out}/Report.pdf")
page(c, 595, 842, 1, "Yearly report", "التقرير السنوي", colors.HexColor("#1F6FEB"))
page(c, 842, 595, 2, "A wide page", "صفحة عريضة", colors.HexColor("#E8590C"))
page(c, 595, 842, 3, "Numbers", "الأرقام", colors.HexColor("#2F9E44"))
page(c, 842, 595, 4, "Thanks", "شكرا لكم", colors.HexColor("#862E9C"))
c.save()

# The same report behind a password.
writer = PdfWriter()
for p in PdfReader(f"{out}/Report.pdf").pages:
    writer.add_page(p)
writer.encrypt("kept")
writer.write(f"{out}/Locked.pdf")

# A file that was cut off while it was being copied.
open(f"{out}/Torn.pdf", "wb").write(open(f"{out}/Report.pdf", "rb").read()[:700])

# An Illustrator file: Illustrator keeps a PDF of the drawing inside, and that is what such a file begins with.
c = canvas.Canvas(f"{out}/Logo.ai", pagesize=(600, 400))
c.setFillColor(colors.HexColor("#101010"))
c.rect(0, 0, 600, 400, stroke=0, fill=1)
c.setFillColor(colors.HexColor("#3DDC84"))
c.circle(200, 200, 110, stroke=0, fill=1)
c.setFillColor(colors.white)
c.rect(300, 120, 190, 160, stroke=0, fill=1)
c.save()

# A Photoshop file with the small picture Photoshop keeps inside (image resource 1036).
w, t = 320, 240
art = Image.new("RGB", (w, t), (245, 196, 66))
d = ImageDraw.Draw(art)
d.ellipse((30, 30, 180, 180), fill=(214, 51, 108))
d.rectangle((165, 100, 290, 210), fill=(28, 126, 214))
small = art.resize((160, 120))
jpeg = io.BytesIO()
small.save(jpeg, "JPEG", quality=85)
jpeg = jpeg.getvalue()
thumb = struct.pack(">IIIIIIHH", 1, 160, 120, (160 * 24 + 31) // 32 * 4, (160 * 24 + 31) // 32 * 4 * 120, len(jpeg), 24, 1) + jpeg
resource = b"8BIM" + struct.pack(">H", 1036) + b"\0\0" + struct.pack(">I", len(thumb)) + thumb + (b"\0" if len(thumb) % 2 else b"")
r, g, b = art.split()
psd = b"8BPS" + struct.pack(">H6xHIIHH", 1, 3, t, w, 8, 3) + struct.pack(">I", 0) + struct.pack(">I", len(resource)) + resource + struct.pack(">I", 0) + struct.pack(">H", 0) + r.tobytes() + g.tobytes() + b.tobytes()
open(f"{out}/Cover.psd", "wb").write(psd)

# The same kind of file as Photoshop mostly writes it: rows packed, here a poster taller than wide.
w, t = 600, 900
art = Image.new("RGB", (w, t), (18, 18, 28))
d = ImageDraw.Draw(art)
d.rectangle((60, 60, 540, 420), fill=(250, 82, 82))
d.ellipse((150, 480, 450, 780), fill=(255, 212, 59))
ar = words("ملصق", 120, (255, 255, 255))
art.paste(ar, (w - 60 - ar.width, 90), ar)


def pack(row):
    out, i = bytearray(), 0
    while i < len(row):
        run = 1
        while i + run < len(row) and run < 128 and row[i + run] == row[i]:
            run += 1
        if run > 1:
            out += bytes([257 - run, row[i]])
            i += run
        else:
            j = i
            while j < len(row) and j - i < 128 and (j + 1 >= len(row) or row[j + 1] != row[j]):
                j += 1
            out += bytes([j - i - 1]) + row[i:j]
            i = j
    return bytes(out)


rows = [pack(ch.tobytes()[y * w:(y + 1) * w]) for ch in art.split() for y in range(t)]
small = art.resize((107, 160))
jpeg = io.BytesIO()
small.save(jpeg, "JPEG", quality=85)
jpeg = jpeg.getvalue()
thumb = struct.pack(">IIIIIIHH", 1, 107, 160, (107 * 24 + 31) // 32 * 4, (107 * 24 + 31) // 32 * 4 * 160, len(jpeg), 24, 1) + jpeg
resource = b"8BIM" + struct.pack(">H", 1036) + b"\0\0" + struct.pack(">I", len(thumb)) + thumb + (b"\0" if len(thumb) % 2 else b"")
psd = b"8BPS" + struct.pack(">H6xHIIHH", 1, 3, t, w, 8, 3) + struct.pack(">I", 0) + struct.pack(">I", len(resource)) + resource + struct.pack(">I", 0) + struct.pack(">H", 1) + b"".join(struct.pack(">H", len(r)) for r in rows) + b"".join(rows)
open(f"{out}/Poster.psd", "wb").write(psd)
