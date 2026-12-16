//! Rules for structured personal data in German and French documents.
//!
//! Most rules are ported from the predefined recognizers of Microsoft
//! Presidio (presidio-analyzer 2.2.366, MIT License, see
//! THIRD_PARTY_NOTICES.md): the German ones (Steuer-ID, Steuernummer,
//! USt-IdNr., Rentenversicherungsnummer, Krankenversichertennummer,
//! Personalausweis, Reisepass, Führerschein, LANR, BSNR, Handelsregister,
//! KFZ-Kennzeichen, PLZ) and the generic ones (e-mail, IBAN with its
//! per-country formats, credit card, IP and MAC address, URL, dates).
//! Presidio has no French recognizers, and its phone recognizer is the
//! `phonenumbers` library; the rules for those, for Swiss AHV numbers, for
//! street addresses and for dates with German and French month names are our own.
//!
//! As in Presidio, each rule has a base score, an optional validation
//! (usually a checksum) and context words:
//! - validation says yes: the match is taken, whatever the score;
//! - validation says no: the match is dropped;
//! - no verdict: the match is taken if its score is at least [`THRESHOLD`],
//!   or if one of the rule's context words is among the five words before it.
//!   This is the effect of Presidio's context enhancer, which lifts a match
//!   with context to at least 0.4.
//!
//! Differences from Presidio: Rust's regex crate has no look-around, so
//! look-around is done by guard functions; letter-based IDs are matched
//! case-sensitively (Presidio ignores case); the Steuer-ID and the
//! Rentenversicherungsnummer may contain spaces; URLs must end at a word
//! boundary after the top-level domain and do not take punctuation at
//! their end; context words are compared with
//! words, not lemmas; date context words include German and French ones.

use crate::tlds::TLDS;
use crate::{Kind, Span};
use regex::Regex;
use std::sync::LazyLock;

/// Matches scoring below this need a context word, as in Presidio.
pub const THRESHOLD: f32 = 0.4;
/// How many words before a match are searched for context words (Presidio's default).
const CONTEXT_WORDS: usize = 5;

type Validate = fn(&str) -> Option<bool>;
/// Look-around: the text, and the start and end of the match.
type Guard = fn(&str, usize, usize) -> bool;

struct Rule {
    kind: Kind,
    score: f32,
    re: Regex,
    /// The match is capture group 1: the pattern consumes a look-ahead after it.
    group: bool,
    validate: Option<Validate>,
    guard: Option<Guard>,
    context: &'static [&'static str],
}

fn rule(kind: Kind, score: f32, pattern: &str) -> Rule {
    Rule {
        kind,
        score,
        re: Regex::new(pattern).unwrap_or_else(|e| panic!("bad pattern {pattern}: {e}")),
        group: false,
        validate: None,
        guard: None,
        context: &[],
    }
}

impl Rule {
    fn validate(mut self, f: Validate) -> Self {
        self.validate = Some(f);
        self
    }
    fn guard(mut self, f: Guard) -> Self {
        self.guard = Some(f);
        self
    }
    fn group(mut self) -> Self {
        self.group = true;
        self
    }
    fn context(mut self, words: &'static [&'static str]) -> Self {
        self.context = words;
        self
    }
}

