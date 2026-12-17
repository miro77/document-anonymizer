// "Help improve the model": a training file of the sentences the reviewer
// corrected, with made-up values in place of the personal data. It is only
// built on this device and downloaded; the user decides whether to send it.
//
// The anonymized text is the basis: every found entity is a placeholder in
// it, so no original value is copied. Each placeholder becomes a made-up
// value of its kind, and its position is the label. A sentence goes into the
// file only if it has a correction in it:
// - "missed": a term the reviewer added under "Also remove", with the kind
//   they chose for it;
// - "not_personal": a text the reviewer ticked "keep", with the kind it was
//   found as. It stays as it is in the text.
//
// One JSON object per line:
//   { "text", "entities": [{ start, end, kind }], "corrections": [...], "model" }
// start and end count Unicode code points (Python string indices).

export const KINDS = [
  "person", "org", "location", "address", "email", "phone", "iban", "id", "date",
  "url", "ip", "mac", "card", "amount", "job", "relation", "attribute",
];

const PLACEHOLDER = /\[([A-Z]+)_(\d+)\]/g;

/// The training examples. `text` and `entities` are the last result of the
/// anonymizer, `kept` is [{ text, kind }] of what the reviewer kept,
/// `termKinds` maps the placeholder of each added term ("[REDACTED_1]") to
/// the kind chosen for it, or "skip" to leave its sentences out.
export function buildExamples({ text, entities, kept, termKinds, model }) {
  const byPlaceholder = new Map();
  for (const e of entities) if (!byPlaceholder.has(e.replacement)) byPlaceholder.set(e.replacement, e);
  const fakes = new Map(); // placeholder -> made-up value, the same each time
  const examples = [];

  for (const sentence of sentences(text)) {
    const placeholders = [...sentence.matchAll(PLACEHOLDER)].map((m) => m[0]);
    const terms = placeholders.filter((p) => p.startsWith("[REDACTED_"));
    if (terms.some((p) => !termKinds.get(p) || termKinds.get(p) === "skip")) continue;
    const lower = sentence.toLowerCase();
    const keptHere = kept.filter((k) => k.text && lower.includes(k.text.toLowerCase()));
    if (!terms.length && !keptHere.length) continue;

    // Fill in made-up values and note where they are.
    let out = "";
    let pos = 0;
    const spans = [];
    for (const m of sentence.matchAll(PLACEHOLDER)) {
      out += sentence.slice(pos, m.index);
      const isTerm = m[0].startsWith("[REDACTED_");
      const original = byPlaceholder.get(m[0]);
      const kind = isTerm ? termKinds.get(m[0]) : original?.kind ?? m[1].toLowerCase();
      if (!fakes.has(m[0])) fakes.set(m[0], fake(kind, original?.text ?? ""));
      const value = fakes.get(m[0]);
      spans.push({ start: out.length, end: out.length + value.length, kind, missed: isTerm });
      out += value;
      pos = m.index + m[0].length;
    }
    out += sentence.slice(pos);

    const corrections = spans.filter((s) => s.missed).map((s) => ({ type: "missed", start: s.start, end: s.end, kind: s.kind }));
    const outLower = out.toLowerCase();
    for (const k of keptHere) {
      const needle = k.text.toLowerCase();
      for (let i = outLower.indexOf(needle); i >= 0; i = outLower.indexOf(needle, i + needle.length)) {
        const end = i + needle.length;
        if (spans.some((s) => s.start < end && i < s.end)) continue;
        corrections.push({ type: "not_personal", start: i, end, found_as: k.kind });
      }
    }
    if (!corrections.length) continue;

    const cp = (i) => [...out.slice(0, i)].length; // UTF-16 index -> code point
    examples.push({
      text: out,
      entities: spans.map((s) => ({ start: cp(s.start), end: cp(s.end), kind: s.kind })),
      corrections: corrections
        .sort((a, b) => a.start - b.start)
        .map((c) => ({ ...c, start: cp(c.start), end: cp(c.end) })),
      model,
    });
  }
  return examples;
}

