// PDF files: pdf.js (dist/pdf/, from scripts/fetch-ocr.sh and build-web.sh)
// draws each page and gives the position of its text; pages without text
// (scans) are read by OCR. The result is a new PDF made only of the redacted
// page images: no text layer, no metadata, no attachments, no form data, so
// nothing that was blacked out or hidden can be copied out of it.

import { recognize, redact } from "./ocr.js";

// Pixels per PDF point (1/72 inch) the pages are drawn at: 144 dpi. OCR reads
// them at twice that (ocr.js).
const SCALE = 2;
const MAX_SIDE = 4000;   // pixels, for large pages such as plans
const JPEG_QUALITY = 0.9;

let pdfjs = null;

async function getPdfjs() {
  pdfjs ??= import("./pdf/pdf.min.mjs").then((m) => {
    m.GlobalWorkerOptions.workerSrc = new URL("pdf/pdf.worker.min.mjs", location.href).href;
    return m;
  }).catch((e) => {
    pdfjs = null;
    throw new Error(`PDF support is not available (${e.message ?? e}). Run scripts/fetch-ocr.sh and build again.`);
  });
  return pdfjs;
}

/// Opens a PDF. Returns { doc, pages }, where pages[i] is { lines, ocr,
/// images, width, height, scale } for page i+1: the lines of words with their
/// boxes in the pixels of the drawn page, whether OCR read them, and whether
/// the page has images or drawings whose text was not read.
export async function readPdf(bytes, progress = () => {}) {
  const lib = await getPdfjs();
  const base = new URL("pdf/", location.href).href;
  let doc;
  try {
    doc = await lib.getDocument({
      data: bytes,
      cMapUrl: `${base}cmaps/`,
      standardFontDataUrl: `${base}standard_fonts/`,
      wasmUrl: `${base}wasm/`,
      iccUrl: `${base}iccs/`,
      enableXfa: false,
    }).promise;
  } catch (e) {
    if (e.name === "PasswordException") throw new Error("The PDF is protected by a password. Remove the password (print it to a new PDF) and try again.");
    throw e;
  }
  const pages = [];
  for (let n = 1; n <= doc.numPages; n++) {
    progress(`reading page ${n} of ${doc.numPages}`);
    const page = await doc.getPage(n);
    const base1 = page.getViewport({ scale: 1 });
    const scale = Math.min(SCALE, MAX_SIDE / Math.max(base1.width, base1.height));
    const viewport = page.getViewport({ scale });
    const [lines, annotLines, images] = await Promise.all([
      textLines(lib, page, viewport),
      annotationLines(page, viewport),
      hasImages(lib, page),
    ]);
    const info = { width: base1.width, height: base1.height, scale, ocr: false, images, lines: [...lines, ...annotLines] };
    // No text layer: a scan, or text drawn as outlines. Read it with OCR.
    const chars = lines.flat().reduce((sum, w) => sum + w.text.length, 0);
    if (chars < 20) {
      const canvas = await renderPage(lib, page, viewport);
      info.lines = [
        ...(await recognize(canvas, (m) => {
          const pct = m.progress ? ` ${Math.round(m.progress * 100)} %` : "";
          progress(`page ${n} of ${doc.numPages}: ${m.status}${pct}`);
        })),
        ...annotLines,
      ];
      info.ocr = true;
      releaseCanvas(canvas);
    }
    pages.push(info);
    page.cleanup();
  }
  return { doc, pages };
}

/// Draws each page, blacks out the words that have a placeholder and makes a
/// PDF of the images. `placeholders` is anonymizeWords' `words`, for the lines
/// of all pages in order. Returns { pdf: Uint8Array, previews: [Blob] }.
export async function redactPdf(pdf, placeholders, progress = () => {}) {
  const lib = await getPdfjs();
  const out = [];
  const previews = [];
  let first = 0;
  for (let i = 0; i < pdf.pages.length; i++) {
    progress(`drawing page ${i + 1} of ${pdf.pages.length}`);
    const info = pdf.pages[i];
    const page = await pdf.doc.getPage(i + 1);
    const canvas = await renderPage(lib, page, page.getViewport({ scale: info.scale }));
    page.cleanup();
    const redacted = redact(canvas, info.lines, placeholders.slice(first, first + info.lines.length));
    first += info.lines.length;
    releaseCanvas(canvas);
    const jpeg = await new Promise((r) => redacted.toBlob(r, "image/jpeg", JPEG_QUALITY));
    out.push({ jpeg: new Uint8Array(await jpeg.arrayBuffer()), pixelWidth: redacted.width, pixelHeight: redacted.height, width: info.width, height: info.height });
    previews.push(jpeg);
    releaseCanvas(redacted);
  }
  return { pdf: imagesToPdf(out), previews };
}

