//! Anonymizes a Word document (`.docx`) in place, keeping its formatting.
//!
//! A docx is a ZIP of XML parts. Word splits a paragraph's text across runs
//! (`<w:t>Mül</w:t>…<w:t>ler</w:t>`), so the text of each paragraph is joined
//! for detection and the replacements are mapped back onto the runs: a
//! placeholder goes into the run where the entity starts, and the rest of the
//! entity is removed from the runs it spans.
//!
//! Covered: body, headers, footers, footnotes, endnotes, comments, tracked
//! deletions, field codes, text boxes, alt text, author names on comments and
//! revisions, mailto links, and the document properties. Not covered, and
//! reported as warnings: images and embedded files.

use crate::{apply, Anonymizer, Kind, Options, Replacement, Session};
use anyhow::{bail, Context};
use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Serialize)]
pub struct DocxResult {
    #[serde(skip)]
    pub bytes: Vec<u8>,
    /// The anonymized body text, one line per paragraph, for review.
    pub text: String,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// WordprocessingML with paragraphs and runs.
    Word,
    /// docProps/core.xml, app.xml, custom.xml.
    Props,
    /// Relationship files, for mailto: links.
    Rels,
    Copy,
}

fn classify(name: &str) -> Part {
    let file = name.rsplit('/').next().unwrap_or(name);
    if name.starts_with("word/") && name.ends_with(".xml") && !name.contains("/_rels/") {
        let word_part = file == "document.xml"
            || file.starts_with("header")
            || file.starts_with("footer")
            || matches!(file, "footnotes.xml" | "endnotes.xml" | "comments.xml" | "people.xml");
        if word_part {
            return Part::Word;
        }
    }
    if name.starts_with("docProps/") && name.ends_with(".xml") {
        return Part::Props;
    }
    if name.ends_with(".rels") {
        return Part::Rels;
    }
    Part::Copy
}

pub fn anonymize(anon: &Anonymizer, input: &[u8], options: &Options, session: &mut Session) -> anyhow::Result<DocxResult> {
    let mut archive = ZipArchive::new(Cursor::new(input)).context("not a .docx file (not a ZIP archive)")?;
    if archive.by_name("word/document.xml").is_err() {
        bail!("not a .docx file (no word/document.xml)");
    }
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut text = String::new();
    let (mut images, mut embedded) = (0, 0);

    let names_by_index: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index_raw(i).map(|f| f.name().to_string()))
        .collect::<Result<_, _>>()?;
    // The body first, so that placeholders are numbered in reading order.
    let mut order: Vec<usize> = (0..archive.len()).collect();
    order.sort_by_key(|&i| names_by_index[i] != "word/document.xml");

    // Scan every part first, then detect over all of them in one pass: the
    // model then runs on full windows instead of once per part.
    let mut scans: Vec<(usize, Scan)> = Vec::new();
    for &i in &order {
        let name = &names_by_index[i];
        if name.starts_with("word/media/") {
            images += 1;
        } else if name.starts_with("word/embeddings/") {
            embedded += 1;
        }
        let part = classify(name);
        if part == Part::Copy {
            continue;
        }
        let mut xml = Vec::new();
        archive.by_index(i)?.read_to_end(&mut xml)?;
        scans.push((i, scan(&xml, part, session).with_context(|| format!("in {name}"))?));
    }
    let texts: Vec<&str> = scans.iter().flat_map(|(_, s)| s.texts.iter().map(String::as_str)).collect();
    let mut reps = anon.replacements_many(&texts, options, session)?.into_iter();

    let mut rewritten: HashMap<usize, Vec<u8>> = HashMap::new();
    for (i, s) in scans {
        let part_reps: Vec<Vec<Replacement>> = reps.by_ref().take(s.texts.len()).collect();
        let (out, body) = write(s, &part_reps).with_context(|| format!("in {}", names_by_index[i]))?;
        if names_by_index[i] == "word/document.xml" {
            text = body;
        }
        rewritten.insert(i, out);
    }

    // Write the entries back in their original order.
    for i in 0..archive.len() {
        match rewritten.remove(&i) {
            Some(xml) => {
                writer.start_file(names_by_index[i].as_str(), deflated)?;
                writer.write_all(&xml)?;
            }
            None => writer.raw_copy_file(archive.by_index_raw(i)?)?,
        }
    }
    let bytes = writer.finish()?.into_inner();

    let mut warnings = Vec::new();
    if images > 0 {
        warnings.push(format!(
            "{images} image(s) not checked: pictures can show names, signatures or faces, and photos can carry location data."
        ));
    }
    if embedded > 0 {
        warnings.push(format!("{embedded} embedded file(s) not checked."));
    }
    Ok(DocxResult { bytes, text, warnings })
}

