# Document Anonymizer (PWA)

A web app that replaces personal data in Word (`.docx`) and text documents
with placeholders such as `[PERSON_1]`, `[IBAN_2]` or `[ADDRESS_1]`, and
blacks it out in PDF files, images and screenshots. It runs
entirely in the browser: the anonymizer is Rust compiled to WebAssembly, the
documents never leave the device, and once loaded it works offline. It can be
installed from the browser like an app.

It is written for German, French and Swiss documents. The rules cover German
and French; the model, MASCHERA's, also reads Italian and English.

**Use it:** https://miro77.github.io/document-anonymizer/ (Chrome, Edge or
Firefox on a desktop). The first visit downloads about 380 MB, mostly the
model, which the browser then keeps; after that it starts in a few seconds,
also offline.

## What it finds

| Kind | How | Examples |
| --- | --- | --- |
| People, organizations, places | NER model (needs `models/`, see below) | Anna Müller, Jean-Pierre de La Fontaine, Beispiel GmbH, München |
| Job titles, family roles, amounts, age, sex, marital status, religion, nationality, residence permit | NER model | Primarlehrer, Mutter, CHF 1'250.00, verheiratet |
| Swiss IDs and address parts | NER model, besides the rules | AHV, UID, EGID, QR reference, Lindenstrasse 12, 3011 |
| E-mail, URL | Presidio rules | `anna.mueller@example.de`, `https://…/team/anna-mueller` |
| IBAN | Presidio rule: format of 76 countries + mod-97 | `DE89 3704 0044 0532 0130 00`, `FR76 …`, `CH93-0076-…` |
| Credit card, IP, MAC | Presidio rules (Luhn, address parsing) | `4111 1111 1111 1111`, `192.168.10.4/24`, `fe80::1%eth0` |
| German IDs | Presidio rules, with checksums where they exist | Steuer-ID, Steuernummer, USt-IdNr., Rentenversicherungs-, Krankenversicherten-, Personalausweis-, Reisepass-, Führerscheinnummer, LANR, BSNR, Handelsregister, Kfz-Kennzeichen |
| French and Swiss IDs | own rules with checksums | NIR (sécurité sociale), AHV |
| Phone | own rules | `+49 30 1234567`, `0171/1234567`, `06 12 34 56 78` |
| Dates | Presidio rules + own German/French month names | `03.07.1985`, `15/12/2026`, `15. Dezember 2026`, `1er janvier 2026` |
| Street addresses, postcodes | own rules; Presidio's PLZ rule with context | `Musterstraße 12a, 10115 Berlin`, `12 rue de la Paix, 75002 Paris`, `PLZ 80331` |
| Anything else | the reviewer's list | customer numbers, nicknames |

## Images and screenshots

PNG, JPEG, WebP, GIF, BMP and AVIF files can be dropped or chosen like a
document, and a screenshot can be pasted with Ctrl+V or the "Paste
screenshot" button (the browser may ask to allow reading the clipboard).
Tesseract.js (OCR, in
WebAssembly, with German, French, Italian and English) reads the text; the
same rules and model find the personal data in it; each word they cover gets
a black box with its placeholder, where the placeholder fits. The review
works as for documents: ticking **keep** redraws the boxes at once, and added
terms are applied with "Apply added terms" (the image is read only once). The
download is a PNG of the redacted image, drawn anew, so the original's
metadata (EXIF: camera, place, time) is not in it. Below the image is the
text OCR read, anonymized, to copy (for an AI tool, say) or download as
`.txt`; a closed section shows the text as OCR read it, before anonymizing,
to check what it misread. That one is never part of a download.

The lines of an OCR paragraph are joined with spaces before detection, so an
IBAN or an address that wraps onto the next line is still found as a whole.
Images smaller than 2500 pixels are read at twice their size, which helps
with the small text of screenshots.

OCR is only as good as what it can read. Handwriting, small or faint text,
text on photos, logos and stamps may not be read at all, and a misread digit
makes a checksum fail, so the number is not found. The app says so above the
result, and how many words were hard to read: look at the image before you
pass it on.

Screenshots of Word with its formatting marks shown (· for spaces, ¶ for
paragraphs) are read badly: OCR glues the dots to the words as quote marks or
hyphens and reads ¶ as a letter. On a letter, it got 15 % of the characters
wrong with marks and 0.1 % without, whichever language data it used, and
postcodes, a street and a contract number were missed. The app recognizes
such a screenshot and asks for one without marks.

