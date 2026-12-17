// Runs the anonymizer (pkg/anon_web.js, built from anon-web) off the main
// thread. The NER model is downloaded once and kept in the Cache API; without
// it the anonymizer runs on rules only. Where the cache can't take it (a
// private window has a small quota), the model still runs, downloaded again
// next time.

import init, { Engine } from "./pkg/anon_web.js";

// Stamped by build-web.sh from the model files, so a new model replaces the
// cached one.
const MODEL_VERSION = "__MODEL_VERSION__";
const MODEL_CACHE = `models-${MODEL_VERSION}`;
const FILES = ["models/config.json", "models/tokenizer.json", "models/ner.onnx"];

const status = (state, extra = {}) => postMessage({ type: "status", state, model: MODEL_VERSION, ...extra });

const ready = (async () => {
  await init();
  const engine = new Engine();
  if (MODEL_VERSION === "none") {
    status("missing");
    return engine;
  }
  try {
    status("loading");
    const { files: [config, tokenizer, model], kept } = await loadModelFiles();
    engine.loadModel(model, tokenizer, config);
    status("ready", kept ? {} : {
      message: self.isSecureContext
        ? "The browser did not let the app keep the model (storage full, or a private window): " +
          "it is downloaded again next time, and the app needs the network to start."
        : "The page is not served over HTTPS (or from localhost), so the browser keeps nothing: " +
          "the model is downloaded each time, and the app does not work offline or install.",
    });
    for (const name of (await self.caches?.keys().catch(() => [])) ?? []) {
      if (name.startsWith("models-") && name !== MODEL_CACHE) caches.delete(name);
    }
  } catch (e) {
    console.error(e);
    status("error", { message: String(e.message ?? e) });
  }
  return engine;
})();

async function loadModelFiles() {
  // No Cache API over plain http (other than localhost), and it may be
  // refused: then the model is downloaded each time.
  const cache = (await self.caches?.open(MODEL_CACHE).catch(() => null)) ?? null;
  const out = [];
  let kept = !!cache;
  for (const url of FILES) {
    const hit = await cache?.match(url);
    if (hit) {
      out.push(new Uint8Array(await hit.arrayBuffer()));
      continue;
    }
    const res = await fetch(url, { cache: "no-store" });
    if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
    const bytes = await readWithProgress(res);
    if (!cache) {
      out.push(bytes);
      continue;
    }
    try {
      await cache.put(url, new Response(bytes));
    } catch (e) {
      console.warn(`${url} not cached:`, e);
      kept = false;
    }
    out.push(bytes);
  }
  return { files: out, kept };
}

async function readWithProgress(res) {
  const total = Number(res.headers.get("content-length")) || 0;
  const reader = res.body.getReader();
  const chunks = [];
  let loaded = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    loaded += value.length;
    if (total > 1e6) status("loading", { loaded, total });
  }
  const bytes = new Uint8Array(loaded);
  let pos = 0;
  for (const c of chunks) {
    bytes.set(c, pos);
    pos += c.length;
  }
  return bytes;
}

onmessage = async ({ data }) => {
  if (data.type === "init") return;
  const { id } = data;
  try {
    const engine = await ready;
    if (data.type === "text") {
      const r = engine.anonymizeText(data.text, data.keep, data.terms);
      postMessage({ type: "result", id, ...r });
    } else if (data.type === "words") {
      const r = engine.anonymizeWords(data.lines, Uint8Array.from(data.paragraphStarts, Number), data.keep, data.terms);
      postMessage({ type: "result", id, ...r });
    } else if (data.type === "docx") {
      const r = engine.anonymizeDocx(data.bytes, data.keep, data.terms);
      postMessage({ type: "result", id, ...r }, [r.bytes.buffer]);
    }
  } catch (e) {
    postMessage({ type: "error", id, message: String(e.message ?? e) });
  }
};