// Context words, from Presidio unless marked otherwise.
const CTX_BSNR: &[&str] = &[
    "betriebsstättennummer", "betriebsstätten-nummer", "bsnr", "betriebsstätte", "praxisnummer", "arztpraxis",
    "praxis", "kassenärztliche vereinigung", "kv-nummer", "kv nummer", "praxisadresse", "praxisstandort",
    "nebenbetriebsstätte", "hauptbetriebsstätte", "behandlungsort", "vertragsarztpraxis",
];
const CTX_FUEHRERSCHEIN: &[&str] = &[
    "führerscheinnummer", "führerschein", "fahrerlaubnis", "fahrerlaubnisnummer", "fahrerlaubnisklasse",
    "führerscheininhaber", "fev", "kba", "kraftfahrt-bundesamt", "driving licence", "driving license",
    "driver's license", "licence number", "license number", "dokument nr", "dokument-nr", "feld 5",
];
const CTX_KFZ: &[&str] = &[
    "kennzeichen", "kfz-kennzeichen", "kraftfahrzeugkennzeichen", "nummernschild", "fahrzeugkennzeichen",
    "zulassung", "kfz", "fahrzeug", "auto", "pkw", "lkw", "fahrzeugschein", "fahrzeugbrief",
    "zulassungsbescheinigung", "amtliches kennzeichen",
];
const CTX_PLZ: &[&str] = &[
    "plz", "postleitzahl", "postanschrift", "adresse", "wohnort", "ort", "wohnanschrift", "lieferadresse",
    "rechnungsadresse", "straße", "strasse", "hausnummer", "postfach", "bundesland", "gemeinde", "stadt", "dorf",
];
const CTX_TAX_NUMBER: &[&str] = &[
    "steuernummer", "steuer-nr", "steuer nr", "st.-nr", "st-nr", "finanzamt", "umsatzsteuer", "einkommensteuer",
    "körperschaftsteuer", "gewerbesteuer", "steuerveranlagung", "steuerbescheid",
];
// Presidio: "date", "birthday"; the German and French words are ours.
const CTX_DATE: &[&str] = &[
    "date", "birthday", "datum", "geburtsdatum", "geboren", "geb.", "stand", "naissance", "né", "née", "le",
];

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let url = format!(r#"((www\d{{0,3}}[.])?[a-z0-9.\-]{{1,253}}[.](?:{TLDS})\b(?:/[^\s()<>"']*)?)"#);
    let octet = r"(?:25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)";
    let prefix128 = r"(?:/(?:12[0-8]|1[01]\d|[1-9]?\d))?";
    let h = "[0-9A-Fa-f]{1,4}";
    vec![
        // --- generic (Presidio) ---
        rule(
            Kind::Email,
            0.5,
            r"\b((([!#$%&'*+\-/=?^_`{|}~\w])|([!#$%&'*+\-/=?^_`{|}~\w][!#$%&'*+\-/=?^_`{|}~\.\w]{0,}[!#$%&'*+\-/=?^_`{|}~\w]))[@]\w+(?:-+\w+)*(?:\.\w+(?:-+\w+)*)+)\b",
        )
        .validate(email_valid),
        rule(
            Kind::Card,
            0.3,
            r"\b((4\d{3})|(5[0-5]\d{2})|(6\d{3})|(1\d{3})|(3\d{3}))[- ]?(\d{3,4})[- ]?(\d{3,4})[- ]?(\d{3,5})\b",
        )
        .validate(card_valid),
        // IPv4-mapped and IPv4-embedded IPv6, IPv4, IPv6.
        rule(Kind::Ip, 0.6, &format!(r"(?i)::(?:ffff(?::0{{1,4}})?:)?(?:{octet}\.){{3}}{octet}{prefix128}\b"))
            .guard(not_after_word_or_colon)
            .validate(ip_valid),
        rule(
            Kind::Ip,
            0.6,
            &format!(r"(?:(?:{h}:){{1,5}}:(?:{h}:){{0,4}}|(?:{h}:){{6}})(?:{octet}\.){{3}}{octet}{prefix128}\b"),
        )
        .guard(not_after_word_or_colon)
        .validate(ip_valid),
        rule(Kind::Ip, 0.6, &format!(r"\b{octet}\.{octet}\.{octet}\.{octet}(?:/(?:[0-2]?\d|3[0-2]))?\b"))
            .validate(ip_valid),
        rule(
            Kind::Ip,
            0.6,
            &format!(
                r"((?:(?:{h}:){{7}}{h}|(?:{h}:){{1,7}}:|:(?::{h}){{1,7}}|(?:{h}:){{1,6}}:{h}|(?:{h}:){{1,5}}(?::{h}){{1,2}}|(?:{h}:){{1,4}}(?::{h}){{1,3}}|(?:{h}:){{1,3}}(?::{h}){{1,4}}|(?:{h}:){{1,2}}(?::{h}){{1,5}}|{h}:(?::{h}){{1,6}}|:(?::{h}){{1,6}})(?:%[0-9a-zA-Z]+)?{prefix128})(?:$|[^\w:.]|\.(?:[^0-9]|$))"
            ),
        )
        // Presidio's look-ahead (?![\w:]|\.\d) is the consumed group after
        // the address: Python backtracks into a longer alternative when the
        // look-ahead fails, and this lets the regex find that one.
        .group()
        .guard(not_after_word_or_colon)
        .validate(ip_valid),
        // MAC: Presidio uses one pattern with a back-reference for the separator.
        rule(Kind::Mac, 0.6, r"\b[0-9A-Fa-f]{2}(?::[0-9A-Fa-f]{2}){5}\b").validate(mac_valid),
        rule(Kind::Mac, 0.6, r"\b[0-9A-Fa-f]{2}(?:-[0-9A-Fa-f]{2}){5}\b").validate(mac_valid),
        rule(Kind::Mac, 0.6, r"\b[0-9A-Fa-f]{4}\.[0-9A-Fa-f]{4}\.[0-9A-Fa-f]{4}\b").validate(mac_valid),
        rule(Kind::Url, 0.6, &format!(r"(?i)(?:https?://){url}")),
        rule(Kind::Url, 0.5, &format!(r"(?i){url}")),
        rule(Kind::Date, 0.8, r"\b(?:(\d{4}-(?:0[1-9]|1[0-2])-(?:0[1-9]|[12]\d|3[01])T[0-2]\d:[0-5]\d:[0-5]\d\.\d+([+-][0-2]\d:[0-5]\d|Z))|(\d{4}-(?:0[1-9]|1[0-2])-(?:0[1-9]|[12]\d|3[01])T[0-2]\d:[0-5]\d:[0-5]\d([+-][0-2]\d:[0-5]\d|Z))|(\d{4}-(?:0[1-9]|1[0-2])-(?:0[1-9]|[12]\d|3[01])T[0-2]\d:[0-5]\d([+-][0-2]\d:[0-5]\d|Z)))\b"),
        rule(Kind::Date, 0.6, r"\b(([1-9]|0[1-9]|1[0-2])/([1-9]|0[1-9]|[1-2][0-9]|3[0-1])/(\d{4}|\d{2}))\b"),
        rule(Kind::Date, 0.6, r"\b(([1-9]|0[1-9]|[1-2][0-9]|3[0-1])/([1-9]|0[1-9]|1[0-2])/(\d{4}|\d{2}))\b"),
        rule(Kind::Date, 0.6, r"\b(\d{4}/([1-9]|0[1-9]|1[0-2])/([1-9]|0[1-9]|[1-2][0-9]|3[0-1]))\b"),
        rule(Kind::Date, 0.6, r"\b(([1-9]|0[1-9]|1[0-2])-([1-9]|0[1-9]|[1-2][0-9]|3[0-1])-\d{4})\b"),
        rule(Kind::Date, 0.6, r"\b(([1-9]|0[1-9]|[1-2][0-9]|3[0-1])-([1-9]|0[1-9]|1[0-2])-\d{4})\b"),
        rule(Kind::Date, 0.6, r"\b(\d{4}-([1-9]|0[1-9]|1[0-2])-([1-9]|0[1-9]|[1-2][0-9]|3[0-1]))\b"),
        rule(Kind::Date, 0.6, r"\b(([1-9]|0[1-9]|[1-2][0-9]|3[0-1])\.([1-9]|0[1-9]|1[0-2])\.(\d{4}|\d{2}))\b"),
        rule(Kind::Date, 0.6, r"(?i)\b(([1-9]|0[1-9]|[1-2][0-9]|3[0-1])-(JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC)-(\d{4}|\d{2}))\b"),
        rule(Kind::Date, 0.6, r"(?i)\b((JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC)-(\d{4}|\d{2}))\b"),
        rule(Kind::Date, 0.6, r"(?i)\b(([1-9]|0[1-9]|[1-2][0-9]|3[0-1])-(JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC))\b"),
        rule(Kind::Date, 0.2, r"\b(([1-9]|0[1-9]|1[0-2])/\d{4})\b").context(CTX_DATE),
        rule(Kind::Date, 0.1, r"\b(([1-9]|0[1-9]|1[0-2])/\d{2})\b").context(CTX_DATE),
        // --- Germany (Presidio) ---
        // Steuer-ID; spaces allowed (ours).
        rule(Kind::Id, 0.5, r"\b[1-9]\d ?\d{3} ?\d{3} ?\d{3}\b").validate(tax_id_valid),
        // USt-IdNr.: taken with or without a valid checksum, as in Presidio.
        rule(Kind::Id, 0.5, r"\bDE\d{9}\b").validate(vat_id_valid),
        rule(Kind::Id, 0.4, r"\bDE[\s.\-]?\d{3}[\s.\-]?\d{3}[\s.\-]?\d{3}\b").validate(vat_id_valid),
        // Rentenversicherungsnummer; spaces allowed (ours).
        rule(Kind::Id, 0.3, r"\b\d{2} ?\d{6} ?[A-Z] ?\d{3}\b").validate(social_security_valid),
        rule(Kind::Id, 0.3, r"\b[A-Z]\d{9}\b").validate(health_insurance_valid),
        rule(Kind::Id, 0.4, r"\b[CFGHJKLMNPRTVWXYZ][CFGHJKLMNPRTVWXYZ0-9]{7}[0-9]\b").validate(id_card_valid),
        rule(Kind::Id, 0.5, r"\bT\d{8}\b"),
        rule(Kind::Id, 0.4, r"\b[CFGHJKLMNPRTVWXYZ][CFGHJKLMNPRTVWXYZ0-9]{7}[0-9]\b").validate(passport_valid),
        rule(Kind::Id, 0.35, r"\b[A-Z]{2}\d{8}[A-Z0-9]\b").context(CTX_FUEHRERSCHEIN),
        rule(Kind::Id, 0.3, r"\b\d{9}\b").validate(lanr_valid),
        rule(Kind::Id, 0.2, r"\b\d{9}\b").validate(bsnr_valid).context(CTX_BSNR),
        rule(Kind::Id, 0.5, r"\bHR[AB]\s*\d{1,6}\b"),
        rule(Kind::Id, 0.5, r"\b(0[1-9]|1[0-6])\d{11}\b"),
        rule(Kind::Id, 0.4, r"\b\d{3}/\d{3}/\d{5}\b"),
        rule(Kind::Id, 0.2, r"\b\d{2,3}/\d{3,4}/\d{4,5}\b").context(CTX_TAX_NUMBER),
        rule(Kind::Id, 0.3, r"[A-ZÄÖÜ]{1,3}\s[A-Z]{1,2}\s\d{1,4}[EH]?\b").guard(not_after_word_or_hyphen).context(CTX_KFZ),
        rule(Kind::Id, 0.3, r"[A-ZÄÖÜ]{1,3}-[A-Z]{1,2}-\d{1,4}[EH]?\b").guard(not_after_word_or_hyphen).context(CTX_KFZ),
        rule(Kind::Id, 0.3, r"[A-ZÄÖÜ]{1,3}-[A-Z]{1,2}\s\d{1,4}[EH]?\b").guard(not_after_word_or_hyphen).context(CTX_KFZ),
        rule(Kind::Address, 0.05, r"\b(0[1-9]\d{3}|[1-9]\d{4})\b").validate(plz_valid).context(CTX_PLZ),
        // --- ours ---
        // French NIR (numéro de sécurité sociale).
        rule(Kind::Id, 0.5, r"\b[12] ?\d{2} ?\d{2} ?(?:\d{2}|2A|2B) ?\d{3} ?\d{3} ?\d{2}\b").validate(nir_valid),
        // Swiss AHV number, EAN-13 check digit.
        rule(Kind::Id, 0.5, r"\b756\.\d{4}\.\d{4}\.\d{2}\b").validate(ean13_valid),
        // Phone: international for DE, FR, CH, BE, LU, AT; national ones need
        // 9+ digits so that dates like 01.02.2026 don't match.
        rule(Kind::Phone, 0.5, r"(?:\+|\b00)(?:49|33|41|32|352|43)[\s./-]?(?:\(0\)[\s./-]?)?\d(?:[\s./-]?\d){5,12}\b"),
        rule(Kind::Phone, 0.5, r"(?:\b|\()0\d{1,4}\)?(?:[\s./-]?\d){7,11}\b"),
        rule(Kind::Date, 0.6, r"(?i)\b(?:0?[1-9]|[12]\d|3[01])(?:er)?\.?\s+(?:januar|jänner|februar|märz|april|mai|juni|juli|august|september|oktober|november|dezember|janvier|février|fevrier|mars|avril|juin|juillet|août|aout|septembre|octobre|novembre|décembre|decembre)\s+\d{4}\b"),
    ]
});