async function renderPage(lib, page, viewport) {
  const canvas = Object.assign(document.createElement("canvas"), { width: Math.ceil(viewport.width), height: Math.ceil(viewport.height) });
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  // ENABLE draws form fields and annotations as they appear on paper.
  await page.render({ canvas, canvasContext: ctx, viewport, annotationMode: lib.AnnotationMode.ENABLE, background: "#fff" }).promise;
  return canvas;
}

// Frees a canvas' memory at once, instead of when it is collected.
function releaseCanvas(canvas) {
  canvas.width = canvas.height = 0;
}

async function hasImages(lib, page) {
  const { fnArray } = await page.getOperatorList();
  const { paintImageXObject, paintInlineImageXObject, paintImageXObjectRepeat, paintInlineImageXObjectGroup } = lib.OPS;
  return fnArray.some((op) => op === paintImageXObject || op === paintInlineImageXObject || op === paintImageXObjectRepeat || op === paintInlineImageXObjectGroup);
}

/// The text layer of a page as lines of words, each word with its box on the
/// drawn page. pdf.js gives runs of text with their position, width and font
/// size; where each character of a run lies is estimated with a similar font.
async function textLines(lib, page, viewport) {
  const { items, styles } = await page.getTextContent();
  const measure = document.createElement("canvas").getContext("2d");
  const lines = [];
  let chars = [];    // { ch, box } of the current line
  let line = null;   // the current line: start, direction, size, end, in pixels
  let prev = null;   // the line before it, for paragraphs

  const flush = () => {
    const words = toWords(chars);
    if (words.length) {
      // A new paragraph after a gap of more than about one empty line, or
      // where the font size changes.
      const gap = prev && (line.x - prev.x) * -line.uy + (line.y - prev.y) * line.ux;
      words.paragraphStart = !prev || Math.abs(gap) > 1.8 * prev.size || Math.abs(line.size - prev.size) > 0.2 * prev.size;
      lines.push(words);
      prev = line;
    }
    chars = [];
    line = null;
  };

  for (const item of items) {
    if (item.str === undefined) continue;
    const style = styles[item.fontName] ?? {};
    const t = lib.Util.transform(viewport.transform, item.transform);
    const size = Math.hypot(t[2], t[3]);
    const length = Math.hypot(t[0], t[1]);
    if (!size || !length) continue;
    const [ux, uy] = [t[0] / length, t[1] / length]; // along the text
    const [vx, vy] = [t[2] / size, t[3] / size];     // up from the baseline
    const width = item.width * viewport.scale;
    const [x, y] = [t[4], t[5]];
    const blank = !item.str.trim();

    if (!blank && line) {
      // Same line: same direction, baseline close, not far behind.
      const across = (x - line.x) * -line.uy + (y - line.y) * line.ux;
      const along = (x - line.end.x) * ux + (y - line.end.y) * uy;
      const sameLine = !line.closed && Math.abs(ux - line.ux) < 0.05 && Math.abs(uy - line.uy) < 0.05 &&
        Math.abs(across) < 0.5 * Math.max(size, line.size) && along > -size;
      if (!sameLine) flush();
      else if (along > 0.15 * size && chars.length && !/\s/.test(chars.at(-1).ch) && !/^\s/.test(item.str)) {
        chars.push({ ch: " " }); // a gap without a space character
      }
    }
    if (!blank) {
      line ??= { x, y, ux, uy, size, end: { x, y } };
      line.size = Math.max(line.size, size);
      line.end = { x: x + ux * width, y: y + uy * width };
    }
    if (!line) continue;
    // Where each character starts and ends along the run, in proportion to
    // its width in a similar font.
    measure.font = `100px ${style.fontFamily ?? "sans-serif"}`;
    const total = measure.measureText(item.str).width || 1;
    const ascent = style.ascent ?? 0.8;
    const descent = style.descent ?? -0.2;
    let before = 0;
    for (const ch of item.str) {
      const after = before + measure.measureText(ch).width;
      const [s0, s1] = [(before / total) * width, (after / total) * width];
      const corners = [[s0, descent], [s1, descent], [s0, ascent], [s1, ascent]]
        .map(([s, h]) => [x + ux * s + vx * h * size, y + uy * s + vy * h * size]);
      const xs = corners.map((c) => c[0]), ys = corners.map((c) => c[1]);
      chars.push({ ch, box: { x0: Math.min(...xs), y0: Math.min(...ys), x1: Math.max(...xs), y1: Math.max(...ys) } });
      before = after;
    }
    if (item.hasEOL) line.closed = true;
  }
  if (line) flush();
  if (lines.length) lines[0].paragraphStart = true;
  return lines;
}

