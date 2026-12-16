//! Named-entity recognition with a token-classification model in ONNX format
//! (exported by `scripts/export-model.sh`), run by tract so that it works in
//! the browser without a native runtime.
//!
//! The model runs on fixed windows of `WINDOW` tokens, padded, with `OVERLAP`
//! tokens of context shared between neighbouring windows.

use crate::{Kind, Span};
use anyhow::{anyhow, Context};
use regex::Regex;
use std::sync::LazyLock;
use tract_onnx::prelude::*;

/// Must match WINDOW in scripts/export_model.py: the model is exported with this fixed shape.
const WINDOW: usize = 256;
const OVERLAP: usize = 64;

#[derive(Clone, Copy)]
enum Input {
    Ids,
    Mask,
    TypeIds,
}

pub struct Ner {
    model: TypedRunnableModel<TypedModel>,
    inputs: Vec<Input>,
    tokenizer: tokenizers::Tokenizer,
    labels: Vec<String>,
    bos: u32,
    eos: u32,
    pad: u32,
}

impl Ner {
    /// `model`: the ONNX file; `tokenizer`: tokenizer.json; `config`: the
    /// model's config.json, for its `id2label` table.
    pub fn new(model: &[u8], tokenizer: &[u8], config: &[u8]) -> anyhow::Result<Self> {
        let mut tokenizer = tokenizers::Tokenizer::from_bytes(tokenizer).map_err(|e| anyhow!("tokenizer: {e}"))?;
        tokenizer.with_truncation(None).map_err(|e| anyhow!("tokenizer: {e}"))?;
        tokenizer.with_padding(None);
        // The tokens the tokenizer's own template puts around a text: <s> </s>
        // for XLM-R, [CLS] [SEP] for BERT, <bos> <eos> for mmBERT, whose
        // vocabulary also has an ordinary token named <s>.
        let around = tokenizer.encode("", true).map_err(|e| anyhow!("tokenizer: {e}"))?;
        let (bos, eos) = match around.get_ids() {
            [b, e] => (*b, *e),
            other => return Err(anyhow!("tokenizer adds {other:?} around a text, expected a start and an end token")),
        };
        let pad = ["<pad>", "[PAD]"].iter().find_map(|n| tokenizer.token_to_id(n)).unwrap_or(0);

        let config: serde_json::Value = serde_json::from_slice(config).context("config.json")?;
        let id2label = config["id2label"].as_object().context("config.json has no id2label")?;
        let mut labels = vec![String::new(); id2label.len()];
        for (id, label) in id2label {
            let i: usize = id.parse()?;
            *labels.get_mut(i).context("id2label is not dense")? = label.as_str().unwrap_or("O").to_string();
        }

        // The model's output shape names symbolic dimensions; the inputs below
        // fix them to one window.
        let mut onnx = tract_onnx::onnx().with_ignore_output_shapes(true).model_for_read(&mut &model[..])?;
        let mut inputs = Vec::new();
        for (i, outlet) in onnx.input_outlets()?.to_vec().iter().enumerate() {
            let name = &onnx.node(outlet.node).name;
            inputs.push(match name.as_str() {
                "input_ids" => Input::Ids,
                "attention_mask" => Input::Mask,
                "token_type_ids" => Input::TypeIds,
                other => return Err(anyhow!("unexpected model input {other:?}")),
            });
            onnx = onnx.with_input_fact(i, InferenceFact::dt_shape(i64::datum_type(), tvec!(1, WINDOW)))?;
        }
        let model = onnx.into_optimized()?.into_runnable()?;
        Ok(Ner { model, inputs, tokenizer, labels, bos, eos, pad })
    }