static STREETS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        r"\b\p{Lu}[\p{L}-]*(?:straße|strasse|str\.|weg|gasse|platz|allee|ring|damm|ufer|chaussee)\s+\d+(?:\s?[a-zA-Z]\b)?",
        r"\b(?:Am|An der|Auf der|Im|In der|Zum|Zur)?\s?\p{Lu}[\p{L}-]*\s(?:Straße|Strasse|Str\.|Weg|Gasse|Platz|Allee|Ring|Damm)\s+\d+(?:\s?[a-zA-Z]\b)?",
        r"(?i:\b\d{1,4}(?:\s?(?:bis|ter))?,?\s+(?:rue|avenue|av\.|boulevard|bd|chemin|allée|allee|place|impasse|quai|route|cours))(?:\s+(?:de|du|des|la|le)|\s+(?:l'|d')|\s+(?:de\s+la|de\s+l'))?\s*\p{Lu}[\p{L}'-]*(?:\s+(?:(?:de|du|des|la|le)\s+)?\p{Lu}[\p{L}'-]*){0,3}",
    ]
    .map(|p| Regex::new(p).unwrap())
});
// Postal code and city, only directly after a street.
static POSTCODE_CITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[,\s]+(?:[A-Z]-|CH-|L-)?\d{4,5}\s+\p{Lu}[\p{L}-]+(?:\s(?:am|an der|sur|en|le|la|les)\s\p{Lu}[\p{L}-]+)?")
        .unwrap()
});
// IBAN candidates (Presidio): two to seven groups of four after the check digits.
static IBAN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Z]{2}[0-9]{2}(?:[ -]?[A-Z0-9]{4}){2,6}(?:[ -]?[A-Z0-9]{4})?(?:[ -]?[A-Z0-9]{1,3})?").unwrap()
});

