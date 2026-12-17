// The page: file input, review table and download. The anonymizer runs in
// worker.js so that the page stays responsive; text in images is read by
// ocr.js, PDF files by pdf.js.

import { hasFormattingMarks, loadImage, recognize, redact } from "./ocr.js";
import { readPdf, redactPdf } from "./pdf.js";
import { KINDS, buildExamples, toJsonl } from "./training.js";

const $ = (id) => document.getElementById(id);
const worker = new Worker("worker.js", { type: "module" });

let current = null;   // { kind: "docx" | "text" | "image" | "pdf", name, data }; for an image, data is
                      // { canvas, lines }, for a PDF { bytes, pdf } (pdf: readPdf's result, once read)
let lastResult = null;
let lastKeep = [];
let keptKinds = new Map();   // text the reviewer kept -> the kind it was found as
let termKinds = new Map();   // term the reviewer added -> the kind they chose for it
let modelVersion = "none";
let nextId = 1;
const pending = new Map();

function call(message, transfer = []) {
  const id = nextId++;
  worker.postMessage({ ...message, id }, transfer);
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
}

worker.onmessage = ({ data }) => {
  if (data.type === "status") return showStatus(data);
  const p = pending.get(data.id);
  if (!p) return;
  pending.delete(data.id);
  data.type === "error" ? p.reject(new Error(data.message)) : p.resolve(data);
};

function showStatus({ state, loaded, total, message, model }) {
  if (state === "ready") modelVersion = model;
  const pill = $("model-status");
  pill.className = `pill ${state}`;
  pill.textContent = {
    loading: total ? `Loading model ${Math.round((100 * loaded) / total)} %` : "Loading model…",
    ready: message ? "Model ready (not kept offline)" : "Model ready",
    missing: "Rules only (no model)",
    error: "Model failed, rules only",
  }[state];
  pill.title = message ?? (state === "missing"
    ? "Names, organizations and places need the NER model; see the README. E-mail, phone, IBAN, IDs, dates and addresses are still found."
    : "");
}

// --- input -----------------------------------------------------------------

const IMAGE = /\.(png|jpe?g|webp|gif|bmp|avif)$/i;

async function openFile(file) {
  const name = file.name.toLowerCase();
  if (current?.kind === "pdf") current.data.pdf?.doc.destroy();
  keptKinds = new Map();
  termKinds = new Map();
  if (file.type.startsWith("image/") || IMAGE.test(name)) {
    try {
      current = { kind: "image", name: file.name, data: { canvas: await loadImage(file), lines: null } };
    } catch (e) {
      return alert(`Could not open ${file.name} as an image:\n${e.message}`);
    }
  } else if (file.type === "application/pdf" || name.endsWith(".pdf")) {
    current = { kind: "pdf", name: file.name, data: { bytes: new Uint8Array(await file.arrayBuffer()), pdf: null } };
  } else if (name.endsWith(".docx")) {
    current = { kind: "docx", name: file.name, data: new Uint8Array(await file.arrayBuffer()) };
  } else {
    current = { kind: "text", name: file.name, data: await file.text() };
  }
  $("file-name").textContent = file.name;
  $("terms").value = "";
  await run([]);
}

$("file").addEventListener("change", (e) => e.target.files[0] && openFile(e.target.files[0]));
const drop = $("drop");
drop.addEventListener("dragover", (e) => { e.preventDefault(); drop.classList.add("over"); });
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  drop.classList.remove("over");
  if (e.dataTransfer.files[0]) openFile(e.dataTransfer.files[0]);
});
$("run-paste").addEventListener("click", () => {
  current = { kind: "text", name: "pasted text", data: $("paste").value };
  keptKinds = new Map();
  termKinds = new Map();
  $("file-name").textContent = "";
  run([]);
});

// A screenshot pasted anywhere on the page (Ctrl+V). Pasted text still goes
// into the text box.
document.addEventListener("paste", (e) => {
  const image = [...(e.clipboardData?.files ?? [])].find((f) => f.type.startsWith("image/"));
  if (!image) return;
  e.preventDefault();
  openFile(new File([image], `pasted image.${image.type.split("/")[1] || "png"}`, { type: image.type }));
});

