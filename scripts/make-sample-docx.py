"""Writes samples/sample-de-fr.docx: a short German/French letter with made-up
personal data in the places a .docx hides it (split runs, header, footer,
comment, tracked deletion, hyperlink, document properties). Used by
scripts/smoke-test.mjs and for trying the app.  python3 scripts/make-sample-docx.py"""
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"'

def run(text, bold=False):
    rpr = "<w:rPr><w:b/></w:rPr>" if bold else ""
    return f'<w:r>{rpr}<w:t xml:space="preserve">{escape(text)}</w:t></w:r>'

def para(*runs):
    return "<w:p>" + "".join(r if r.startswith("<") else run(r) for r in runs) + "</w:p>"

body = "".join([
    para("Sehr geehrte Frau ", run("Anna ", True), run("Mül", True), run("ler,", True)),
    para("wir bestätigen Ihren Antrag vom 03.07.2025. Ihre IBAN DE89 3704 0044 0532 0130 00 "
         "ist hinterlegt, Ihre Steuer-ID lautet 86 095 742 719."),
    para("Anschrift: Musterstraße 12a, 10115 Berlin. Telefon: +49 30 1234567, E-Mail: ",
         '<w:hyperlink r:id="rId10">' + run("anna.mueller@") + run("example.de") + "</w:hyperlink>"),
    para('<w:commentRangeStart w:id="0"/>', "Ihr Ansprechpartner ist Thomas Becker von der Beispiel GmbH in München.",
         '<w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r>'),
    para('<w:del w:id="1" w:author="Jean Dupont" w:date="2026-01-05T10:00:00Z"><w:r><w:delText>Rückruf unter 0171 9876543.</w:delText></w:r></w:del>'),
    para("Versichertennummer A628194821, Rentenversicherungsnummer 12030270M342, Kfz-Kennzeichen M AB 1234. "
         "Rechnung an die Beispiel GmbH, Amtsgericht München HRB 123456, USt-IdNr. DE212233079, "
         "Profil unter https://www.beispiel-gmbh.de/team/anna-mueller."),
    para("Madame, Monsieur,"),
    para("M. Jean-Pierre de La Fontaine, demeurant 12 rue de la Paix, 75002 Paris, né le 1er janvier 1980 "
         "(n° de sécurité sociale 1 85 05 78 006 084 91), est joignable au 06 12 34 56 78 "
         "ou par courriel à jp.lafontaine@exemple.fr."),
    para("Son compte : FR76 3000 6000 0112 3456 7890 189."),
])

files = {
    "[Content_Types].xml": """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/><Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>""",
    "_rels/.rels": """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>""",
    "word/_rels/document.xml.rels": """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/><Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="mailto:anna.mueller@example.de" TargetMode="External"/></Relationships>""",
    "word/document.xml": f"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {W}><w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="rId1"/><w:footerReference w:type="default" r:id="rId2"/></w:sectPr></w:body></w:document>""",
    "word/header1.xml": f"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:hdr {W}>{para("Vertraulich – Akte Anna Müller, Tel. 030 12345678")}</w:hdr>""",
    "word/footer1.xml": f"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr {W}>{para("Kontakt: anna.mueller@example.de")}</w:ftr>""",
    "word/comments.xml": f"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments {W}><w:comment w:id="0" w:author="Claire Martin" w:initials="CM" w:date="2026-01-05T09:00:00Z">{para("Bitte Herrn Becker unter thomas.becker@beispiel-gmbh.de informieren.")}</w:comment></w:comments>""",
    "docProps/core.xml": """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Antrag Anna Müller</dc:title><dc:creator>Claire Martin</dc:creator><cp:lastModifiedBy>Jean Dupont</cp:lastModifiedBy></cp:coreProperties>""",
}

out = Path(__file__).resolve().parent.parent / "samples" / "sample-de-fr.docx"
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for name, content in files.items():
        z.writestr(name, content)
print("wrote", out)