pub fn detect(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    for rule in RULES.iter() {
        for caps in rule.re.captures_iter(text) {
            let Some(m) = (if rule.group { caps.get(1) } else { caps.get(0) }) else { continue };
            if rule.guard.is_some_and(|g| !g(text, m.start(), m.end())) {
                continue;
            }
            let taken = match rule.validate.and_then(|v| v(m.as_str())) {
                Some(verdict) => verdict,
                None => rule.score >= THRESHOLD || has_context(text, m.start(), rule.context),
            };
            if taken {
                let mut end = m.end();
                if rule.kind == Kind::Url {
                    // Not the full stop or comma after a URL (Presidio keeps them).
                    end = m.start() + m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?']).len();
                }
                spans.push(Span { start: m.start(), end, kind: rule.kind });
            }
        }
    }
    spans.extend(ibans(text));
    for re in STREETS.iter() {
        for m in re.find_iter(text) {
            let mut end = m.end();
            if let Some(pc) = POSTCODE_CITY.find(&text[end..]) {
                end += pc.end();
            }
            let start = m.start() + (m.as_str().len() - m.as_str().trim_start().len());
            spans.push(Span { start, end, kind: Kind::Address });
        }
    }
    spans
}

/// Whether one of `words` is among the [`CONTEXT_WORDS`] words before `start`.
/// Context words with a space in them are looked for in those words joined.
fn has_context(text: &str, start: usize, words: &[&str]) -> bool {
    if words.is_empty() {
        return false;
    }
    let mut before: Vec<String> = text[..start]
        .split_whitespace()
        .rev()
        .take(CONTEXT_WORDS)
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '.').to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    before.reverse();
    let joined = before.join(" ");
    // "Steuernummer:" and "St.-Nr." both count: compared with and without a final dot.
    words.iter().any(|w| {
        if w.contains(' ') {
            joined.contains(w)
        } else {
            before.iter().any(|b| b == w || b.trim_end_matches('.') == w.trim_end_matches('.'))
        }
    })
}

/// Every occurrence of the reviewer's terms, case-insensitive, as whole words.
pub fn terms(text: &str, terms: &[String]) -> Vec<Span> {
    let mut spans = Vec::new();
    for term in terms.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let pat = format!(
            "(?i){}{}{}",
            if word(term.chars().next()) { r"\b" } else { "" },
            regex::escape(term).replace(' ', r"\s+"),
            if word(term.chars().last()) { r"\b" } else { "" },
        );
        let Ok(re) = Regex::new(&pat) else { continue };
        spans.extend(re.find_iter(text).map(|m| Span { start: m.start(), end: m.end(), kind: Kind::Term }));
    }
    spans
}

// --- guards (look-around) ---

