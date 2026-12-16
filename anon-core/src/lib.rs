//! Finds personal data in German, French and Swiss text and replaces it with
//! consistent placeholders such as `[PERSON_1]`.
//!
//! Three detectors run over the text, in order of precedence:
//! 1. user terms (anything the reviewer adds by hand),
//! 2. rules for structured data (e-mail, phone, IBAN, national IDs, dates, street addresses),
//! 3. an optional NER model (feature `ner`), by default MASCHERA's, for names,
//!    organizations, places and the other personal data it is trained on,
//!    then everything it found once, wherever else it occurs ([`propagate`]).
//!
//! Text read from an image goes through [`Anonymizer::anonymize_words`], which
//! says which words to black out.
//!
//! A [`Session`] holds the placeholder table for one document, so that the same
//! person gets the same placeholder everywhere in it.

pub mod docx;
#[cfg(feature = "ner")]
pub mod ner;
pub mod rules;
mod tlds;

use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Person,
    Org,
    Location,
    Address,
    Email,
    Phone,
    Iban,
    Id,
    Date,
    Url,
    Ip,
    Mac,
    Card,
    Amount,
    Job,
    Relation,
    Attribute,
    Term,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Person => "PERSON",
            Kind::Org => "ORG",
            Kind::Location => "LOCATION",
            Kind::Address => "ADDRESS",
            Kind::Email => "EMAIL",
            Kind::Phone => "PHONE",
            Kind::Iban => "IBAN",
            Kind::Id => "ID",
            Kind::Date => "DATE",
            Kind::Url => "URL",
            Kind::Ip => "IP",
            Kind::Mac => "MAC",
            Kind::Card => "CARD",
            Kind::Amount => "AMOUNT",
            Kind::Job => "JOB",
            Kind::Relation => "RELATION",
            Kind::Attribute => "ATTRIBUTE",
            Kind::Term => "REDACTED",
        }
    }
}

/// A detected span, as byte offsets into the text it was found in.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

/// An entity that was replaced, as reported to the reviewer.
#[derive(Clone, Debug, Serialize)]
pub struct Entity {
    pub kind: Kind,
    pub text: String,
    pub replacement: String,
}

/// A replacement to apply to a text: `text[start..end]` becomes `replacement`.
#[derive(Clone, Debug)]
pub struct Replacement {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

/// The result of [`Anonymizer::anonymize_words`]: the anonymized text and, per
/// line and word, the placeholder that replaces the word, if any.
#[derive(Clone, Debug, Serialize)]
pub struct Words {
    pub text: String,
    pub words: Vec<Vec<Option<String>>>,
}

/// What the reviewer decided: texts to leave alone and extra terms to remove.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub keep: Vec<String>,
    pub terms: Vec<String>,
}

/// Placeholder table and findings for one document.
#[derive(Default)]
pub struct Session {
    placeholders: HashMap<(Kind, String), String>,
    counters: HashMap<Kind, usize>,
    keep: HashSet<String>,
    pub entities: Vec<Entity>,
}

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

impl Session {
    pub fn new(options: &Options) -> Self {
        Session {
            keep: options.keep.iter().map(|k| normalize(k)).collect(),
            ..Default::default()
        }
    }

    pub fn is_kept(&self, text: &str) -> bool {
        self.keep.contains(&normalize(text))
    }

    /// The placeholder for `text`, the same one each time the text comes up.
    /// For people, a German genitive `-s` maps to the same placeholder
    /// ("Müllers" and "Müller").
    pub fn placeholder(&mut self, kind: Kind, text: &str) -> String {
        let key = normalize(text);
        let mut candidates = vec![key.clone()];
        if kind == Kind::Person {
            if let Some(stem) = key.strip_suffix('s') {
                candidates.push(stem.to_string());
            } else {
                candidates.push(format!("{key}s"));
            }
        }
        let mut found = candidates
            .iter()
            .find_map(|k| self.placeholders.get(&(kind, k.clone())).cloned());
        if kind == Kind::Person && found.is_none() {
            found = self.same_surname(&candidates);
        }
        let placeholder = found.unwrap_or_else(|| {
            let n = self.counters.entry(kind).or_insert(0);
            *n += 1;
            format!("[{}_{}]", kind.label(), n)
        });
        if !self.placeholders.contains_key(&(kind, key.clone())) {
            self.placeholders.insert((kind, key), placeholder.clone());
            self.entities.push(Entity {
                kind,
                text: text.to_string(),
                replacement: placeholder.clone(),
            });
        }
        placeholder
    }
}

