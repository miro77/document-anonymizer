"""Writes samples/sample-de-fr.pdf: a German/French letter with made-up
personal data in the places a PDF keeps it: the text of the page (a name
split by kerning, two columns, a rotated note), a filled-in form field, the
document properties, and a second page that is only a picture (the sample
screenshot), as a scan would be. For trying the app.  python3 scripts/make-sample-pdf.py"""
import io
from pathlib import Path
from PIL import Image

root = Path(__file__).resolve().parent.parent


def s(text):
    """A PDF string in WinAnsiEncoding."""
    raw = text.encode("cp1252")
    return b"(" + raw.replace(b"\\", b"\\\\").replace(b"(", b"\\(").replace(b")", b"\\)") + b")"


def line(x, y, text, size=11):
    return b"BT /F1 %d Tf %d %d Td " % (size, x, y) + s(text) + b" Tj ET\n"


page1 = b"".join([
    line(72, 770, "Vertraulich - Akte Anna M\u00fcller", 9),
    line(72, 730, "Sehr geehrte Frau Anna M\u00fcller,", 12),
    # The surname in two pieces, kerned, as some PDF makers write it.
    b"BT /F1 11 Tf 72 700 Td [" + s("Ihr Ansprechpartner ist Thomas Be") + b" -15 " + s("cker") + b"] TJ ET\n",
    line(72, 686, "von der Beispiel GmbH in M\u00fcnchen."),
    line(72, 660, "Ihre IBAN DE89 3704 0044 0532 0130 00 ist hinterlegt, Ihre Steuer-ID lautet"),
    line(72, 646, "86 095 742 719. Anschrift: Musterstra\u00dfe 12a, 10115 Berlin."),
    line(72, 632, "Telefon: +49 30 1234567, E-Mail: anna.mueller@example.de"),
    # Two columns on the same lines.
    line(72, 600, "Kontoinhaber:"), line(300, 600, "Jean Dupont"),
    line(72, 586, "Geburtsdatum:"), line(300, 586, "03.07.1985"),
    line(72, 550, "Madame, Monsieur,"),
    line(72, 536, "nous confirmons votre rendez-vous du 15 d\u00e9cembre 2026 au 12 rue de la Paix, 75002 Paris."),
    line(72, 522, "T\u00e9l\u00e9phone : 06 12 34 56 78, IBAN FR76 3000 6000 0112 3456 7890 189."),
    line(72, 480, "Name (Formular):"),
    # A note in the margin, turned by 90 degrees.
    b"BT /F1 8 Tf 0 1 -1 0 560 300 Tm " + s("Rueckruf Claire Martin 0171 9876543") + b" Tj ET\n",
])

# The form field's appearance: what a viewer shows in the box.
field_ap = b"/Tx BMC BT /F1 11 Tf 2 5 Td " + s("Anna M\u00fcller") + b" Tj ET EMC"

buf = io.BytesIO()
Image.open(root / "samples/sample-screenshot-ch.png").convert("RGB").save(buf, "JPEG", quality=92)
jpeg = buf.getvalue()
img_w, img_h = Image.open(root / "samples/sample-screenshot-ch.png").size
# The picture across the page width, as a scan at about 120 dpi.
draw_w, draw_h = 480, 480 * img_h / img_w
page2 = b"q %d 0 0 %.2f 57 %.2f cm /Im1 Do Q" % (draw_w, draw_h, 800 - draw_h)

font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
objects = [
    b"<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [7 0 R] /DA (/F1 11 Tf 0 g) /DR << /Font << /F1 5 0 R >> >> >> >>",
    b"<< /Type /Pages /Kids [3 0 R 9 0 R] /Count 2 >>",
    b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R /Annots [7 0 R] >>",
    b"<< /Length %d >>\nstream\n" % len(page1) + page1 + b"\nendstream",
    font,
    b"<< /Title (Akte) /Author " + s("Anna M\u00fcller") + b" /Subject " + s("Antrag Thomas Becker") + b" >>",
    b"<< /Type /Annot /Subtype /Widget /FT /Tx /T (name) /V " + s("Anna M\u00fcller") +
    b" /DA (/F1 11 Tf 0 g) /Rect [180 474 400 494] /F 4 /P 3 0 R /AP << /N 8 0 R >> >>",
    b"<< /Type /XObject /Subtype /Form /BBox [0 0 220 20] /Resources << /Font << /F1 5 0 R >> >> /Length %d >>\nstream\n" % len(field_ap)
    + field_ap + b"\nendstream",
    b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Im1 11 0 R >> >> /Contents 10 0 R >>",
    b"<< /Length %d >>\nstream\n" % len(page2) + page2 + b"\nendstream",
    b"<< /Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length %d >>\nstream\n"
    % (img_w, img_h, len(jpeg)) + jpeg + b"\nendstream",
]

out = io.BytesIO()
out.write(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
offsets = []
for n, body in enumerate(objects, 1):
    offsets.append(out.tell())
    out.write(b"%d 0 obj\n" % n + body + b"\nendobj\n")
xref = out.tell()
out.write(b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1))
for o in offsets:
    out.write(b"%010d 00000 n \n" % o)
out.write(b"trailer\n<< /Size %d /Root 1 0 R /Info 6 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, xref))
(root / "samples/sample-de-fr.pdf").write_bytes(out.getvalue())
print(f"samples/sample-de-fr.pdf: {len(out.getvalue())} bytes")