fn char_before(text: &str, i: usize) -> Option<char> {
    text[..i].chars().next_back()
}
fn char_after(text: &str, i: usize) -> Option<char> {
    text[i..].chars().next()
}
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
/// `(?<![\w:])`
fn not_after_word_or_colon(text: &str, start: usize, _: usize) -> bool {
    !char_before(text, start).is_some_and(|c| is_word(c) || c == ':')
}
/// `(?<![\w-])`
fn not_after_word_or_hyphen(text: &str, start: usize, _: usize) -> bool {
    !char_before(text, start).is_some_and(|c| is_word(c) || c == '-')
}
// --- validation: Some(true) takes, Some(false) drops, None decides by score and context ---

fn digits(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}

/// Presidio asks tldextract for a known domain; here the last label must be
/// letters, at least two.
fn email_valid(s: &str) -> Option<bool> {
    let tld = s.rsplit('.').next().unwrap_or("");
    Some(tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic))
}

fn luhn(d: &[u32]) -> bool {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| if i % 2 == 1 { (x * 2) / 10 + (x * 2) % 10 } else { x })
        .sum();
    sum % 10 == 0
}

/// Luhn; not a 13-digit number starting with 1 (Presidio's look-ahead).
fn card_valid(s: &str) -> Option<bool> {
    let d = digits(s);
    Some(!(d.len() == 13 && d[0] == 1) && luhn(&d))
}

/// Presidio drops what Python's `ipaddress` does not parse.
fn ip_valid(s: &str) -> Option<bool> {
    let addr = s.split('/').next().unwrap_or(s);
    let addr = addr.split('%').next().unwrap_or(addr);
    addr.parse::<std::net::IpAddr>().is_err().then_some(false)
}

fn mac_valid(s: &str) -> Option<bool> {
    let hex = s.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_uppercase();
    (hex.len() != 12 || hex == "FFFFFFFFFFFF" || hex == "000000000000").then_some(false)
}

/// ISO 7064 MOD 11,10 check digit.
fn mod_11_10(d: &[u32]) -> u32 {
    let mut product = 10;
    for &x in d {
        let mut sum = (x + product) % 10;
        if sum == 0 {
            sum = 10;
        }
        product = (sum * 2) % 11;
    }
    (11 - product) % 10
}

/// Steuer-ID: MOD 11,10, and no digit more than three times in the first ten.
fn tax_id_valid(s: &str) -> Option<bool> {
    let d = digits(s);
    if d.len() != 11 || d[0] == 0 {
        return Some(false);
    }
    let mut counts = [0; 10];
    for &x in &d[..10] {
        counts[x as usize] += 1;
    }
    Some(counts.iter().all(|&c| c <= 3) && mod_11_10(&d[..10]) == d[10])
}

/// USt-IdNr.: a valid checksum takes the match; otherwise the score decides.
fn vat_id_valid(s: &str) -> Option<bool> {
    let d = digits(s);
    (d.len() == 9 && mod_11_10(&d[..8]) == d[8]).then_some(true)
}

/// A letter as two digits: A = 01 … Z = 26.
fn letter_digits(c: char) -> [u32; 2] {
    let v = (c as u32).saturating_sub('A' as u32) + 1;
    [v / 10, v % 10]
}

/// Rentenversicherungsnummer: area, birth date, initial, serial, check digit.
fn social_security_valid(s: &str) -> Option<bool> {
    let c: Vec<char> = s.chars().filter(|c| *c != ' ').collect();
    if c.len() != 12 {
        return Some(false);
    }
    let num = |r: std::ops::Range<usize>| c[r].iter().collect::<String>().parse::<u32>().unwrap_or(0);
    let (day, month) = (num(2..4), num(4..6));
    if !((1..=31).contains(&day) || (51..=81).contains(&day)) || !(1..=12).contains(&month) {
        return Some(false);
    }
    let mut eff: Vec<u32> = c[..8].iter().filter_map(|c| c.to_digit(10)).collect();
    eff.extend(letter_digits(c[8]));
    eff.extend(c[9..11].iter().filter_map(|c| c.to_digit(10)));
    let weights = [2, 1, 2, 5, 7, 1, 2, 1, 2, 1, 2, 1];
    let total: u32 = eff.iter().zip(weights).map(|(d, w)| d * w / 10 + d * w % 10).sum();
    Some(c[11].to_digit(10) == Some(total % 10))
}

/// Krankenversichertennummer: the letter as two digits and eight digits,
/// weights 1-2 with cross sums.
fn health_insurance_valid(s: &str) -> Option<bool> {
    let c: Vec<char> = s.chars().collect();
    let mut eff: Vec<u32> = letter_digits(c[0]).to_vec();
    eff.extend(c[1..9].iter().filter_map(|c| c.to_digit(10)));
    let total: u32 = eff.iter().zip([1, 2].iter().cycle()).map(|(d, f)| d * f / 10 + d * f % 10).sum();
    Some(c[9].to_digit(10) == Some(total % 10))
}

/// ICAO 9303 check digit, weights 7-3-1.
fn icao_check(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    let total: u32 =
        c[..c.len() - 1].iter().enumerate().map(|(i, ch)| ch.to_digit(36).unwrap_or(0) * [7, 3, 1][i % 3]).sum();
    c.last().and_then(|d| d.to_digit(10)) == Some(total % 10)
}

fn id_card_valid(s: &str) -> Option<bool> {
    Some(icao_check(s))
}

fn passport_valid(s: &str) -> Option<bool> {
    Some(!s[..8].contains(|c| "ABDEIOQSU".contains(c)) && icao_check(s))
}