impl Session {
    /// "Becker" after "Thomas Becker" (or the other way round) is the same
    /// person, if exactly one known person has that surname.
    fn same_surname(&self, candidates: &[String]) -> Option<String> {
        let last = |k: &str| k.rsplit(' ').next().unwrap_or(k).to_string();
        let mut matches = self.placeholders.iter().filter(|((k, known), _)| {
            *k == Kind::Person
                && candidates.iter().any(|c| {
                    c.len() >= 3
                        && c != known
                        && ((!c.contains(' ') && last(known) == *c) || (!known.contains(' ') && last(c) == *known))
                })
        });
        let first = matches.next()?.1.clone();
        matches.all(|(_, p)| *p == first).then_some(first)
    }
}

/// The detectors. Construct once and reuse: loading the NER model is slow.
pub struct Anonymizer {
    #[cfg(feature = "ner")]
    ner: Option<ner::Ner>,
}

impl Default for Anonymizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Anonymizer {
    /// Rules only, without a model.
    pub fn new() -> Self {
        Anonymizer {
            #[cfg(feature = "ner")]
            ner: None,
        }
    }

    #[cfg(feature = "ner")]
    pub fn with_ner(ner: ner::Ner) -> Self {
        Anonymizer { ner: Some(ner) }
    }

    pub fn has_model(&self) -> bool {
        #[cfg(feature = "ner")]
        return self.ner.is_some();
        #[cfg(not(feature = "ner"))]
        false
    }

    /// The non-overlapping spans to replace in `text`, sorted by position.
    pub fn detect(&self, text: &str, options: &Options) -> anyhow::Result<Vec<Span>> {
        let mut layers = vec![rules::terms(text, &options.terms), rules::detect(text)];
        #[cfg(feature = "ner")]
        if let Some(ner) = &self.ner {
            let found = ner.detect(text)?;
            let more = propagate(text, &found);
            layers.push(found);
            layers.push(more);
        }
        Ok(merge_layers(layers))
    }

    /// The replacements for `text`, with placeholders from `session`.
    pub fn replacements(
        &self,
        text: &str,
        options: &Options,
        session: &mut Session,
    ) -> anyhow::Result<Vec<Replacement>> {
        Ok(self.replacements_many(&[text], options, session)?.remove(0))
    }

    /// The replacements for several texts, such as the paragraphs of a
    /// document. They are joined for detection, so the model runs on full
    /// windows instead of once per paragraph; a span that crosses from one
    /// text into the next is cut at the boundary.
    pub fn replacements_many(
        &self,
        texts: &[&str],
        options: &Options,
        session: &mut Session,
    ) -> anyhow::Result<Vec<Vec<Replacement>>> {
        let mut joined = String::new();
        let mut starts = Vec::with_capacity(texts.len());
        for t in texts {
            starts.push(joined.len());
            joined.push_str(t);
            joined.push_str("\n\n");
        }
        let mut out = vec![Vec::new(); texts.len()];
        for s in self.detect(&joined, options)? {
            let first = starts.partition_point(|&a| a <= s.start).saturating_sub(1);
            for i in first..texts.len() {
                let (a, b) = (starts[i], starts[i] + texts[i].len());
                if a >= s.end {
                    break;
                }
                let (s0, s1) = (s.start.max(a), s.end.min(b));
                let piece = &joined[s0..s1];
                if piece.trim().is_empty() || session.is_kept(piece) {
                    continue;
                }
                out[i].push(Replacement {
                    replacement: session.placeholder(s.kind, piece),
                    start: s0 - a,
                    end: s1 - a,
                });
            }
        }
        Ok(out)
    }