    pub fn detect(&self, text: &str) -> anyhow::Result<Vec<Span>> {
        let enc = self.tokenizer.encode(text, false).map_err(|e| anyhow!("tokenize: {e}"))?;
        let ids = enc.get_ids();
        let offsets = enc.get_offsets();
        let word_ids = enc.get_word_ids();
        let n = ids.len();

        // One label per token, each taken from the window where the token is
        // furthest from the edge.
        let mut token_labels = vec![0usize; n];
        let content = WINDOW - 2;
        let stride = content - OVERLAP;
        let mut w = 0;
        while w < n {
            let len = content.min(n - w);
            let last = w + len >= n;
            let logits = self.run(&ids[w..w + len])?;
            let lo = if w == 0 { 0 } else { OVERLAP / 2 };
            let hi = if last { len } else { len - OVERLAP / 2 };
            for t in lo..hi {
                let row = logits.slice(tract_ndarray::s![0, t + 1, ..]);
                let best = row
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                token_labels[w + t] = best;
            }
            if last {
                break;
            }
            w += stride;
        }

        // Words: the label of a word is the label of its first token that is
        // not just the word's leading space. (mmBERT splits "▁756" into "▁" "7"
        // "5" "6" and labels the "▁" O.)
        let mut words: Vec<(usize, usize, &str)> = Vec::new();
        let mut labelled = false;
        let mut prev_word = None;
        for t in 0..n {
            let (s, e) = offsets[t];
            let label = &self.labels[token_labels[t]];
            let blank = text.get(s..e).is_none_or(|t| t.trim().is_empty());
            match (word_ids[t], prev_word) {
                (Some(wid), Some(p)) if Some(wid) == p => {
                    let w = words.last_mut().unwrap();
                    w.1 = e;
                    if !labelled && !blank {
                        w.2 = label;
                        labelled = true;
                    }
                }
                _ => {
                    words.push((s, e, label));
                    labelled = !blank;
                }
            }
            prev_word = Some(word_ids[t]);
        }

        // BIO tags to spans.
        let mut spans: Vec<Span> = Vec::new();
        let mut open = false;
        for (s, e, label) in words {
            let (prefix, tag) = label.split_once('-').unwrap_or(("O", ""));
            let kind = kind_of(tag);
            match kind {
                Some(k) if open && prefix == "I" && spans.last().unwrap().kind == k => spans.last_mut().unwrap().end = e,
                Some(k) => {
                    spans.push(Span { start: s, end: e, kind: k });
                    open = true;
                }
                None => open = false,
            }
        }
        Ok(tidy(text, spans))
    }

    fn run(&self, ids: &[u32]) -> anyhow::Result<tract_ndarray::ArrayD<f32>> {
        let mut padded = vec![self.pad as i64; WINDOW];
        let mut mask = vec![0i64; WINDOW];
        padded[0] = self.bos as i64;
        for (i, id) in ids.iter().enumerate() {
            padded[i + 1] = *id as i64;
        }
        padded[ids.len() + 1] = self.eos as i64;
        mask[..ids.len() + 2].fill(1);
        let tensor = |v: Vec<i64>| -> anyhow::Result<TValue> {
            Ok(tract_ndarray::Array2::from_shape_vec((1, WINDOW), v)?.into_tensor().into())
        };
        let inputs: TVec<TValue> = self
            .inputs
            .iter()
            .map(|i| match i {
                Input::Ids => tensor(padded.clone()),
                Input::Mask => tensor(mask.clone()),
                Input::TypeIds => tensor(vec![0; WINDOW]),
            })
            .collect::<anyhow::Result<_>>()?;
        let out = self.model.run(inputs)?;
        Ok(out[0].to_array_view::<f32>()?.to_owned())
    }
}