// The same with a button, for those who don't know the shortcut, and on
// tablets. The browser may ask for permission to read the clipboard.
$("paste-image").addEventListener("click", async () => {
  if (!navigator.clipboard?.read) {
    $("file-name").textContent = "This browser can't read the clipboard from a button here. Press Ctrl+V (Cmd+V on a Mac) instead.";
    return;
  }
  try {
    for (const item of await navigator.clipboard.read()) {
      const type = item.types.find((t) => t.startsWith("image/"));
      if (type) {
        const blob = await item.getType(type);
        return openFile(new File([blob], `pasted image.${type.split("/")[1] || "png"}`, { type }));
      }
    }
    $("file-name").textContent = "The clipboard has no image. Take a screenshot first (Windows: Win+Shift+S, macOS: Cmd+Ctrl+Shift+4).";
  } catch (e) {
    $("file-name").textContent = e.name === "NotAllowedError"
      ? "The browser did not allow reading the clipboard. Press Ctrl+V (Cmd+V on a Mac) instead."
      : `Could not read the clipboard: ${e.message}`;
  }
});

// Files opened with the installed app ("Open with…", manifest file_handlers).
if ("launchQueue" in window) {
  launchQueue.setConsumer(async ({ files }) => {
    if (files.length) openFile(await files[0].getFile());
  });
}

// --- anonymize and review ----------------------------------------------------

let running = false;
let appliedTerms = "";   // the terms of the last run, to skip runs that change nothing
const readTerms = () => $("terms").value.split("\n").map((t) => t.trim()).filter(Boolean);
let queued = null;   // keep list of a run asked for while one was going

async function run(keep) {
  if (!current) return;
  if (running) {
    queued = keep;
    return;
  }
  running = true;
  const terms = readTerms();
  appliedTerms = terms.join("\n");
  document.body.classList.add("busy");
  try {
    // Send a copy: the original stays here for each change in the review.
    lastResult = current.kind === "image"
      ? await runImage(current.data, keep, terms)
      : current.kind === "pdf"
        ? await runPdf(current.data, keep, terms)
        : current.kind === "docx"
          ? await call({ type: "docx", bytes: current.data.slice(), keep, terms })
          : await call({ type: "text", text: current.data, keep, terms });
    render(lastResult, keep);
  } catch (e) {
    alert(`Could not anonymize ${current.name}:\n${e.message}`);
  } finally {
    document.body.classList.remove("busy");
    running = false;
  }
  if (queued) {
    const next = queued;
    queued = null;
    run(next);
  }
}

// OCR once per image; a change in the review only runs the anonymizer again.
async function runImage(image, keep, terms) {
  if (!image.lines) {
    const label = $("file-name").textContent;
    image.lines = await recognize(image.canvas, (m) => {
      const pct = m.progress ? ` ${Math.round(m.progress * 100)} %` : "";
      $("file-name").textContent = `${label}: ${m.status}${pct}`;
    });
    $("file-name").textContent = label;
  }
  const lines = image.lines.map((line) => line.map((w) => w.text));
  const paragraphStarts = image.lines.map((line) => line.paragraphStart);
  const result = await call({ type: "words", lines, paragraphStarts, keep, terms });
  const words = image.lines.flat();
  const unsure = words.filter((w) => w.confidence < 60).length;
  const warnings = [
    words.length
      ? "Text read from an image by OCR: check the picture below for anything it could not read, such as handwriting, small or faint text, logos and stamps."
      : "No text found in the image.",
  ];
  if (hasFormattingMarks(image.lines)) {
    warnings.unshift(
      "The image seems to show formatting marks (· for each space, ¶ at each paragraph end). " +
      "OCR reads them as letters and joins words, so personal data is likely missed. " +
      "Turn them off (Word: the ¶ button, or Ctrl+Shift+8; LibreOffice: Ctrl+F10) and take the screenshot again.",
    );
  }
  if (unsure) warnings.push(`${unsure} of ${words.length} words were hard to read; a misread number may have been missed.`);
  return { ...result, warnings, images: [redact(image.canvas, image.lines, result.words)] };
}

