//! The anonymizer for the browser, used by web/worker.js.

use anon_core::{docx, Anonymizer, Entity, Options, Session};
use serde::Serialize;
use wasm_bindgen::prelude::*;

// Linked only to turn on their browser backends (see Cargo.toml).
use getrandom as _;
use getrandom02 as _;

#[wasm_bindgen]
pub struct Engine {
    anon: Anonymizer,
}

#[derive(Serialize)]
struct TextResult<'a> {
    text: String,
    entities: &'a [Entity],
}

#[derive(Serialize)]
struct DocxResult<'a> {
    text: String,
    entities: &'a [Entity],
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct WordsResult<'a> {
    text: String,
    entities: &'a [Entity],
    words: Vec<Vec<Option<String>>>,
}

fn err(e: anyhow::Error) -> JsError {
    JsError::new(&format!("{e:#}"))
}

#[wasm_bindgen]
impl Engine {
    /// Rules only, until `loadModel` is called.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Engine {
        Engine { anon: Anonymizer::new() }
    }

    /// Loads the NER model: the ONNX file, tokenizer.json and config.json.
    #[wasm_bindgen(js_name = loadModel)]
    pub fn load_model(&mut self, model: &[u8], tokenizer: &[u8], config: &[u8]) -> Result<(), JsError> {
        let ner = anon_core::ner::Ner::new(model, tokenizer, config).map_err(err)?;
        self.anon = Anonymizer::with_ner(ner);
        Ok(())
    }

    #[wasm_bindgen(getter, js_name = hasModel)]
    pub fn has_model(&self) -> bool {
        self.anon.has_model()
    }

    /// Returns `{ text, entities }`.
    #[wasm_bindgen(js_name = anonymizeText)]
    pub fn anonymize_text(&self, text: &str, keep: Vec<String>, terms: Vec<String>) -> Result<JsValue, JsError> {
        let options = Options { keep, terms };
        let mut session = Session::new(&options);
        let text = self.anon.anonymize_text(text, &options, &mut session).map_err(err)?;
        Ok(serde_wasm_bindgen::to_value(&TextResult { text, entities: &session.entities })?)
    }

    /// For text read from an image: `lines` is an array of lines, each an
    /// array of words; `paragraphStarts[i]` is true where line i starts a
    /// paragraph. Returns `{ text, entities, words }`, where `words[i][j]`
    /// is the placeholder that covers word j of line i, or null.
    #[wasm_bindgen(js_name = anonymizeWords)]
    pub fn anonymize_words(
        &self,
        lines: JsValue,
        paragraph_starts: Vec<u8>,
        keep: Vec<String>,
        terms: Vec<String>,
    ) -> Result<JsValue, JsError> {
        let lines: Vec<Vec<String>> = serde_wasm_bindgen::from_value(lines)?;
        let starts: Vec<bool> = paragraph_starts.iter().map(|&b| b != 0).collect();
        let options = Options { keep, terms };
        let mut session = Session::new(&options);
        let r = self.anon.anonymize_words(&lines, &starts, &options, &mut session).map_err(err)?;
        let out = WordsResult { text: r.text, entities: &session.entities, words: r.words };
        Ok(serde_wasm_bindgen::to_value(&out)?)
    }

    /// Returns `{ bytes: Uint8Array, text, entities, warnings }`.
    #[wasm_bindgen(js_name = anonymizeDocx)]
    pub fn anonymize_docx(&self, input: &[u8], keep: Vec<String>, terms: Vec<String>) -> Result<JsValue, JsError> {
        let options = Options { keep, terms };
        let mut session = Session::new(&options);
        let r = docx::anonymize(&self.anon, input, &options, &mut session).map_err(err)?;
        let out = serde_wasm_bindgen::to_value(&DocxResult { text: r.text, entities: &session.entities, warnings: r.warnings })?;
        js_sys::Reflect::set(&out, &"bytes".into(), &js_sys::Uint8Array::from(&r.bytes[..]))
            .map_err(|_| JsError::new("could not return the document"))?;
        Ok(out)
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}