The rules in `anon-core/src/rules.rs` are mostly ported from Microsoft
Presidio's recognizers (MIT, see `THIRD_PARTY_NOTICES.md`), with its scores,
checksums and context words: a weak pattern, like a nine-digit BSNR or a
Kfz-Kennzeichen, only counts when a context word ("BSNR", "Kennzeichen") is
among the five words before it. The file's header lists where it differs
from Presidio. Presidio has no French recognizers, and it finds phone numbers
with the `phonenumbers` library; those rules are our own.

The model is MASCHERA's (`semprerudi/maschera-ch-v71f`, MIT, from
https://github.com/semprerudi/maschera): mmBERT-base trained on synthetic
Swiss documents with 47 tags, which `anon-core/src/ner.rs` maps to the
placeholders above (CANTON is left alone, as in MASCHERA). As in MASCHERA, a
name, organization or place the model finds once is replaced wherever else it
occurs in the text, and so is a person's surname on its own. MASCHERA's own
checksum and pattern rules are not ported; ours run instead.

The same text gets the same placeholder throughout a document; a German
genitive (`Müllers`) gets the placeholder of `Müller`.

In a `.docx` it covers the body, headers, footers, footnotes, endnotes,
comments, tracked deletions, field codes, text boxes, alt text, author names
on comments and revisions, `mailto:` links and the document properties
(author and last editor are blanked). Text split across runs by formatting is
handled, and the formatting is kept. Images and embedded files are not
checked; the app warns when a document has any.

Without a model the app runs on the rules alone and says so in the header.

## PDF files