    /// For text read from an image: `lines` are its lines of words, as OCR
    /// found them, and `paragraph_starts[i]` says whether line i starts a
    /// paragraph. Words are joined with spaces, the lines of a paragraph too,
    /// since its text wraps there (an IBAN may go over two lines), and
    /// paragraphs with a line break. Returns the anonymized text and, for each
    /// word, the placeholder of the span that covers any of it.
    pub fn anonymize_words(
        &self,
        lines: &[Vec<String>],
        paragraph_starts: &[bool],
        options: &Options,
        session: &mut Session,
    ) -> anyhow::Result<Words> {
        let mut text = String::new();
        let mut ranges = Vec::with_capacity(lines.len());
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                text.push(if paragraph_starts.get(i).copied().unwrap_or(true) { '\n' } else { ' ' });
            }
            let mut r = Vec::with_capacity(line.len());
            for (i, word) in line.iter().enumerate() {
                if i > 0 {
                    text.push(' ');
                }
                let start = text.len();
                text.push_str(word);
                r.push((start, text.len()));
            }
            ranges.push(r);
        }
        let reps = self.replacements(&text, options, session)?;
        let words = ranges
            .iter()
            .map(|line| {
                line.iter()
                    .map(|&(s, e)| reps.iter().find(|r| r.start < e && s < r.end).map(|r| r.replacement.clone()))
                    .collect()
            })
            .collect();
        Ok(Words { text: apply(&text, &reps), words })
    }

    /// Anonymizes a plain text.
    pub fn anonymize_text(
        &self,
        text: &str,
        options: &Options,
        session: &mut Session,
    ) -> anyhow::Result<String> {
        let reps = self.replacements(text, options, session)?;
        Ok(apply(text, &reps))
    }
}

/// Document propagation, as in MASCHERA: a name, organization or place the
/// model found once is replaced wherever else it comes up in the text, where
/// the model may have missed it, and so is the surname of a person ("Meier"
/// after "Anna Meier"). Values shorter than three letters are left alone.
pub fn propagate(text: &str, found: &[Span]) -> Vec<Span> {
    let mut values: Vec<(&str, Kind)> = Vec::new();
    for s in found {
        if !matches!(s.kind, Kind::Person | Kind::Org | Kind::Location) {
            continue;
        }
        let v = &text[s.start..s.end];
        values.push((v, s.kind));
        if s.kind == Kind::Person {
            if let Some((_, last)) = v.rsplit_once(char::is_whitespace) {
                values.push((last, s.kind));
            }
        }
    }
    values.retain(|(v, _)| v.chars().filter(|c| c.is_alphabetic()).count() >= 3);
    // Longest first, so that the alternation prefers "Anna Meier" to "Meier".
    values.sort_by_key(|(v, _)| std::cmp::Reverse(v.len()));
    values.dedup_by_key(|(v, _)| *v);
    if values.is_empty() {
        return Vec::new();
    }
    let alternation: Vec<String> = values.iter().map(|(v, _)| regex::escape(v)).collect();
    let re = regex::Regex::new(&format!(r"\b(?:{})\b", alternation.join("|"))).expect("escaped values");
    let kinds: HashMap<&str, Kind> = values.iter().rev().cloned().collect();
    re.find_iter(text)
        .map(|m| Span { start: m.start(), end: m.end(), kind: kinds[m.as_str()] })
        .collect()
}

/// Keeps spans from earlier layers; a later span is dropped if it overlaps one already kept.
fn merge_layers(layers: Vec<Vec<Span>>) -> Vec<Span> {
    let mut kept: Vec<Span> = Vec::new();
    for mut layer in layers {
        layer.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
        for s in layer {
            if s.start < s.end && !kept.iter().any(|k| s.start < k.end && k.start < s.end) {
                kept.push(s);
            }
        }
    }
    kept.sort_by_key(|s| s.start);
    kept
}