/// What happens to the text inside an element.
#[derive(Clone, Copy, PartialEq)]
enum TextAction {
    Keep,
    Blank,
    Anonymize,
}

fn text_action(part: Part, local: &str) -> TextAction {
    match part {
        Part::Word => match local {
            "t" | "delText" | "instrText" => TextAction::Anonymize,
            _ => TextAction::Keep,
        },
        Part::Props => match local {
            "creator" | "lastModifiedBy" | "Company" | "Manager" | "HyperlinkBase" => TextAction::Blank,
            "title" | "subject" | "description" | "keywords" | "category" => TextAction::Anonymize,
            // custom.xml values
            "lpwstr" | "lpstr" | "bstr" => TextAction::Blank,
            _ => TextAction::Keep,
        },
        _ => TextAction::Keep,
    }
}

/// What happens to an attribute value.
enum AttrAction {
    Keep,
    Blank,
    Person,
    Anonymize,
}

fn attr_action(part: Part, elem: &str, attr: &str, value: &str) -> AttrAction {
    match (part, elem, attr) {
        (Part::Word, _, "author" | "userId" | "providerId") if !value.is_empty() => AttrAction::Person,
        (Part::Word, _, "initials") => AttrAction::Blank,
        (Part::Word, "docPr" | "cNvPr", "descr" | "title") => AttrAction::Anonymize,
        (Part::Rels, "Relationship", "Target") if value.starts_with("mailto:") => AttrAction::Anonymize,
        _ => AttrAction::Keep,
    }
}

fn local_name(e: &BytesStart) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).into_owned()
}

/// The text of a content event, with entity and character references resolved.
fn content_text(ev: &Event) -> anyhow::Result<Option<String>> {
    Ok(match ev {
        Event::Text(t) => Some(t.decode()?.into_owned()),
        Event::CData(c) => Some(c.decode()?.into_owned()),
        Event::GeneralRef(r) => {
            if let Some(c) = r.resolve_char_ref()? {
                Some(c.to_string())
            } else {
                let name = r.decode()?;
                let s = quick_xml::escape::resolve_predefined_entity(&name)
                    .with_context(|| format!("unknown entity &{name};"))?;
                Some(s.to_string())
            }
        }
        _ => None,
    })
}

enum Seg {
    /// Element content: events `start+1 .. end` are the text, `end` is the End event.
    Text { start: usize, end: usize },
    Attr { event: usize, attr: usize },
}

/// One XML part, read, with the texts to anonymize and the edits that need no detection.
struct Scan {
    part: Part,
    events: Vec<Event<'static>>,
    /// Segments whose text is detected together: the runs of one paragraph
    /// (separately for normal, deleted and field-code text), or a single
    /// property or attribute.
    groups: Vec<Vec<(Seg, String)>>,
    /// The joined text of each group.
    texts: Vec<String>,
    /// Groups with the paragraphs' normal text, for the preview.
    body_groups: Vec<usize>,
    /// Elements whose content is removed: start event -> end event.
    blanks: HashMap<usize, usize>,
    /// Attribute values to set: event -> (attribute index, value).
    attr_edits: HashMap<usize, Vec<(usize, String)>>,
}

