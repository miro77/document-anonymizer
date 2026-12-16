// Reading text in images (screenshots, photos, scans) with Tesseract.js, and
// blacking out what the anonymizer found. Everything comes from dist/ocr/
// (scripts/fetch-ocr.sh, build-web.sh): Tesseract.js would otherwise load its
// code and language data from a CDN, which the page's CSP forbids anyway.

// The Italian data asks for a word list (ita.special-words) that does not
// exist; Tesseract logs "failed to load" and goes on without it.
const LANGS = ["deu", "fra", "ita", "eng"];
let tesseract = null;
let onProgress = () => {};

async function getWorker() {
  tesseract ??= (async () => {
    const base = new URL("ocr/", location.href).href;
    const { default: Tesseract } = await import("./ocr/tesseract.esm.min.js");
    return Tesseract.createWorker(LANGS, Tesseract.OEM.LSTM_ONLY, {
      workerPath: `${base}worker.min.js`,
      corePath: `${base}core/`,
      langPath: `${base}lang`,
      gzip: true,
      workerBlobURL: false, // a blob: worker would need a looser CSP
      cacheMethod: "none",  // the service worker keeps the files
      logger: (m) => onProgress(m),
    });
  })().catch((e) => {
    tesseract = null;
    throw new Error(`OCR is not available (${e.message ?? e}). Run scripts/fetch-ocr.sh and build again.`);
  });
  return tesseract;
}

/// Draws the image on a canvas: upright (EXIF orientation applied) and
/// without its metadata, which never reaches the output.
export async function loadImage(file) {
  const bitmap = await createImageBitmap(file, { imageOrientation: "from-image" });
  const canvas = Object.assign(document.createElement("canvas"), { width: bitmap.width, height: bitmap.height });
  canvas.getContext("2d").drawImage(bitmap, 0, 0);
  bitmap.close();
  return canvas;
}

/// The lines of words in the image, each word with its box in image pixels;
/// `paragraphStart` marks the first line of each paragraph.
export async function recognize(canvas, progress = () => {}) {
  onProgress = progress;
  const worker = await getWorker();
  // Tesseract reads text best at 20 to 40 pixels per line; screenshots have
  // about 12 to 16. Smaller images are read at twice their size.
  const scale = Math.max(canvas.width, canvas.height) < 2500 ? 2 : 1;
  let input = canvas;
  if (scale > 1) {
    input = Object.assign(document.createElement("canvas"), { width: canvas.width * scale, height: canvas.height * scale });
    const ctx = input.getContext("2d");
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(canvas, 0, 0, input.width, input.height);
  }
  const { data } = await worker.recognize(input, {}, { blocks: true, text: false });
  const lines = [];
  for (const block of data.blocks ?? []) {
    for (const para of block.paragraphs) {
      let first = true;
      for (const line of para.lines) {
        const words = line.words
          .filter((w) => w.text.trim())
          .map((w) => ({
            text: w.text,
            confidence: w.confidence,
            box: { x0: w.bbox.x0 / scale, y0: w.bbox.y0 / scale, x1: w.bbox.x1 / scale, y1: w.bbox.y1 / scale },
          }));
        if (words.length) {
          words.paragraphStart = first;
          first = false;
          lines.push(words);
        }
      }
    }
  }
  return lines;
}

/// Whether the image looks like a screenshot of Word (or another editor) with
/// its formatting marks shown: a dot for each space and ¶ at the end of each
/// paragraph. OCR reads the dots as quote marks, hyphens or colons glued to
/// the words ("‘Damen", "und-Herren") and an empty paragraph's ¶ as a line of
/// its own ("I", "1", "]"). It then joins and changes words, and personal data
/// is missed: with marks, OCR got 15 % of the characters of a letter wrong,
/// without them 0.1 %.
export function hasFormattingMarks(lines) {
  const words = lines.flat().map((w) => w.text);
  if (words.length < 20) return false;
  const glued = words.filter((w) => /^[‘’'"`´:·•-]\S/u.test(w) || /\p{L}[-·•:]\p{Ll}.*[-·•:]\p{L}/u.test(w)).length;
  const marks = lines.filter((line) => line.length === 1 && /^[^\p{L}\p{N}]?[\p{L}\p{N}]?[^\p{L}\p{N}]?$/u.test(line[0].text) && line[0].text.length <= 2).length;
  return glued / words.length > 0.25 || (marks >= 3 && marks / lines.length > 0.1);
}

/// A copy of the image with a black box over each word that has a
/// placeholder; neighbouring words with the same placeholder share one box,
/// labelled with the placeholder where it fits.
export function redact(canvas, lines, placeholders) {
  const out = Object.assign(document.createElement("canvas"), { width: canvas.width, height: canvas.height });
  const ctx = out.getContext("2d");
  ctx.drawImage(canvas, 0, 0);
  const pad = Math.max(2, Math.round(canvas.width / 600));
  lines.forEach((line, i) => {
    let run = null;
    const flush = () => {
      if (!run) return;
      const { x0, y0, x1, y1 } = run.box;
      const [x, y, w, h] = [x0 - pad, y0 - pad, x1 - x0 + 2 * pad, y1 - y0 + 2 * pad];
      ctx.fillStyle = "#000";
      ctx.fillRect(x, y, w, h);
      let size = Math.min(h * 0.7, 28);
      ctx.font = `600 ${size}px system-ui, sans-serif`;
      const width = ctx.measureText(run.label).width;
      if (width > w - 4) size *= (w - 4) / width;
      if (size >= 7) {
        ctx.font = `600 ${size}px system-ui, sans-serif`;
        ctx.fillStyle = "#fff";
        ctx.textBaseline = "middle";
        ctx.fillText(run.label, x + 2, y + h / 2, w - 4);
      }
      run = null;
    };
    line.forEach((word, j) => {
      const label = placeholders[i]?.[j];
      if (!label) return flush();
      if (run && run.label === label) {
        run.box = {
          x0: Math.min(run.box.x0, word.box.x0), y0: Math.min(run.box.y0, word.box.y0),
          x1: Math.max(run.box.x1, word.box.x1), y1: Math.max(run.box.y1, word.box.y1),
        };
      } else {
        flush();
        run = { label, box: { ...word.box } };
      }
    });
    flush();
  });
  return out;
}