/// The kind of a model's entity tag. PER, ORG and LOC are the tags of the
/// common NER models (Davlan/xlm-roberta-base-ner-hrl); the others are
/// MASCHERA's 47 tags (semprerudi/maschera-ch-v71f, `packs/ch/taxonomy.yaml`
/// in github.com/semprerudi/maschera).
fn kind_of(tag: &str) -> Option<Kind> {
    Some(match tag {
        "PER" | "FULLNAME" | "GIVENNAME" => Kind::Person,
        "ORG" | "HEALTHCARE_ORG" => Kind::Org,
        "LOC" | "CITY" | "COUNTRY" | "PLACE_OF_ORIGIN" => Kind::Location,
        "STREET" | "BUILDINGNUM" | "ZIPCODE" => Kind::Address,
        "EMAIL" => Kind::Email,
        "PHONE" => Kind::Phone,
        "IBAN" => Kind::Iban,
        "CREDITCARD" => Kind::Card,
        "URL" => Kind::Url,
        "IPADDRESS" => Kind::Ip,
        "DATE" | "TIME" => Kind::Date,
        "AMOUNT" => Kind::Amount,
        "JOBTITLE" => Kind::Job,
        "FAMILYROLE" => Kind::Relation,
        "AHVN13" | "UID" | "QR_REFERENCE" | "GLN" | "EGID" | "EWID" | "MUNICIPALITY_ID" | "INSURANCE_CARD"
        | "PLATE" | "IDDOC" | "ZSR_RCC" | "PATIENT_ID" | "CASE_ID" | "PARCEL" | "SOCIAL_INSURANCE"
        | "INSURANCE_POLICY" | "USERNAME" => Kind::Id,
        "AGE" | "SEX" | "MARITALSTATUS" | "RELIGION" | "NATIONALITY" | "RESIDENCE_STATUS" | "PERMIT_TYPE"
        | "VOTING_RIGHTS" => Kind::Attribute,
        // CANTON is tag_only in MASCHERA: it gives context and identifies no one.
        _ => return None,
    })
}

/// "Beispiel GmbH in München": a place at the end of an organization.
static ORG_PLACE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s(?:in|à|a)\s+(\p{Lu}[\p{L}'’-]*(?:\s\p{Lu}[\p{L}'’-]*)?)$").unwrap());

static ADDRESS_GAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\s,]*$").unwrap());

