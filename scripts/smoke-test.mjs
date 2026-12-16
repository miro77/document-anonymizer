// Runs the built wasm (dist/pkg) on samples/sample-de-fr.docx in Node and
// checks that no personal data is left in any part of the output.
//   node scripts/smoke-test.mjs [--out anonymized.docx]
// Names, organizations and places are only checked when models/ has a model.
import fs from "node:fs";
import zlib from "node:zlib";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const { default: init, Engine } = await import(path.join(root, "dist/pkg/anon_web.js"));
await init({ module_or_path: fs.readFileSync(path.join(root, "dist/pkg/anon_web_bg.wasm")) });

const engine = new Engine();
const models = path.join(root, "models");
if (fs.existsSync(path.join(models, "ner.onnx"))) {
  const t = Date.now();
  const read = (f) => fs.readFileSync(path.join(models, f));
  engine.loadModel(read("ner.onnx"), read("tokenizer.json"), read("config.json"));
  console.log(`model loaded in ${Date.now() - t} ms`);
}

const t = Date.now();
const input = fs.readFileSync(path.join(root, "samples/sample-de-fr.docx"));
const result = engine.anonymizeDocx(input, [], []);
console.log(`anonymized in ${Date.now() - t} ms\n\n${result.text}\n`);
for (const e of result.entities) console.log(`  ${e.replacement.padEnd(14)} ${e.kind.padEnd(9)} ${e.text}`);

const outIndex = process.argv.indexOf("--out");
if (outIndex > 0) fs.writeFileSync(process.argv[outIndex + 1], result.bytes);

// Minimal ZIP reader: name -> text of each part.
function unzip(buf) {
  const eocd = buf.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  const count = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  const parts = new Map();
  for (let i = 0; i < count; i++) {
    const method = buf.readUInt16LE(p + 10), size = buf.readUInt32LE(p + 20);
    const [nlen, elen, clen] = [28, 30, 32].map((o) => buf.readUInt16LE(p + o));
    const local = buf.readUInt32LE(p + 42);
    const name = buf.toString("utf8", p + 46, p + 46 + nlen);
    const start = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
    const data = buf.subarray(start, start + size);
    parts.set(name, (method === 8 ? zlib.inflateRawSync(data) : data).toString("utf8"));
    p += 46 + nlen + elen + clen;
  }
  return parts;
}

const parts = unzip(Buffer.from(result.bytes));
const all = [...parts.values()].join("\n");
const byRules = [
  "anna.mueller", "example.de", "thomas.becker@", "jp.lafontaine", "DE89 3704", "FR76 3000",
  "86 095 742 719", "1 85 05 78 006 084 91", "1234567", "9876543", "06 12 34 56 78",
  "Musterstraße", "10115", "rue de la Paix", "75002", "03.07.2025", "janvier 1980",
  "Jean Dupont", "Claire Martin", 'w:initials="CM"',
  "A628194821", "12030270M342", "M AB 1234", "HRB 123456", "DE212233079", "beispiel-gmbh.de/team",
];
const byModel = ["Anna", "Müller", "Becker", "Jean-Pierre", "Fontaine", "Beispiel GmbH", "München"];
const check = engine.hasModel ? [...byRules, ...byModel] : byRules;
const left = check.filter((s) => all.includes(s));
if (!engine.hasModel) {
  const names = byModel.filter((s) => all.includes(s));
  console.log(`\nno model: names left as expected: ${names.join(", ")}`);
}
if (left.length) {
  console.error(`\nFAIL: still in the document: ${left.join(" | ")}`);
  for (const [name, xml] of parts) for (const s of left) if (xml.includes(s)) console.error(`  ${s} in ${name}`);
  process.exit(1);
}
console.log(`\nOK: none of ${check.length} checked values left in ${parts.size} parts`);