fn scan(xml: &[u8], part: Part, session: &mut Session) -> anyhow::Result<Scan> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut events: Vec<Event<'static>> = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
        buf.clear();
    }

    let mut groups: Vec<Vec<(Seg, String)>> = Vec::new();
    let mut group_of: HashMap<(usize, String), usize> = HashMap::new();
    let mut body_groups: Vec<usize> = Vec::new();
    let mut blanks: HashMap<usize, usize> = HashMap::new(); // start -> end
    let mut attr_edits: HashMap<usize, Vec<(usize, String)>> = HashMap::new();
    let mut paragraphs: Vec<usize> = Vec::new();
    let mut next_paragraph = 0;

    let mut i = 0;
    while i < events.len() {
        match &events[i] {
            Event::Start(e) | Event::Empty(e) => {
                let local = local_name(e);
                for (j, a) in e.attributes().with_checks(false).enumerate() {
                    let a = a?;
                    let attr = String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned();
                    let value = a.unescape_value()?.into_owned();
                    match attr_action(part, &local, &attr, &value) {
                        AttrAction::Keep => {}
                        AttrAction::Blank => attr_edits.entry(i).or_default().push((j, String::new())),
                        AttrAction::Person => {
                            let p = if session.is_kept(&value) { value } else { session.placeholder(Kind::Person, &value) };
                            attr_edits.entry(i).or_default().push((j, p));
                        }
                        AttrAction::Anonymize => groups.push(vec![(Seg::Attr { event: i, attr: j }, value)]),
                    }
                }
                if matches!(events[i], Event::Empty(_)) {
                    i += 1;
                    continue;
                }
                if part == Part::Word && local == "p" {
                    paragraphs.push(next_paragraph);
                    next_paragraph += 1;
                }
                let action = text_action(part, &local);
                if action != TextAction::Keep {
                    // Collect the element's text up to its End; give up on
                    // elements that contain other elements.
                    let mut text = String::new();
                    let mut j = i + 1;
                    let mut simple = true;
                    while j < events.len() {
                        match &events[j] {
                            Event::End(_) => break,
                            ev => match content_text(ev)? {
                                Some(t) => text.push_str(&t),
                                None if matches!(ev, Event::Comment(_)) => {}
                                None => {
                                    simple = false;
                                    break;
                                }
                            },
                        }
                        j += 1;
                    }
                    if simple && j < events.len() {
                        match action {
                            TextAction::Blank => {
                                blanks.insert(i, j);
                            }
                            _ => {
                                let seg = Seg::Text { start: i, end: j };
                                match (part, paragraphs.last()) {
                                    (Part::Word, Some(&p)) => {
                                        let key = (p, local.clone());
                                        let g = *group_of.entry(key).or_insert_with(|| {
                                            groups.push(Vec::new());
                                            if local == "t" {
                                                body_groups.push(groups.len() - 1);
                                            }
                                            groups.len() - 1
                                        });
                                        groups[g].push((seg, text));
                                    }
                                    _ => groups.push(vec![(seg, text)]),
                                }
                            }
                        }
                        i = j;
                        continue;
                    }
                }
            }
            Event::End(e) => {
                if part == Part::Word && e.local_name().as_ref() == b"p" {
                    paragraphs.pop();
                }
            }
            _ => {}
        }
        i += 1;
    }

    let texts = groups.iter().map(|g| g.iter().map(|(_, t)| t.as_str()).collect()).collect();
    Ok(Scan { part, events, groups, texts, body_groups, blanks, attr_edits })
}

/// The part with the replacements (one list per group) applied, and for
/// Word parts the anonymized text of the paragraphs.
fn write(scan: Scan, reps: &[Vec<Replacement>]) -> anyhow::Result<(Vec<u8>, String)> {
    let Scan { part, events, groups, texts, body_groups, blanks, mut attr_edits } = scan;
    let mut new_text: HashMap<usize, (usize, String)> = HashMap::new(); // Seg::Text start -> (end, text)
    for (g, group) in groups.iter().enumerate() {
        let mut offset = 0;
        for (seg, seg_text) in group {
            let range = offset..offset + seg_text.len();
            offset = range.end;
            if reps[g].iter().all(|r| r.end <= range.start || r.start >= range.end) {
                continue;
            }
            let replaced = distribute(&texts[g], range, &reps[g]);
            match seg {
                Seg::Text { start, end } => {
                    new_text.insert(*start, (*end, replaced));
                }
                Seg::Attr { event, attr } => attr_edits.entry(*event).or_default().push((*attr, replaced)),
            }
        }
    }
    let body: Vec<String> = body_groups.iter().map(|&g| apply(&texts[g], &reps[g])).collect();

    // Write the events back with the changes.
    let mut writer = Writer::new(Vec::new());
    let mut i = 0;
    while i < events.len() {
        let replaced_text = new_text.remove(&i);
        let blank = blanks.get(&i).map(|&end| (String::new(), end));
        let edits = attr_edits.remove(&i).unwrap_or_default();
        match (&events[i], replaced_text, blank) {
            (Event::Start(e), Some((end, t)), _) => {
                writer.write_event(Event::Start(with_attrs(e, &edits, part == Part::Word)?))?;
                if !t.is_empty() {
                    writer.write_event(Event::Text(BytesText::new(&t)))?;
                }
                writer.write_event(events[end].clone())?;
                i = end + 1;
            }
            (Event::Start(e), None, Some((_, end))) => {
                writer.write_event(Event::Start(with_attrs(e, &edits, false)?))?;
                writer.write_event(events[end].clone())?;
                i = end + 1;
            }
            (Event::Start(e), None, None) if !edits.is_empty() => {
                writer.write_event(Event::Start(with_attrs(e, &edits, false)?))?;
                i += 1;
            }
            (Event::Empty(e), _, _) if !edits.is_empty() => {
                writer.write_event(Event::Empty(with_attrs(e, &edits, false)?))?;
                i += 1;
            }
            (ev, _, _) => {
                writer.write_event(ev.clone())?;
                i += 1;
            }
        }
    }
    Ok((writer.into_inner(), body.join("\n")))
}

/// The new text of the segment `range` of `text`: a placeholder goes where its
/// entity starts, and entity text in the segment is removed.
fn distribute(text: &str, range: std::ops::Range<usize>, reps: &[Replacement]) -> String {
    let mut out = String::new();
    let mut pos = range.start;
    for r in reps {
        if r.end <= range.start || r.start >= range.end {
            continue;
        }
        if r.start >= pos {
            out.push_str(&text[pos..r.start]);
            out.push_str(&r.replacement);
        }
        pos = pos.max(r.end.min(range.end));
    }
    out.push_str(&text[pos..range.end]);
    out
}