/// Lebenslange Arztnummer: check digit at position 7, weights 4-9.
fn lanr_valid(s: &str) -> Option<bool> {
    let d = digits(s);
    let total: u32 = d[..6].iter().zip([4, 9, 4, 9, 4, 9]).map(|(a, b)| a * b).sum();
    Some(d[6] == (10 - total % 10) % 10)
}

/// Betriebsstättennummer: no check digit, so it only drops the impossible.
fn bsnr_valid(s: &str) -> Option<bool> {
    (s == "000000000").then_some(false)
}

fn plz_valid(s: &str) -> Option<bool> {
    (s == "01000" || s == "99999").then_some(false)
}

/// French social security number: key = 97 - (first 13 digits mod 97),
/// with Corsica's 2A/2B counted as 19/18.
fn nir_valid(s: &str) -> Option<bool> {
    let compact: String = s.chars().filter(|c| *c != ' ').collect();
    let (body, key) = compact.split_at(13);
    let body = body.replacen("2A", "19", 1).replacen("2B", "18", 1);
    let (Ok(n), Ok(k)) = (body.parse::<u64>(), key.parse::<u64>()) else {
        return Some(false);
    };
    Some(97 - n % 97 == k)
}

fn ean13_valid(s: &str) -> Option<bool> {
    let d = digits(s);
    let total: u32 = d[..12].iter().enumerate().map(|(i, x)| if i % 2 == 0 { *x } else { x * 3 }).sum();
    Some((10 - total % 10) % 10 == d[12])
}

// --- IBAN ---

/// BBAN format per country, generated from Presidio's iban_patterns.py:
/// n digit, a letter, c letter or digit.
const IBAN_FORMATS: &[(&str, &str)] = &[
    ("AD", "nnnnnnnncccccccccccc"), ("AE", "nnnnnnnnnnnnnnnnnnn"), ("AL", "nnnnnnnncccccccccccccccc"),
    ("AT", "nnnnnnnnnnnnnnnn"), ("AZ", "ccccnnnnnnnnnnnnnnnnnnnn"), ("BA", "nnnnnnnnnnnnnnnn"),
    ("BE", "nnnnnnnnnnnn"), ("BG", "aaaannnnnncccccccc"), ("BH", "aaaacccccccccccccc"),
    ("BR", "nnnnnnnnnnnnnnnnnnnnnnnac"), ("BY", "ccccnnnncccccccccccccccc"), ("CH", "nnnnncccccccccccc"),
    ("CR", "nnnnnnnnnnnnnnnnnn"), ("CY", "nnnnnnnncccccccccccccccc"), ("CZ", "nnnnnnnnnnnnnnnnnnnn"),
    ("DE", "nnnnnnnnnnnnnnnnnn"), ("DK", "nnnnnnnnnnnnnn"), ("DO", "aaaannnnnnnnnnnnnnnnnnnn"),
    ("EE", "nnnnnnnnnnnnnnnn"), ("EG", "nnnnnnnnnnnnnnnnnnnnnnnnn"), ("ES", "nnnnnnnnnnnnnnnnnnnn"),
    ("FI", "nnnnnnnnnnnnnn"), ("FO", "nnnnnnnnnnnnnn"), ("FR", "nnnnnnnnnncccccccccccnn"),
    ("GB", "aaaannnnnnnnnnnnnn"), ("GE", "ccnnnnnnnnnnnnnnnn"), ("GI", "aaaaccccccccccccccc"),
    ("GL", "nnnnnnnnnnnnnn"), ("GR", "nnnnnnncccccccccccccccc"), ("GT", "cccccccccccccccccccccccc"),
    ("HR", "nnnnnnnnnnnnnnnnn"), ("HU", "nnnnnnnnnnnnnnnnnnnnnnnn"), ("IE", "ccccnnnnnnnnnnnnnn"),
    ("IL", "nnnnnnnnnnnnnnnnnnn"), ("IQ", "aaaannnnnnnnnnnnnnn"), ("IS", "nnnnnnnnnnnnnnnnnnnnnn"),
    ("IT", "annnnnnnnnncccccccccccc"), ("JO", "aaaannnnnnnnnnnnnnnnnnnnnn"), ("KW", "aaaacccccccccccccccccccccc"),
    ("KZ", "nnnccccccccccccc"), ("LB", "nnnncccccccccccccccccccc"), ("LC", "aaaacccccccccccccccccccccccc"),
    ("LI", "nnnnncccccccccccc"), ("LT", "nnnnnnnnnnnnnnnn"), ("LU", "nnnccccccccccccc"),
    ("LV", "aaaaccccccccccccc"), ("LY", "nnnnnnnnnnnnnnnnnnnnn"), ("MC", "nnnnnnnnnncccccccccccnn"),
    ("MD", "cccccccccccccccccccc"), ("ME", "nnnnnnnnnnnnnnnnnn"), ("MK", "nnnccccccccccnn"),
    ("MR", "nnnnnnnnnnnnnnnnnnnnnnn"), ("MT", "aaaannnnncccccccccccccccccc"), ("MU", "aaaannnnnnnnnnnnnnnnnnna"),
    ("NL", "aaaannnnnnnnnn"), ("NO", "nnnnnnnnnnn"), ("PK", "ccccnnnnnnnnnnnnnnnn"),
    ("PL", "nnnnnnnnnnnnnnnnnnnnnnnn"), ("PS", "ccccnnnnnnnnnnnnnnnnn"), ("PT", "nnnnnnnnnnnnnnnnn"),
    ("QA", "aaaaccccccccccccccccc"), ("RO", "aaaacccccccccccccccc"), ("RS", "nnnnnnnnnnnnnnnnnn"),
    ("SA", "nncccccccccccccccccc"), ("SC", "aaaannnnnnnnnnnnnnnnnnnnaaa"), ("SE", "nnnnnnnnnnnnnnnnnnnn"),
    ("SI", "nnnnnnnnnnnnnnn"), ("SK", "nnnnnnnnnnnnnnnnnnnn"), ("SM", "annnnnnnnnncccccccccccc"),
    ("TL", "nnnnnnnnnnnnnnnnnnn"), ("TN", "nnnnnnnnnnnnnnnnnnnn"), ("TR", "nnnnnccccccccccccccccc"),
    ("UA", "nnnnnnccccccccccccccccccc"), ("VA", "nnnnnnnnnnnnnnnnnn"), ("VG", "ccccnnnnnnnnnnnnnnnn"),
    ("XK", "nnnnnnnnnnnnnnnn"),
];

