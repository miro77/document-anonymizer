# Third-party notices

`anon-core/src/rules.rs` contains patterns, context words and checksum
algorithms ported from the predefined recognizers of Microsoft Presidio
(presidio-analyzer 2.2.366, https://github.com/microsoft/presidio), under
the following license:

```
The MIT License (MIT)

Copyright (c) Presidio Contributors.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## MASCHERA's model

The default NER model, which `scripts/export-model.sh` downloads and converts
and the app serves from `models/`, is `semprerudi/maschera-ch-v71f`
(https://huggingface.co/semprerudi/maschera-ch-v71f), from MASCHERA
(https://github.com/semprerudi/maschera). `anon-core/src/ner.rs` names its
tags, and `anon-core/src/lib.rs` follows its document propagation. It is
built on jhu-clsp/mmBERT-base (MIT). Its weights and MASCHERA's source code
are under the MIT license:

```
MIT License

Copyright (c) 2026 Rodolfo Semprevivo
Copyright (c) 2026 Simone Rizzo — Rizzo AI Academy

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The model was trained on synthetic text made from open data of the Swiss
Confederation, which asks for its sources to be named: surnames and given
names from the Federal Statistical Office (BFS); localities, postcodes and
streets from the Federal Office of Topography (swisstopo); places of origin
from the Federal Office of Justice (BJ/EJPD, eCH-0135); company names from
Zefix/EHRA via LINDAS; job titles from the BFS's CH-ISCO-19 and, in English,
from ESCO, the classification of the European Commission.

## Tesseract.js and Tesseract

For images, the app serves Tesseract.js 7.0.0 and tesseract.js-core 7.0.0
(https://github.com/naptha/tesseract.js, Tesseract compiled to
WebAssembly; Tesseract: https://github.com/tesseract-ocr/tesseract) and the
German, French, Italian and English language data of tessdata_best
(https://github.com/tesseract-ocr/tessdata_best, from the
@tesseract.js-data packages, which are MIT). `scripts/fetch-ocr.sh`
downloads them; none of them is in this repository. They are under the
Apache License 2.0 (https://www.apache.org/licenses/LICENSE-2.0); the
license of Tesseract.js is copied to `dist/ocr/LICENSE-tesseract.js.md`.

## pdf.js

For PDF files, the app serves pdf.js 6.5.438 (the legacy build of the
pdfjs-dist package, https://github.com/mozilla/pdf.js), with its CMaps and
standard fonts, its WebAssembly decoders for JPEG 2000 (OpenJPEG), JBIG2
(from PDFium) and colour profiles (qcms), and a CMYK colour profile.
`scripts/fetch-ocr.sh` downloads it; none of it is in this repository.
pdf.js is under the Apache License 2.0; its license is copied to
`dist/pdf/LICENSE-pdf.js`. The parts it bundles keep their own licenses,
which `build-web.sh` copies next to them: the Foxit fonts (BSD, from PDFium)
and the Liberation fonts (GPL 2 with the font exception) in
`dist/pdf/standard_fonts/`, OpenJPEG (BSD 2-clause), PDFium's JBIG2
decoder (BSD 3-clause) and qcms (MIT) in `dist/pdf/wasm/`, and the colour
profile (CC0) in `dist/pdf/iccs/`.