// A PDF is read once (text layer, OCR for scans); a change in the review runs the
// anonymizer again and draws the pages anew.
async function runPdf(data, keep, terms) {
  const label = $("file-name").textContent;
  const progress = (m) => { $("file-name").textContent = `${label}: ${m}`; };
  try {
    // pdf.js takes the buffer it is given: give it a copy.
    data.pdf ??= await readPdf(data.bytes.slice(), progress);
    const { pages } = data.pdf;
    const lines = pages.flatMap((p) => p.lines);
    const result = await call({
      type: "words",
      lines: lines.map((line) => line.map((w) => w.text)),
      paragraphStarts: lines.map((line) => line.paragraphStart),
      keep,
      terms,
    });
    const { pdf, previews } = await redactPdf(data.pdf, result.words, progress);

    const list = (f) => pages.flatMap((p, i) => (f(p) ? [i + 1] : [])).join(", ");
    const scanned = list((p) => p.ocr);
    const withImages = list((p) => p.images && !p.ocr);
    const ocrWords = pages.filter((p) => p.ocr).flatMap((p) => p.lines.flat());
    const unsure = ocrWords.filter((w) => w.confidence < 60).length;
    const warnings = [
      "The download is a new PDF made of pictures of the pages, with the personal data blacked out. " +
      "Its text can't be selected or searched, and links, form fields, bookmarks, attachments and metadata are left out. " +
      "Use \"Copy text\" for the anonymized text.",
    ];
    if (!lines.length) warnings.unshift("No text found in the PDF.");
    if (scanned) warnings.push(`Read by OCR, as they have no text layer: page ${scanned}. Check them for anything it could not read, such as handwriting, small or faint text, logos and stamps.`);
    if (unsure) warnings.push(`${unsure} of ${ocrWords.length} words read by OCR were hard to read; a misread number may have been missed.`);
    if (withImages) {
      warnings.push(`Page ${withImages} ${withImages.includes(",") ? "have" : "has"} images: text in them was checked only where the PDF has a text layer for it (a scan made searchable). Look at them before you pass the file on.`);
    }
    return { ...result, warnings, bytes: pdf, images: previews };
  } finally {
    $("file-name").textContent = label;
  }
}

function render(result, keep) {
  $("review").hidden = $("output").hidden = false;

  const warnings = $("warnings");
  warnings.replaceChildren(...(result.warnings ?? []).map((w) => Object.assign(document.createElement("li"), { textContent: w })));

  // Kept entities are not in the result, so list them from `keep` as well.
  const rows = $("entities");
  rows.replaceChildren();
  const addRow = (text, replacement, kept) => {
    const tr = rows.insertRow();
    const box = Object.assign(document.createElement("input"), { type: "checkbox", checked: kept });
    box.dataset.text = text;
    tr.insertCell().append(box);
    tr.insertCell().textContent = text;
    tr.insertCell().textContent = replacement;
  };
  for (const e of result.entities) addRow(e.text, e.replacement, false);
  for (const k of keep) addRow(k, "(kept)", true);

  showPreview(result.text);
  showImages(result.images ?? []);
  const image = current.kind === "image" || current.kind === "pdf";
  $("text-heading").hidden = $("download-text").hidden = $("ocr-raw-box").hidden = !image;
  $("text-heading").textContent = current.kind === "pdf" ? "Text of the PDF, anonymized" : "Text read from the image, anonymized";
  $("ocr-raw-summary").textContent = current.kind === "pdf"
    ? "Text of the PDF as read, before anonymizing (contains the personal data)"
    : "Text as OCR read it, before anonymizing (contains the personal data)";
  $("ocr-raw").textContent = current.kind === "image" ? ocrText(current.data.lines)
    : current.kind === "pdf" ? current.data.pdf.pages.map((p) => ocrText(p.lines)).join("\n\n") : "";
  $("copy-status").textContent = "";
  $("download").textContent = { image: "Download image", pdf: "Download PDF", docx: "Download document", text: "Download" }[current.kind];
  lastKeep = keep;
  showTraining();
}

// The recognized lines as text: the lines of a paragraph as OCR found them,
// paragraphs separated by an empty line.
function ocrText(lines) {
  return lines
    .map((line, i) => (i > 0 && line.paragraphStart ? "\n" : "") + line.map((w) => w.text).join(" "))
    .join("\n");
}

// The redacted image, or the pages of a PDF: canvases or image blobs.
function showImages(images) {
  const box = $("images");
  for (const img of box.querySelectorAll("img")) URL.revokeObjectURL(img.src);
  box.replaceChildren();
  box.hidden = !images.length;
  images.forEach((image, i) => {
    const img = Object.assign(document.createElement("img"), {
      alt: images.length > 1 ? `Page ${i + 1}, with the personal data blacked out` : "The image with the personal data blacked out",
    });
    box.append(img);
    if (image instanceof Blob) img.src = URL.createObjectURL(image);
    else image.toBlob((blob) => { img.src = URL.createObjectURL(blob); }, "image/png");
  });
}