pdf.js (Mozilla's PDF reader, running in the browser) draws each page and
gives the text on it with its position, so a born-digital PDF is read exactly,
with no OCR. A page with no text, such as a scan or text drawn as outlines,
is read by OCR as an image is. The text shown in filled-in form fields and annotations (free
text, stamps) is checked too; a field with personal data in it is blacked out
as a whole. All pages are anonymized together, so a name gets the same
placeholder on every page.

The download is a new PDF made only of pictures of the pages (JPEG, 144
dpi), with the personal data blacked out as in an image. Nothing else of the
original goes into it: no text layer, metadata (author, title), form data,
links, bookmarks, attachments, scripts or hidden text, so nothing that was
blacked out can be copied out from under a box. The cost is that its text
can't be selected or searched, and it is larger than the original. The
anonymized text is shown below the pages, to copy or download as `.txt`.

Where each word lies on the page is estimated from the width of its text
run in a similar font, and the boxes have a margin; check that they cover
what they should. Text in pictures on a page that also has text (a scanned
signature, a photo of an ID card, a logo) is not read, unless the PDF has a
text layer for it, as a scan made searchable has; the app names the pages
that have pictures. Password-protected PDFs have to be saved without the
password first.

## Helping to improve the model

Once the reviewer has corrected something, by ticking **keep** or adding a
term under **Also remove**, "Help improve the model" below the result makes a
training file of the sentences with a correction in them. For each added
term the reviewer says what it is (person, address, ID number…) or leaves its
sentences out. Nothing is sent by the app: the reviewer downloads the file or
uses "Send by e-mail…". Where the system can share files (phones, Chrome and
Edge on Windows and macOS), that opens its share menu with the file attached;
elsewhere it downloads the file and opens a new e-mail to attach it to, with
the address and the model version in the subject filled in. The address is
`TRAINING_EMAIL` in `web/app.js`, for now the placeholder
`training@example.com`.

The file is built from the anonymized text, so no found value is copied into
it: each placeholder becomes a made-up value of its kind (names, places and
companies from short lists, numbers in the same format with other digits),
the same one each time in a file. One JSON object per line:

```json
{"text": "Ihr Ansprechpartner ist Luca Lehmann von der Lindenhof Consulting GmbH in München.",
 "entities": [{"start": 24, "end": 36, "kind": "person"}, {"start": 45, "end": 70, "kind": "org"}],
 "corrections": [{"type": "not_personal", "start": 74, "end": 81, "found_as": "location"}],
 "model": "d34cda4fe23d"}
```

`start` and `end` count Unicode code points (Python string indices).
`entities` are everything labelled personal in the sentence; `corrections`
say what the reviewer changed: `missed` (added, with the kind chosen) or
`not_personal` (kept, with the kind it was found as). Kinds are the app's
placeholders, coarser than the model's 47 tags: training on them needs a
mapping to the tags. `model` is the version of the model that made the
mistakes. A kept text may have been found by a rule, not the model; the file
does not say which. The file has only the corrected sentences, about 1 to 3
KB per page.

What the reviewer neither found nor added stays in the sentences as it was,
and so does a kept text, which may hold a name when the model cut a span
wrongly ("Thomas Becker von der Beispiel GmbH"). The page shows the file
before it is downloaded, and says to read it.

## Build and run

Needs Rust (rustup; `rust-toolchain.toml` picks the version and adds the
`wasm32-unknown-unknown` target), `wasm-bindgen-cli` in the version of the
`wasm-bindgen` crate in `Cargo.lock`, Python 3 and Node.js with npm. Once:

```sh
ver=$(sed -n '/^name = "wasm-bindgen"$/{n;s/^version = "\(.*\)"$/\1/p}' Cargo.lock)
cargo install wasm-bindgen-cli --version "$ver" --locked --root ~/.local/share/wasm-bindgen-$ver
```

Then:

```sh
scripts/fetch-ocr.sh  # once: Tesseract.js and its language data, for images
./build-web.sh        # builds dist/
./serve-web.py        # serves it on http://localhost:8080
```

Open http://localhost:8080 in Chrome or Edge, drop
`samples/sample-de-fr.docx`, `samples/sample-de-fr.pdf` or
`samples/sample-screenshot-ch.png` on the page, review, download.

`scripts/fetch-ocr.sh` installs the npm packages pinned in
`ocr/package-lock.json` into `ocr/node_modules/` (not in git, no install
scripts run), and `build-web.sh` copies 18 MB of them to `dist/ocr/`: the
Tesseract.js worker, its LSTM-only cores (it picks the one the browser's
WebAssembly supports) and the language data (`4.0.0_best_int`). Without them
the app reads no images and says so. It also copies 4.6 MB of pdf.js to
`dist/pdf/`: the legacy build (the other one needs the newest browsers; pdf.js
6 uses `Map.getOrInsertComputed`), its worker, the CMaps, the standard fonts,
and the WebAssembly decoders for JPEG 2000 and JBIG2 scans and colour
profiles. Without pdf.js the app reads no PDF files. The install
button appears in the header and the address bar.

To get the model (once): this downloads PyTorch and the other Python packages,
plus the 1.2 GB model, and writes 344 MB to `models/`.

```sh
scripts/export-model.sh                # semprerudi/maschera-ch-v71f, pinned to a commit
scripts/export-model.sh <model-id>     # or another token-classification model with
                                       # PER/ORG/LOC tags, e.g. Davlan/xlm-roberta-base-ner-hrl
./build-web.sh
```

MASCHERA's model is trained on Swiss text. On German documents it is weaker
than Davlan/xlm-roberta-base-ner-hrl, the previous default, at the edges of
organizations: in the sample it takes the header "Vertraulich – Akte Anna
Müller" and "Beispiel GmbH, Amtsgericht" as organizations. Nothing is left
unmasked, but more is masked than needed.

The browser downloads the model on first use, shows the progress, and keeps it
in the Cache API. A rebuilt model gets a new cache; the old one is deleted.

The export stores the weights as int8 (278 MB instead of 1.1 GB). The matrix
weights come with a per-column scale, and the model itself converts them back
with `Cast` and `Mul`, which tract folds into fp32 at load time, so inference
runs on fp32 kernels. Don't switch to onnxruntime's dynamic quantization of
`MatMul`: tract runs `MatMulInteger` about 20 times slower. tract also
computes per-axis `DequantizeLinear` wrongly, and fails on a dynamic-shape
export. That is why the model has a fixed shape of one window of 256 tokens,
the `WINDOW` in `anon-core/src/ner.rs` and `scripts/export_model.py`.

Measured on the sample in Node (desktop CPU, one thread): loading the model
takes 2.1 s, and anonymizing the whole sample document takes 5.2 s. Expect
about 2 s per 256-token window, which is roughly a third of a page. (The
XLM-R model takes about half as long.)

## Tests

```sh
cargo test-native                 # unit tests of anon-core (rules, NER post-processing, docx)
cargo test-native --release -- --ignored --nocapture   # the model in models/, natively, with timing
node scripts/smoke-test.mjs       # the built wasm on the sample, checks every part of the output
```

The smoke test checks names, organizations and places only when `models/`
has a model. `--out file.docx` keeps the result to open in Word.

## Deploy

### GitHub Pages

`.github/workflows/pages.yml` publishes the app to
https://miro77.github.io/document-anonymizer/ on every push to `main` (and
by hand: Actions → Pages → Run workflow). It exports the model, fetches the
OCR files, runs the unit tests, builds `dist/`, runs the smoke test with the
model, and deploys `dist/`. The model is not in git: at 310 MB it is over
GitHub's file size limit. The workflow exports it once (about 10 minutes:
PyTorch and the 1.2 GB model are downloaded) and keeps it in the Actions
cache until the export scripts change.