/// Applies sorted, non-overlapping replacements.
pub fn apply(text: &str, reps: &[Replacement]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for r in reps {
        out.push_str(&text[pos..r.start]);
        out.push_str(&r.replacement);
        pos = r.end;
    }
    out.push_str(&text[pos..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_from_an_image() {
        let lines: Vec<Vec<String>> = [
            vec!["E-Mail:", "anna.mueller@example.de,", "Tel."],
            vec!["IBAN", "DE89", "3704", "0044"],
            vec!["0532", "0130", "00", "bei", "der", "Bank."],
            vec!["Freundliche", "Grüsse"],
        ]
        .iter()
        .map(|l| l.iter().map(|w| w.to_string()).collect())
        .collect();
        let options = Options::default();
        let mut session = Session::new(&options);
        let r = Anonymizer::new().anonymize_words(&lines, &[true, true, false, true], &options, &mut session).unwrap();
        let email = Some("[EMAIL_1]".to_string());
        let iban = Some("[IBAN_1]".to_string());
        assert_eq!(r.words[0], [None, email, None]);
        assert_eq!(r.words[1][0], None);
        assert!(r.words[1][1..].iter().all(|w| *w == iban));
        assert_eq!(r.words[2], [iban.clone(), iban.clone(), iban, None, None, None]);
        assert_eq!(r.words[3], [None, None]);
        assert_eq!(r.text, "E-Mail: [EMAIL_1], Tel.\nIBAN [IBAN_1] bei der Bank.\nFreundliche Grüsse");
    }

    #[test]
    fn propagation() {
        let text = "Anna Meier, Beispiel AG, Bern. Später: Meier, Bern, Beispiel AG, Bernhard, Annabelle.";
        let span = |v: &str, kind| {
            let start = text.find(v).unwrap();
            Span { start, end: start + v.len(), kind }
        };
        let found = [span("Anna Meier", Kind::Person), span("Beispiel AG", Kind::Org), span("Bern", Kind::Location)];
        let got: Vec<(&str, Kind)> = merge_layers(vec![found.to_vec(), propagate(text, &found)])
            .iter()
            .map(|s| (&text[s.start..s.end], s.kind))
            .collect();
        assert_eq!(
            got,
            [
                ("Anna Meier", Kind::Person),
                ("Beispiel AG", Kind::Org),
                ("Bern", Kind::Location),
                ("Meier", Kind::Person),
                ("Bern", Kind::Location),
                ("Beispiel AG", Kind::Org),
            ]
        );
    }

    #[test]
    fn same_text_same_placeholder() {
        let mut s = Session::new(&Options::default());
        assert_eq!(s.placeholder(Kind::Person, "Anna Müller"), "[PERSON_1]");
        assert_eq!(s.placeholder(Kind::Person, "Jean Dupont"), "[PERSON_2]");
        assert_eq!(s.placeholder(Kind::Person, "anna  müller"), "[PERSON_1]");
        assert_eq!(s.placeholder(Kind::Person, "Anna Müllers"), "[PERSON_1]");
        assert_eq!(s.placeholder(Kind::Email, "a@b.de"), "[EMAIL_1]");
        assert_eq!(s.placeholder(Kind::Person, "Müller"), "[PERSON_1]");
        assert_eq!(s.placeholder(Kind::Person, "Dupont"), "[PERSON_2]");
        assert_eq!(s.placeholder(Kind::Person, "Martin"), "[PERSON_3]");
        assert_eq!(s.placeholder(Kind::Person, "Claire Martin"), "[PERSON_3]");
        // Each spelling is listed once for the reviewer.
        assert_eq!(s.entities.len(), 8);
    }

    #[test]
    fn keep_and_terms() {
        let a = Anonymizer::new();
        let opts = Options {
            keep: vec!["info@firma.de".into()],
            terms: vec!["Projekt Adler".into()],
        };
        let mut s = Session::new(&opts);
        let out = a
            .anonymize_text("Mail an info@firma.de und anna@example.org zum projekt adler.", &opts, &mut s)
            .unwrap();
        assert_eq!(out, "Mail an info@firma.de und [EMAIL_1] zum [REDACTED_1].");
    }
}