/// A copy of the start tag with some attribute values replaced, and
/// `xml:space="preserve"` added so that Word keeps spaces at the ends.
fn with_attrs(e: &BytesStart, edits: &[(usize, String)], preserve: bool) -> anyhow::Result<BytesStart<'static>> {
    let name = std::str::from_utf8(e.name().as_ref())?.to_string();
    let mut out = BytesStart::new(name);
    let mut has_space = false;
    for (j, a) in e.attributes().with_checks(false).enumerate() {
        let a = a?;
        let key = std::str::from_utf8(a.key.as_ref())?;
        has_space |= key == "xml:space";
        match edits.iter().find(|(k, _)| *k == j) {
            Some((_, v)) => out.push_attribute((key, v.as_str())),
            None => out.push_attribute(a),
        }
    }
    if preserve && !has_space {
        out.push_attribute(("xml:space", "preserve"));
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#;
    const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#;
    const DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="mailto:anna.mueller@example.de" TargetMode="External"/></Relationships>"#;
    const CORE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Brief an anna.mueller@example.de</dc:title><dc:creator>Anna Müller</dc:creator><cp:lastModifiedBy>Jean Dupont</cp:lastModifiedBy></cp:coreProperties>"#;

    /// A small but real .docx: Word and LibreOffice open it.
    pub(crate) fn sample_docx(body: &str) -> Vec<u8> {
        let doc = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}<w:sectPr/></w:body></w:document>"#
        );
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        let o = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, content) in [
            ("[Content_Types].xml", CONTENT_TYPES),
            ("_rels/.rels", RELS),
            ("word/document.xml", doc.as_str()),
            ("word/_rels/document.xml.rels", DOC_RELS),
            ("docProps/core.xml", CORE),
        ] {
            w.start_file(name, o).unwrap();
            w.write_all(content.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn part(docx: &[u8], name: &str) -> String {
        let mut a = ZipArchive::new(Cursor::new(docx)).unwrap();
        let mut s = String::new();
        a.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn distribute_over_runs() {
        // "Hallo Anna Müller!" in runs "Hallo An" | "na Mül" | "ler!"
        let text = "Hallo Anna Müller!";
        let reps = [Replacement { start: 6, end: 18, replacement: "[PERSON_1]".into() }];
        let runs = [0..8, 8..15, 15..text.len()];
        let out: Vec<String> = runs.iter().map(|r| distribute(text, r.clone(), &reps)).collect();
        assert_eq!(out, ["Hallo [PERSON_1]", "", "!"]);
    }

    #[test]
    fn docx_split_runs_metadata_and_links() {
        let body = r#"<w:p><w:r><w:t xml:space="preserve">Mail von </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>anna.mueller@</w:t></w:r><w:r><w:t>example.de &amp; Co.</w:t></w:r></w:p><w:p><w:del w:id="1" w:author="Jean Dupont" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>Tel. 030 12345678</w:delText></w:r></w:del></w:p>"#;
        let input = sample_docx(body);
        let anon = Anonymizer::new();
        let opts = Options::default();
        let mut session = Session::new(&opts);
        let result = anonymize(&anon, &input, &opts, &mut session).unwrap();

        assert_eq!(result.text, "Mail von [EMAIL_1] & Co.");
        let doc = part(&result.bytes, "word/document.xml");
        assert!(doc.contains("<w:b/>"), "formatting kept: {doc}");
        assert!(!doc.contains("anna") && !doc.contains("example.de"), "{doc}");
        assert!(doc.contains("&amp; Co."), "{doc}");
        assert!(doc.contains(r#"w:author="[PERSON_1]""#), "{doc}");
        assert!(doc.contains("<w:delText xml:space=\"preserve\">Tel. [PHONE_1]</w:delText>"), "{doc}");

        let rels = part(&result.bytes, "word/_rels/document.xml.rels");
        assert!(rels.contains(r#"Target="mailto:[EMAIL_1]""#), "{rels}");

        let core = part(&result.bytes, "docProps/core.xml");
        assert!(core.contains("<dc:creator></dc:creator>"), "{core}");
        assert!(core.contains("<cp:lastModifiedBy></cp:lastModifiedBy>"), "{core}");
        assert!(core.contains("<dc:title>Brief an [EMAIL_1]</dc:title>"), "{core}");
    }

    #[test]
    fn rejects_non_docx() {
        let anon = Anonymizer::new();
        let opts = Options::default();
        assert!(anonymize(&anon, b"hello", &opts, &mut Session::new(&opts)).is_err());
    }
}