fn mod97(chars: &[char]) -> bool {
    let mut rem: u32 = 0;
    for c in chars[4..].iter().chain(&chars[..4]) {
        let v = c.to_digit(36).unwrap_or(0);
        rem = if v >= 10 { (rem * 100 + v) % 97 } else { (rem * 10 + v) % 97 };
    }
    rem == 1
}

fn bban_matches(format: &str, bban: &[char]) -> bool {
    format.len() == bban.len()
        && format.chars().zip(bban).all(|(f, c)| match f {
            'n' => c.is_ascii_digit(),
            'a' => c.is_ascii_uppercase(),
            _ => c.is_ascii_alphanumeric(),
        })
}

/// The candidate can run into the next word ("… 0130 00 BIC"), so it is cut
/// to the country's length; it is taken if it has the country's format and
/// passes the mod-97 check.
fn ibans(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let bounded = |c: Option<char>| !c.is_some_and(|c| c.is_ascii_alphanumeric());
    for m in IBAN.find_iter(text) {
        if !bounded(char_before(text, m.start())) {
            continue;
        }
        let compact: Vec<(usize, char)> = m.as_str().char_indices().filter(|(_, c)| *c != ' ' && *c != '-').collect();
        let chars: Vec<char> = compact.iter().map(|(_, c)| *c).collect();
        let country: String = chars[..2].iter().collect();
        let Some((_, format)) = IBAN_FORMATS.iter().find(|(cc, _)| *cc == country) else { continue };
        let n = 4 + format.len();
        if chars.len() < n || !bban_matches(format, &chars[4..n]) || !mod97(&chars[..n]) {
            continue;
        }
        let (i, c) = compact[n - 1];
        let end = m.start() + i + c.len_utf8();
        if bounded(char_after(text, end)) {
            spans.push(Span { start: m.start(), end, kind: Kind::Iban });
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(Kind, &str)> {
        let mut spans = detect(text);
        spans.sort_by_key(|s| s.start);
        spans.iter().map(|s| (s.kind, &text[s.start..s.end])).collect()
    }

    fn has(text: &str, kind: Kind, expected: &str) {
        let f = found(text);
        assert!(f.contains(&(kind, expected)), "{expected:?} as {kind:?} not in {f:?}");
    }

    fn none(text: &str, kind: Kind) {
        let f = found(text);
        assert!(f.iter().all(|(k, _)| *k != kind), "unexpected {kind:?} in {f:?}");
    }

    #[test]
    fn email() {
        has("Kontakt: anna.mueller@beispiel-firma.de.", Kind::Email, "anna.mueller@beispiel-firma.de");
        has("an o'brien+news@example.co.uk", Kind::Email, "o'brien+news@example.co.uk");
        none("user@host.123", Kind::Email);
    }

    #[test]
    fn iban() {
        has("IBAN DE89 3704 0044 0532 0130 00 BIC COBADEFFXXX", Kind::Iban, "DE89 3704 0044 0532 0130 00");
        has("IBAN : FR76 3000 6000 0112 3456 7890 189.", Kind::Iban, "FR76 3000 6000 0112 3456 7890 189");
        has("CH93-0076-2011-6238-5295-7", Kind::Iban, "CH93-0076-2011-6238-5295-7");
        has("DE89370400440532013000", Kind::Iban, "DE89370400440532013000");
        none("DE89 3704 0044 0532 0130 01", Kind::Iban);
    }

    #[test]
    fn card() {
        has("Karte 4111 1111 1111 1111", Kind::Card, "4111 1111 1111 1111");
        none("Karte 4111 1111 1111 1112", Kind::Card);
    }

    #[test]
    fn ip_and_mac() {
        has("Server 192.168.10.4/24 antwortet", Kind::Ip, "192.168.10.4/24");
        has("Adresse 2001:db8::8a2e:370:7334.", Kind::Ip, "2001:db8::8a2e:370:7334");
        has("MAC 00:1A:2B:3C:4D:5E", Kind::Mac, "00:1A:2B:3C:4D:5E");
        none("MAC FF:FF:FF:FF:FF:FF", Kind::Mac);
        has("fe80::1%eth0 und ::1", Kind::Ip, "fe80::1%eth0");
        none("um 10:30 Uhr", Kind::Ip);
    }

    #[test]
    fn url() {
        has("siehe https://www.example.de/profil/anna?x=1 bitte", Kind::Url, "https://www.example.de/profil/anna?x=1");
        has("auf beispiel.com nachlesen", Kind::Url, "beispiel.com");
        has("unter https://example.de/a.", Kind::Url, "https://example.de/a");
        none("Version 1.2.3 vom", Kind::Url);
    }

    #[test]
    fn phone() {
        has("Tel. +49 (0)30 1234567", Kind::Phone, "+49 (0)30 1234567");
        has("Tél. : 01 23 45 67 89", Kind::Phone, "01 23 45 67 89");
        has("Mobil 0171/1234567", Kind::Phone, "0171/1234567");
        has("+33 6 12 34 56 78", Kind::Phone, "+33 6 12 34 56 78");
    }

    #[test]
    fn german_ids() {
        has("Steuer-ID 86095742719", Kind::Id, "86095742719");
        has("Steuer-ID 86 095 742 719", Kind::Id, "86 095 742 719");
        none("Steuer-ID 86095742718", Kind::Id);
        none("Nummer 11111234567", Kind::Id); // the 1 five times
        has("USt-IdNr. DE212233079", Kind::Id, "DE212233079");
        has("RV-Nummer 12030270M342", Kind::Id, "12030270M342");
        none("RV-Nummer 12030270M343", Kind::Id);
        has("KVNR A628194821", Kind::Id, "A628194821");
        none("KVNR A628194822", Kind::Id);
        has("Ausweis L8K57MG14", Kind::Id, "L8K57MG14");
        has("Pass CHZWK7RJ7", Kind::Id, "CHZWK7RJ7");
        has("LANR 497465075", Kind::Id, "497465075");
        has("Amtsgericht Berlin HRB 12345", Kind::Id, "HRB 12345");
        has("Steuernummer 181/815/08155", Kind::Id, "181/815/08155");
    }

    #[test]
    fn context_words() {
        // Weak patterns need a context word among the five words before.
        has("Führerschein Nr. BW12345678X", Kind::Id, "BW12345678X");
        none("Bestellung BW12345678X", Kind::Id);
        has("Kennzeichen: B MW 1234", Kind::Id, "B MW 1234");
        none("Kapitel B MW 1234", Kind::Id);
        has("PLZ 80331", Kind::Address, "80331");
        none("Es kostet 80331 Euro", Kind::Address);
        has("BSNR: 721234568", Kind::Id, "721234568");
        has("geboren 3/1985", Kind::Date, "3/1985");
        none("Seite 3/1985", Kind::Date);
    }

    #[test]
    fn french_and_swiss_ids() {
        has("N° sécu 1 85 05 78 006 084 91", Kind::Id, "1 85 05 78 006 084 91");
        has("AHV 756.1234.5678.97", Kind::Id, "756.1234.5678.97");
        none("AHV 756.1234.5678.98", Kind::Id);
    }

    #[test]
    fn dates() {
        has("geboren am 03.07.1985 in Köln", Kind::Date, "03.07.1985");
        has("am 15. Dezember 2026", Kind::Date, "15. Dezember 2026");
        has("le 1er janvier 2026", Kind::Date, "1er janvier 2026");
        has("le 15/12/2026", Kind::Date, "15/12/2026");
        has("Stand 2026-01-05T10:00:00Z", Kind::Date, "2026-01-05T10:00:00Z");
        none("01.02.2026", Kind::Phone);
    }

    #[test]
    fn addresses() {
        has("wohnhaft Musterstraße 12a, 10115 Berlin.", Kind::Address, "Musterstraße 12a, 10115 Berlin");
        has("Berliner Straße 5", Kind::Address, "Berliner Straße 5");
        // The house number may not take the line break before the postcode.
        has("Holderweg 27\n3013 Bern\nTelefon", Kind::Address, "Holderweg 27\n3013 Bern");
        has("Holderweg 27 3013 Bern", Kind::Address, "Holderweg 27 3013 Bern");
        has("Hauptstraße 4 b, 80331 München", Kind::Address, "Hauptstraße 4 b, 80331 München");
        has("demeurant 12 rue de la Paix, 75002 Paris.", Kind::Address, "12 rue de la Paix, 75002 Paris");
        has("au 5 avenue Victor Hugo à Lyon", Kind::Address, "5 avenue Victor Hugo");
    }

    #[test]
    fn ordinary_prose() {
        let text = "Die Beispiel GmbH & Co. KG liefert gemäß Art. 9 DSGVO und § 75 Abs. 7 SGB V, \
            z. B. ca. 5 % mehr als 2024. Siehe Abschnitt 3.2, S. 12, Nr. 5, Anlage 1. \
            Der Betrag beträgt 1.250,00 EUR; die Sitzung beginnt um 10:30 Uhr in Raum 2.14. \
            Version 2.1.3 behebt Fehler 404. Die Frequenz liegt bei 2400 MHz bis 2483,5 MHz. \
            La réunion du comité a lieu à 14h30 ; voir le chapitre 4.1, p. 23, art. L. 1121-1 du Code du travail. \
            Le montant s'élève à 12 500 €, soit 3,5 % de plus qu'en 2025.";
        let f = found(text);
        assert!(f.is_empty(), "found in ordinary prose: {f:?}");
    }

    #[test]
    fn terms_whole_words() {
        let t = "Projekt Adler und Adlerhorst";
        let s = terms(t, &["adler".into()]);
        assert_eq!(s.len(), 1);
        assert_eq!(&t[s[0].start..s[0].end], "Adler");
    }
}