function showPreview(text) {
  // Highlight placeholders; built as text nodes, never as HTML.
  const pre = $("preview");
  pre.replaceChildren();
  let pos = 0;
  for (const m of text.matchAll(/\[[A-Z]+_\d+\]/g)) {
    pre.append(text.slice(pos, m.index), Object.assign(document.createElement("mark"), { textContent: m[0] }));
    pos = m.index + m[0].length;
  }
  pre.append(text.slice(pos));
}

function applyReview() {
  clearTimeout(tickTimer);
  const keep = [...document.querySelectorAll("#entities input:checked")].map((b) => b.dataset.text);
  // What each kept text was found as, for the training file.
  for (const e of lastResult?.entities ?? []) if (keep.includes(e.text) && !keptKinds.has(e.text)) keptKinds.set(e.text, e.kind);
  run(keep);
}

// Ticking or unticking "keep" updates the result at once; a short pause
// first, so that several ticks in a row make one run.
let tickTimer = null;
$("entities").addEventListener("change", (e) => {
  if (e.target.type !== "checkbox") return;
  clearTimeout(tickTimer);
  tickTimer = setTimeout(applyReview, 400);
});

// So does a term added under "Also remove", once typing stops for a second
// (or the box is left), if the list of terms changed.
const termsChanged = () => current && readTerms().join("\n") !== appliedTerms;
$("terms").addEventListener("input", () => {
  clearTimeout(tickTimer);
  tickTimer = setTimeout(() => termsChanged() && applyReview(), 1000);
});
$("terms").addEventListener("blur", () => {
  if (termsChanged()) applyReview();
});

// --- training file -------------------------------------------------------------

// Where training files go. A placeholder for now: put the team's address here.
const TRAINING_EMAIL = "training@example.com";

const KIND_NAMES = {
  person: "Person", org: "Organization", location: "Place", address: "Address", email: "E-mail",
  phone: "Phone", iban: "IBAN", id: "ID number", date: "Date", url: "URL", ip: "IP address",
  mac: "MAC address", card: "Credit card", amount: "Amount", job: "Job title", relation: "Family role",
  attribute: "Other attribute (age, religion, ...)",
};

// Shown when the reviewer corrected something: a kind to choose for each
// added term, and the file as it would be downloaded.
function showTraining() {
  const terms = (lastResult?.entities ?? []).filter((e) => e.kind === "term");
  const box = $("train-box");
  box.hidden = !terms.length && !lastKeep.length;
  if (box.hidden) return;
  const list = $("train-terms");
  list.replaceChildren(...terms.map((t) => {
    const select = document.createElement("select");
    select.append(
      new Option("Choose what it is…", ""),
      ...KINDS.map((k) => new Option(KIND_NAMES[k], k)),
      new Option("Leave its sentences out", "skip"),
    );
    select.value = termKinds.get(t.text) ?? "";
    select.addEventListener("change", () => {
      termKinds.set(t.text, select.value);
      updateTraining();
    });
    const label = document.createElement("label");
    label.append(Object.assign(document.createElement("span"), { textContent: `You added: ${t.text}` }), select);
    return label;
  }));
  updateTraining();
}

function trainingExamples() {
  const terms = lastResult.entities.filter((e) => e.kind === "term");
  return buildExamples({
    text: lastResult.text,
    entities: lastResult.entities,
    kept: lastKeep.map((text) => ({ text, kind: keptKinds.get(text) ?? null })),
    termKinds: new Map(terms.map((t) => [t.replacement, termKinds.get(t.text) ?? ""])),
    model: modelVersion,
  });
}

function updateTraining() {
  const terms = lastResult.entities.filter((e) => e.kind === "term");
  const open = terms.filter((t) => !termKinds.get(t.text)).length;
  const examples = trainingExamples();
  $("train-preview").textContent = toJsonl(examples);
  $("train-status").textContent = "";
  $("train-count").textContent = open
    ? `Choose what each added term is (or leave its sentences out): ${open} left.`
    : `${examples.length} sentence${examples.length === 1 ? "" : "s"}${examples.length ? ", made-up values in place of the personal data:" : "."}`;
  $("train-download").disabled = $("train-email").disabled = !!open || !examples.length;
}