// Splits a line of characters into words at white space; a word's box holds
// all its characters.
function toWords(chars) {
  const words = [];
  let word = null;
  for (const { ch, box } of chars) {
    if (/\s/.test(ch) || !box) {
      word = null;
      continue;
    }
    if (!word) {
      word = { text: "", confidence: 100, box: { ...box } };
      words.push(word);
    }
    word.text += ch;
    word.box = {
      x0: Math.min(word.box.x0, box.x0), y0: Math.min(word.box.y0, box.y0),
      x1: Math.max(word.box.x1, box.x1), y1: Math.max(word.box.y1, box.y1),
    };
  }
  return words;
}

/// The text shown in form fields and annotations (free text, stamps with
/// text), which is not in the page's text layer. Each becomes a paragraph of
/// its own, and every word of it gets the whole field as its box: a field
/// with personal data in it is blacked out as a whole.
async function annotationLines(page, viewport) {
  const lines = [];
  for (const a of await page.getAnnotations({ intent: "display" })) {
    if (a.hidden || !a.rect) continue;
    let text = a.textContent ?? [];
    if (!text.length && typeof a.fieldValue === "string" && a.fieldType === "Tx") text = a.fieldValue.split("\n");
    const [r0, r1, r2, r3] = a.rect;
    const corners = [[r0, r1], [r2, r1], [r0, r3], [r2, r3]].map(([x, y]) => viewport.convertToViewportPoint(x, y));
    const xs = corners.map((c) => c[0]), ys = corners.map((c) => c[1]);
    const box = { x0: Math.min(...xs), y0: Math.min(...ys), x1: Math.max(...xs), y1: Math.max(...ys) };
    let first = true;
    for (const row of text) {
      const words = row.split(/\s+/).filter(Boolean).map((t) => ({ text: t, confidence: 100, box }));
      if (!words.length) continue;
      words.paragraphStart = first;
      first = false;
      lines.push(words);
    }
  }
  return lines;
}

/// A PDF with one JPEG image per page, filling the page: `pages` is
/// [{ jpeg, pixelWidth, pixelHeight, width, height }], width and height in
/// points. Nothing else goes in: no text, no metadata.
export function imagesToPdf(pages) {
  const enc = new TextEncoder();
  const chunks = [];
  const offsets = [];
  let length = 0;
  const put = (data) => {
    const bytes = typeof data === "string" ? enc.encode(data) : data;
    chunks.push(bytes);
    length += bytes.length;
  };
  const object = (n, ...parts) => {
    offsets[n] = length;
    put(`${n} 0 obj\n`);
    parts.forEach(put);
    put("\nendobj\n");
  };
  const num = (v) => String(Math.round(v * 100) / 100);

  put("%PDF-1.4\n");
  put(new Uint8Array([0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a])); // marks the file as binary
  const kids = pages.map((_, i) => `${3 + 3 * i} 0 R`).join(" ");
  object(1, "<< /Type /Catalog /Pages 2 0 R >>");
  object(2, `<< /Type /Pages /Kids [${kids}] /Count ${pages.length} >>`);
  pages.forEach((p, i) => {
    const [page, contents, image] = [3 + 3 * i, 4 + 3 * i, 5 + 3 * i];
    const [w, h] = [num(p.width), num(p.height)];
    object(page, `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${w} ${h}] /Resources << /XObject << /Im0 ${image} 0 R >> >> /Contents ${contents} 0 R >>`);
    const draw = `q ${w} 0 0 ${h} 0 0 cm /Im0 Do Q`;
    object(contents, `<< /Length ${draw.length} >>\nstream\n${draw}\nendstream`);
    object(image,
      `<< /Type /XObject /Subtype /Image /Width ${p.pixelWidth} /Height ${p.pixelHeight} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${p.jpeg.length} >>\nstream\n`,
      p.jpeg,
      "\nendstream");
  });
  const size = 3 + 3 * pages.length;
  const xref = length;
  put(`xref\n0 ${size}\n0000000000 65535 f \n`);
  for (let n = 1; n < size; n++) put(`${String(offsets[n]).padStart(10, "0")} 00000 n \n`);
  put(`trailer\n<< /Size ${size} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`);

  const out = new Uint8Array(length);
  let pos = 0;
  for (const c of chunks) {
    out.set(c, pos);
    pos += c.length;
  }
  return out;
}