/// The text split into sentences: at line breaks, and after . ! ? before a
/// capital letter, but not after a short word with a period, which is more
/// often an abbreviation ("Nr.", "Dr.", "USt-IdNr.") than the end of a
/// sentence. Two sentences in one example do no harm; half of one would.
function sentences(text) {
  return text
    .split(/\n+/)
    .flatMap((p) => p.split(/(?<=[.!?])(?<!(?:^|[\s(\-/])\p{L}{1,4}\.)\s+(?=\p{Lu})/u))
    .map((s) => s.trim())
    .filter(Boolean);
}

// --- made-up values ------------------------------------------------------------

const FIRST = ["Lea", "Noah", "Mia", "Luca", "Sophie", "Elias", "Chiara", "Matteo", "Camille", "Louis", "Nina", "Jonas", "Laura", "Marco", "Élodie", "Fabian", "Sara", "Timo", "Anouk", "Reto"];
const LAST = ["Keller", "Brunner", "Gerber", "Huber", "Moser", "Bianchi", "Rochat", "Favre", "Schmid", "Wenger", "Steiner", "Bühler", "Ferrari", "Girard", "Lehmann", "Zbinden", "Marti", "Rossier", "Baumann", "Colombo"];
const ORG_WORDS = ["Alpen", "Seeblick", "Rhein", "Jura", "Lindenhof", "Bergquelle", "Aare", "Matterhorn", "Léman", "Ticino", "Nordwind", "Sonnenberg"];
const ORG_TYPES = ["Treuhand", "Bau", "Immobilien", "Versicherung", "Consulting", "Logistik", "Informatik", "Garage", "Praxis", "Verwaltung"];
const LEGAL = ["AG", "GmbH", "SA", "Sàrl", "SAS", "Srl", "KG", "e.V."];
const CITIES = ["Winterthur", "Thun", "Lausanne", "Lugano", "Chur", "Olten", "Aarau", "Freiburg", "Neuchâtel", "Sion", "Konstanz", "Ulm", "Annecy", "Colmar", "Bellinzona", "Baden"];
const STREETS = ["Birkenweg", "Bahnhofstrasse", "Kirchgasse", "Ahornstrasse", "Seestrasse", "Gartenweg", "Rosenstrasse", "Mühleweg", "Schulstrasse", "Feldweg"];
const RUES = ["rue des Alpes", "avenue de la Gare", "chemin des Vignes", "rue du Lac", "route de Berne", "rue du Marché"];
const JOBS = ["Primarlehrerin", "Elektriker", "Pflegefachfrau", "Buchhalter", "Schreiner", "Ingénieure", "Informatiker", "Coiffeuse", "Landwirt", "Sachbearbeiterin", "Infirmier", "Architekt"];
const RELATIONS = ["Mutter", "Vater", "Ehemann", "Ehefrau", "Tochter", "Sohn", "Bruder", "Schwester", "mère", "père", "fils", "fille"];
const ATTRIBUTES = ["verheiratet", "ledig", "geschieden", "reformiert", "katholisch", "Schweizerin", "Deutscher", "célibataire", "marié", "Ausweis B", "Ausweis C", "weiblich", "männlich"];
const MONTHS = /januar|februar|märz|april|mai|juni|juli|august|september|oktober|november|dezember|janvier|février|mars|avril|mai|juin|juillet|août|septembre|octobre|novembre|décembre/i;

const pick = (list) => list[Math.floor(Math.random() * list.length)];
const digit = () => String(Math.floor(Math.random() * 10));
const between = (a, b) => a + Math.floor(Math.random() * (b - a + 1));
const ascii = (s) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^a-z]/g, "");

// The same shape with other characters: digits become random digits, letters
// random letters of the same case; spaces and punctuation stay. `keep` leading
// characters stay as they are (a country code).
function scramble(s, keep = 0, hex = false) {
  const lower = hex ? "0123456789abcdef" : "abcdefghijklmnopqrstuvwxyz";
  return [...s].map((c, i) => {
    if (i < keep) return c;
    if (/[0-9]/.test(c)) return hex ? pick([...lower]) : digit();
    if (/[a-z]/.test(c)) return pick([...lower]);
    if (/[A-Z]/.test(c)) return pick([...lower]).toUpperCase();
    return c;
  }).join("");
}

function fake(kind, original) {
  const words = original.trim().split(/\s+/).filter(Boolean);
  switch (kind) {
    case "person":
      return words.length > 1 ? `${pick(FIRST)} ${pick(LAST)}` : pick(LAST);
    case "org": {
      const legal = LEGAL.find((l) => original.endsWith(` ${l}`));
      return `${pick(ORG_WORDS)} ${pick(ORG_TYPES)}${legal ? ` ${legal}` : ""}`;
    }
    case "location":
      return pick(CITIES);
    case "address": {
      if (/^\d{4,5}$/.test(original.trim())) return scramble(original.trim(), 0).replace(/^0/, "1");
      const postcode = original.match(/\b\d{4,5}\b(?=\s+\p{L})/u);
      const plz = postcode ? `${between(1, 9)}${Array.from({ length: postcode[0].length - 1 }, digit).join("")} ${pick(CITIES)}` : "";
      const startsWithPostcode = postcode && postcode.index === original.search(/\S/);
      if (startsWithPostcode) return plz;
      const street = /^\d/.test(original.trim()) ? `${between(1, 99)} ${pick(RUES)}` : `${pick(STREETS)} ${between(1, 99)}`;
      return plz ? `${street}, ${plz}` : street;
    }
    case "email":
      return `${ascii(pick(FIRST))}.${ascii(pick(LAST))}@example.${pick(["ch", "de", "fr"])}`;
    case "url":
      return `https://www.example.${pick(["ch", "de", "fr"])}/${ascii(pick(LAST))}`;
    case "phone": {
      const prefix = original.match(/^\s*(\+\d{2}|0)/)?.[0].length ?? 0;
      return scramble(original, prefix);
    }
    case "iban":
      return scramble(original, 2);
    case "mac":
      return scramble(original.toLowerCase(), 0, true);
    case "ip":
      return original.includes(":")
        ? scramble(original.toLowerCase(), 0, true)
        : original.replace(/\d+/g, () => String(between(1, 254)));
    case "date":
      return fakeDate(original);
    case "amount":
      return original.replace(/\d/g, digit).replace(/(^|[^\d])0(?=\d)/, `$1${between(1, 9)}`);
    case "job":
      return pick(JOBS);
    case "relation":
      return pick(RELATIONS);
    case "attribute":
      return pick(ATTRIBUTES);
    default: // id, card and anything else: the same shape, other characters
      return original ? scramble(original) : `${pick(LAST)}`;
  }
}

// A date in the same form: day, month and year replaced, month names kept.
function fakeDate(original) {
  const numbers = [...original.matchAll(/\d+/g)];
  let i = 0;
  const named = MONTHS.test(original);
  return original.replace(/\d+/g, (n) => {
    const position = i++;
    const pad = (v) => String(v).padStart(n.length, "0");
    if (n.length === 4) return String(between(1950, 2025));
    if (n.length === 2 && position === numbers.length - 1 && numbers.length === 3) return pad(between(0, 99));
    if (!named && position === 1) return pad(between(1, 12));
    return pad(between(1, 28));
  });
}

/// The examples as a JSON Lines file.
export function toJsonl(examples) {
  return examples.map((e) => JSON.stringify(e)).join("\n") + (examples.length ? "\n" : "");
}