To set it up in a fork: Settings → Pages → Build and deployment → Source:
GitHub Actions. The app works under any path, since all its URLs are
relative.

GitHub Pages can't send headers, so the Content-Security-Policy is a
`<meta>` tag in `index.html`: the page can load its own files and connect
nowhere else, so documents can't be sent away even by injected script. It
covers the page, not the two web workers, which run only the app's own code;
`frame-ancestors` (no embedding in other sites) only works as a header.
GitHub Pages allows a site of 1 GB (this one is about 380 MB) and about
100 GB of traffic a month, which is some 250 first visits; returning visitors
load nothing new until the next version.

### Other servers

Any static HTTPS server. `nginx.conf` is an example that also sends the
policy and the other headers that matter as HTTP headers. `serve-web.py`
sends the same headers for development.

Installation works in Chrome and Edge (install button, or address bar), on
Android (browser menu → Install app) and on iOS/iPadOS (Safari → Share → Add
to Home Screen). The installed app on Chrome and Edge also registers for
`.docx`, `.pdf`, `.txt`, `.png`, `.jpg` and `.webp` files ("Open with").

## Layout

```
anon-core/      the anonymizer: rules.rs (from Presidio), tlds.rs (its domain list), ner.rs (tract +
                tokenizers), docx.rs, placeholders in lib.rs
anon-web/       wasm-bindgen API for the browser (Engine: loadModel, anonymizeText, anonymizeDocx,
                anonymizeWords for OCR)
.github/        workflow that builds, tests and publishes the app to GitHub Pages
web/            the PWA: page, worker running the wasm, ocr.js (Tesseract.js, black boxes),
                pdf.js (pdf.js: text positions, drawing pages, writing the redacted PDF),
                training.js (the training file of corrected sentences),
                service worker, manifest, icons
ocr/            package.json and lock file of Tesseract.js, its language data and pdf.js
scripts/        model export, sample documents, smoke test, icon drawing
samples/        sample-de-fr.docx, sample-de-fr.pdf, sample-screenshot-ch.png: made-up data
build-web.sh    builds dist/
serve-web.py    development server
nginx.conf      example production server
.cargo/         builds for wasm32-unknown-unknown; `cargo test-native` runs the tests natively
LICENSE         Apache License 2.0
THIRD_PARTY_NOTICES.md  licenses of Presidio, MASCHERA's model and Tesseract
```

## Limits

- No detector finds everything. The review step is part of the process:
  check the result before it leaves the house.
- Placeholders with a consistent mapping are pseudonymization under GDPR, not
  anonymization; the output is still personal data unless nobody can
  re-identify the people from what is left. Indirect identifiers ("the only
  female engineer in Lyon") and health data are not detected; religion only
  where the model tags it.
- Not handled: images inside a `.docx` (the app warns), embedded files,
  spreadsheets (`.xlsx`), `.doc`. A PDF comes out as pictures of its pages,
  without a text layer (see above).
- A PDF of many pages needs time and memory: every page is drawn twice, once
  to read and once to redact, and scans are read by OCR at a few seconds a
  page.
- The model needs roughly 1 GB of memory while it loads (download, parsed
  model, fp32 weights), which may be too much for phones. A smaller model
  (`Davlan/distilbert-base-multilingual-cased-ner-hrl`) needs about half, but
  finds only people, organizations and places.
- The wasm is 16 MB (3.8 MB gzipped), mostly tract.
- Tested in Node, with unit tests, and in headless Chromium (Playwright): the
  sample document, pasted text, and a restart with the server down, which
  runs from the service worker's cache. In Chromium the sample takes 4.8 s,
  the sample screenshot 2.4 s (OCR and detection), and the two-page sample
  PDF 6.3 s (one page of text, one scanned page read by OCR).
  Firefox 161 (headless) works too, in a private window and over plain http.
  Not yet tested in Safari or on a phone.
- In a private window Chromium refuses to keep the 309 MB model in the Cache
  API. The model still runs, but it is downloaded again each time.
- After a new version is published, a page that is open reloads onto it as
  soon as no document is open in it; the new model, if it changed, is
  downloaded once more.
- The UI is in English.

## License

Apache License 2.0, see `LICENSE`. The rules ported from Presidio, MASCHERA's
model, Tesseract and pdf.js are under their own licenses (MIT, MIT, Apache 2.0
and Apache 2.0),
listed in `THIRD_PARTY_NOTICES.md`. The model and the OCR files are not in
this repository: the scripts download them, and `build-web.sh` puts
`LICENSE` and `THIRD_PARTY_NOTICES.md` into `dist/` next to them.