static ELISION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?i:d|l|qu)['’]").unwrap());
static TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\p{L}|M|Mme|Mlle|Me|Dr|Prof|Herr|Frau|Madame|Monsieur|Maître)$").unwrap());
static LEADING_TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:Herrn?|Frau|Dr\.|Prof\.|M\.|Mme|Mlle|Me|Monsieur|Madame|Maître)\s+)+").unwrap()
});
static NAME_GAP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:(?i:de|du|des|le|la|von|van|der|den|zu|zur|d'|d’)\s*)*$").unwrap());

/// Trims punctuation, titles ("Herrn Becker" → "Becker") and French
/// elisions ("d'Orléans" → "Orléans"), and
/// joins names the model split at a particle ("Jean" "de" "La Fontaine") and
/// the parts of an address ("Lindenstrasse" "12" "3011"), and splits a place
/// off the end of an organization ("Beispiel GmbH in München": MASCHERA's
/// model takes it as one organization).
fn tidy(text: &str, spans: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for mut s in spans {
        let t = &text[s.start..s.end];
        let trimmed = t.trim_start_matches(|c: char| !c.is_alphanumeric());
        s.start += t.len() - trimmed.len();
        if s.kind == Kind::Person {
            if let Some(m) = LEADING_TITLE.find(&text[s.start..s.end]) {
                if m.end() < s.end - s.start {
                    s.start += m.end();
                }
            }
        }
        if let Some(m) = ELISION.find(&text[s.start..s.end]) {
            if m.end() < s.end - s.start {
                s.start += m.end();
            }
        }
        let t = &text[s.start..s.end];
        s.end -= t.len() - t.trim_end_matches(|c: char| !c.is_alphanumeric()).len();
        if s.start >= s.end || (s.kind == Kind::Person && TITLE.is_match(&text[s.start..s.end])) {
            continue;
        }
        if s.kind == Kind::Org {
            if let Some(c) = ORG_PLACE.captures(&text[s.start..s.end]) {
                let (m, place) = (c.get(0).unwrap(), c.get(1).unwrap());
                out.push(Span { start: s.start, end: s.start + m.start(), kind: Kind::Org });
                out.push(Span { start: s.start + place.start(), end: s.start + place.end(), kind: Kind::Location });
                continue;
            }
        }
        if let Some(prev) = out.last_mut() {
            if prev.kind == Kind::Person && s.kind == Kind::Person && NAME_GAP.is_match(&text[prev.end..s.start]) {
                prev.end = s.end;
                continue;
            }
            if prev.kind == Kind::Address && s.kind == Kind::Address && ADDRESS_GAP.is_match(&text[prev.end..s.start]) {
                prev.end = s.end;
                continue;
            }
        }
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(kind_of("PER"), Some(Kind::Person));
        assert_eq!(kind_of("GIVENNAME"), Some(Kind::Person));
        assert_eq!(kind_of("AHVN13"), Some(Kind::Id));
        assert_eq!(kind_of("FAMILYROLE"), Some(Kind::Relation));
        assert_eq!(kind_of("CANTON"), None);
    }

    #[test]
    fn tidy_joins_particles_and_strips_elision() {
        let text = "Jean de La Fontaine, né d'Orléans. Herrn Becker, Beispiel GmbH in München, Lindenstrasse 12, 3011";
        let at = |v: &str, kind| {
            let start = text.find(v).unwrap();
            Span { start, end: start + v.len(), kind }
        };
        let spans = vec![
            at("Jean", Kind::Person),
            at("de La Fontaine", Kind::Person),
            at("d'Orléans.", Kind::Location),
            at("Herrn Becker,", Kind::Person),
            at("Beispiel GmbH in München,", Kind::Org),
            at("Lindenstrasse", Kind::Address),
            at("12,", Kind::Address),
            at("3011", Kind::Address),
        ];
        let out = tidy(text, spans);
        let got: Vec<(&str, Kind)> = out.iter().map(|s| (&text[s.start..s.end], s.kind)).collect();
        assert_eq!(
            got,
            [
                ("Jean de La Fontaine", Kind::Person),
                ("Orléans", Kind::Location),
                ("Becker", Kind::Person),
                ("Beispiel GmbH", Kind::Org),
                ("München", Kind::Location),
                ("Lindenstrasse 12, 3011", Kind::Address),
            ]
        );
    }

    /// With the model from scripts/export-model.sh: `cargo test-native --release -- --ignored --nocapture`
    /// (another model directory: NER_MODELS=dir)
    #[test]
    #[ignore]
    fn model() {
        let models = std::env::var("NER_MODELS").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../models").into());
        let onnx = std::env::var("NER_ONNX").unwrap_or(format!("{models}/ner.onnx"));
        let read = |f: &str| std::fs::read(format!("{models}/{f}")).expect("no model in models/");
        let t = std::time::Instant::now();
        let ner = Ner::new(&std::fs::read(&onnx).unwrap(), &read("tokenizer.json"), &read("config.json")).unwrap();
        eprintln!("{onnx} loaded in {:?}", t.elapsed());
        let text = "Ihr Ansprechpartner ist Thomas Becker von der Beispiel GmbH in München. \
                    M. Jean-Pierre de La Fontaine habite à Lyon. "
            .repeat(20);
        let t = std::time::Instant::now();
        let spans = ner.detect(&text).unwrap();
        let tokens = ner.tokenizer.encode(text.as_str(), false).unwrap().len();
        let windows = (tokens.saturating_sub(OVERLAP)).div_ceil(WINDOW - 2 - OVERLAP);
        eprintln!("{} spans, {tokens} tokens, {windows} windows, {:?}", spans.len(), t.elapsed());
        let found: Vec<&str> = spans.iter().map(|s| &text[s.start..s.end]).collect();
        for name in ["Thomas Becker", "München", "Jean-Pierre de La Fontaine", "Lyon"] {
            assert!(found.contains(&name), "{name} not in {found:?}");
        }
        assert!(!found.contains(&"M"), "title found as a name");
    }
}