// The file as shown in the preview: that is what the reviewer read.
function trainingFile() {
  const stamp = new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "");
  return new File([$("train-preview").textContent], `training-${stamp}.jsonl`, { type: "text/plain" });
}

function downloadFile(file) {
  const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(file), download: file.name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
}

$("train-download").addEventListener("click", () => downloadFile(trainingFile()));

// By e-mail: where the system can share files (phones, Chrome and Edge on
// Windows and macOS), its share menu opens with the file attached. Elsewhere
// the file is downloaded and a new e-mail opens, to attach it to. Nothing is
// sent until the user sends the e-mail.
$("train-email").addEventListener("click", async () => {
  const file = trainingFile();
  const subject = `Anonymizer training data (model ${modelVersion})`;
  const body = `Training file of the Document Anonymizer: corrected sentences, with made-up values in place of the personal data.\nTo: ${TRAINING_EMAIL}`;
  if (navigator.canShare?.({ files: [file] })) {
    try {
      await navigator.share({ files: [file], title: subject, text: body });
      $("train-status").textContent = `Choose your e-mail app and send it to ${TRAINING_EMAIL}.`;
      return;
    } catch (e) {
      if (e.name === "AbortError") return; // the user closed the share menu
    }
  }
  downloadFile(file);
  const mail = `mailto:${TRAINING_EMAIL}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(
    `Please attach ${file.name} (just downloaded) to this e-mail.\n\nIt holds the sentences I corrected in the Document Anonymizer, with made-up values in place of the personal data.`,
  )}`;
  Object.assign(document.createElement("a"), { href: mail }).click();
  $("train-status").textContent = `Downloaded ${file.name}. Attach it to the new e-mail to ${TRAINING_EMAIL}. No e-mail opened? Send the file to that address yourself.`;
});

$("download").addEventListener("click", async () => {
  if (!lastResult) return;
  const stamp = new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "");
  // Not the original file name: names often appear in it.
  const [blob, name] = current.kind === "image"
    ? [await new Promise((r) => lastResult.images[0].toBlob(r, "image/png")), `anonymized-${stamp}.png`]
    : current.kind === "pdf"
      ? [new Blob([lastResult.bytes], { type: "application/pdf" }), `anonymized-${stamp}.pdf`]
      : current.kind === "docx"
        ? [new Blob([lastResult.bytes], { type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document" }), `anonymized-${stamp}.docx`]
        : [new Blob([lastResult.text], { type: "text/plain;charset=utf-8" }), `anonymized-${stamp}.txt`];
  const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(blob), download: name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
});

$("copy-text").addEventListener("click", async () => {
  if (!lastResult) return;
  try {
    await navigator.clipboard.writeText(lastResult.text);
    $("copy-status").textContent = "Copied.";
  } catch {
    // No clipboard API (plain http) or refused: select the text to copy by hand.
    getSelection().selectAllChildren($("preview"));
    $("copy-status").textContent = "Selected: press Ctrl+C to copy.";
  }
});

$("download-text").addEventListener("click", () => {
  if (!lastResult) return;
  const stamp = new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "");
  const a = Object.assign(document.createElement("a"), {
    href: URL.createObjectURL(new Blob([lastResult.text], { type: "text/plain;charset=utf-8" })),
    download: `anonymized-${stamp}.txt`,
  });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
});

// --- installation and offline ------------------------------------------------

let installPrompt = null;
window.addEventListener("beforeinstallprompt", (e) => {
  e.preventDefault();
  installPrompt = e;
  $("install").hidden = false;
});
$("install").addEventListener("click", async () => {
  $("install").hidden = true;
  await installPrompt?.prompt();
  installPrompt = null;
});

if ("serviceWorker" in navigator) {
  // A new build takes over at once (sw.js: skipWaiting, clients.claim), but
  // this page still runs the old one: reload, unless a document is open.
  const hadController = !!navigator.serviceWorker.controller;
  navigator.serviceWorker.addEventListener("controllerchange", () => {
    if (hadController && !current) location.reload();
  });
  navigator.serviceWorker.register("sw.js");
}
// Ask the browser not to evict the cached model when space runs low.
navigator.storage?.persist?.();

worker.postMessage({ type: "init" });
