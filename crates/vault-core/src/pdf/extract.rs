// SPDX-License-Identifier: AGPL-3.0-or-later
//! The text of a PDF's pages (R-3.2.48): lopdf parses the document and decodes each font's
//! codes to Unicode; our own walk of a page's content stream turns the text-showing operators
//! into words, a jump of the text position into a space or a line break, and descends into form
//! `XObject`s (at most [`MAX_FORM_DEPTH`] deep, never into one it is already inside). The font is
//! part of the graphics state (ISO 32000-2, 8.4): `Q` restores the one current at its `q`, and a
//! form starts with its caller's.
//!
//! Text comes from a font's `ToUnicode` map or its encoding (ISO 32000-2, 9.10); a font with
//! neither gives no text, as does a scanned page. Ligatures become their letters (NFKC).
//! Reading order is the content stream's: columns and tables may come out of order.

use std::collections::HashMap;
use std::rc::Rc;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Encoding, Object, ObjectId};
use unicode_normalization::UnicodeNormalization;

/// The most bytes one content stream or font map may inflate to; a larger one is not read
/// (a "flate bomb"), and its page has no text.
pub const MAX_STREAM_BYTES: usize = 64 << 20;

/// The most text one page gives, in bytes: what a page shows past it is dropped. A small form
/// `XObject` drawn again and again can show far more text than its stream holds, so the inflate
/// limit alone does not bound a page's text; this does, in the helper and the web's worker alike.
pub const MAX_PAGE_TEXT_BYTES: usize = 1 << 20;

/// How deep form `XObject`s are followed inside each other.
pub const MAX_FORM_DEPTH: usize = 8;

/// A kerning step (in thousandths of a text space unit) at least this far to the right reads as
/// a word gap in a `TJ` array.
const WORD_GAP: f32 = 180.0;

/// Why a document can't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// It is encrypted, with or without a password to open it.
    Encrypted,
    /// It is not a PDF lopdf can parse.
    Unreadable,
}

/// An opened PDF.
pub struct Pdf {
    doc: Document,
    pages: Vec<ObjectId>,
}

impl std::fmt::Debug for Pdf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pdf")
            .field("pages", &self.pages.len())
            .finish_non_exhaustive()
    }
}

/// Opens a PDF from its bytes. The whole document is parsed here (lopdf reads every object
/// before a page can be read).
///
/// # Errors
/// [`OpenError::Encrypted`] for an encrypted file, [`OpenError::Unreadable`] for anything lopdf
/// can't parse.
pub fn open(bytes: &[u8]) -> Result<Pdf, OpenError> {
    let doc = Document::load_mem(bytes).map_err(|_| OpenError::Unreadable)?;
    if doc.is_encrypted() || doc.encryption_state.is_some() || doc.trailer.get(b"Encrypt").is_ok() {
        return Err(OpenError::Encrypted);
    }
    let pages = doc.get_pages().into_values().collect();
    Ok(Pdf { doc, pages })
}

impl Pdf {
    /// How many pages it has.
    #[must_use]
    pub fn pages(&self) -> u32 {
        u32::try_from(self.pages.len()).unwrap_or(u32::MAX)
    }

    /// The text of page `n` (1-based): lines of words, each line's words one space apart; empty
    /// for a page without text, a page that doesn't exist, or a page whose content can't be
    /// read.
    #[must_use]
    pub fn page_text(&self, n: u32) -> String {
        self.page(n).text
    }

    /// Page `n` (1-based): its text, as [`Pdf::page_text`], and whether it was cut short at
    /// [`MAX_PAGE_TEXT_BYTES`] (R-3.2.48: such a page is listed as skipped, `too-much-text`).
    #[must_use]
    pub fn page(&self, n: u32) -> PageRead {
        let Some(&id) = usize::try_from(n)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| self.pages.get(i))
        else {
            return PageRead::default();
        };
        let Ok(content) = self.doc.get_page_content_with_limit(id, MAX_STREAM_BYTES) else {
            return PageRead::default();
        };
        let Ok((direct, ids)) = self.doc.get_page_resources(id) else {
            return PageRead::default();
        };
        let mut scope: Vec<&Dictionary> = direct.into_iter().collect();
        scope.extend(ids.iter().filter_map(|i| self.doc.get_dictionary(*i).ok()));
        let mut walk = Walk {
            doc: &self.doc,
            out: String::new(),
            last_y: None,
            forms: Vec::new(),
            cut: false,
        };
        walk.run(&content, &scope, None);
        let mut text = tidy(&walk.out);
        // NFKC can lengthen the text a little: the bound holds after it too.
        let cut = walk.cut || text.len() > MAX_PAGE_TEXT_BYTES;
        truncate_at_char(&mut text, MAX_PAGE_TEXT_BYTES);
        PageRead { text, cut }
    }
}

/// One page as the extractor read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageRead {
    /// Its text, at most [`MAX_PAGE_TEXT_BYTES`].
    pub text: String,
    /// Whether text past [`MAX_PAGE_TEXT_BYTES`] was left out.
    pub cut: bool,
}

/// A font's resolved encoding, shared by the graphics states that hold it.
type Font<'a> = Rc<Encoding<'a>>;

struct Walk<'a> {
    doc: &'a Document,
    out: String,
    /// The vertical position the last `Tm` set, so a new matrix on the same line is a space.
    last_y: Option<f32>,
    /// The form `XObject`s being walked, outermost first.
    forms: Vec<ObjectId>,
    /// Text was left out at [`MAX_PAGE_TEXT_BYTES`].
    cut: bool,
}

fn number(o: Option<&Object>) -> f32 {
    o.and_then(|o| o.as_float().ok()).unwrap_or(0.0)
}

impl<'a> Walk<'a> {
    fn deref(&self, o: &'a Object) -> Option<&'a Object> {
        self.doc.dereference(o).ok().map(|(_, o)| o)
    }

    /// `/<kind>/<name>` in the nearest resource dictionary that has it, with its object id.
    fn resource(
        &self,
        scope: &[&'a Dictionary],
        kind: &[u8],
        name: &[u8],
    ) -> Option<(Option<ObjectId>, &'a Object)> {
        scope.iter().find_map(|r| {
            let dict = self.deref(r.get(kind).ok()?)?.as_dict().ok()?;
            self.doc.dereference(dict.get(name).ok()?).ok()
        })
    }

    /// Whether the page's text reached [`MAX_PAGE_TEXT_BYTES`]: nothing more is added.
    fn full(&self) -> bool {
        self.out.len() >= MAX_PAGE_TEXT_BYTES
    }

    fn space(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with(char::is_whitespace) {
            self.out.push(' ');
        }
    }

    fn newline(&mut self) {
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn show(&mut self, encoding: Option<&Encoding>, s: Option<&Object>) {
        if let (Some(encoding), Some(Ok(bytes))) = (encoding, s.map(Object::as_str))
            && let Ok(text) = Document::decode_text(encoding, bytes)
        {
            let room = MAX_PAGE_TEXT_BYTES.saturating_sub(self.out.len());
            if text.len() > room {
                self.cut = true;
            }
            self.out.push_str(&text[..text.floor_char_boundary(room)]);
        }
    }

    /// Walks one content stream, starting in `font` (the caller's, for a form).
    fn run(&mut self, content: &[u8], scope: &[&'a Dictionary], font: Option<Font<'a>>) {
        let Ok(content) = Content::decode(content) else {
            return;
        };
        let mut encodings: HashMap<Vec<u8>, Option<Font<'a>>> = HashMap::new();
        let mut font = font;
        // The fonts current at each open `q`.
        let mut saved: Vec<Option<Font<'a>>> = Vec::new();
        for (i, op) in content.operations.iter().enumerate() {
            if self.full() {
                // Text still to show past the cap: the page is cut short.
                self.cut |= content.operations[i..]
                    .iter()
                    .any(|o| matches!(o.operator.as_str(), "Tj" | "'" | "\"" | "TJ" | "Do"));
                return;
            }
            let a = &op.operands;
            match op.operator.as_str() {
                "Tf" => {
                    if let Some(Ok(name)) = a.first().map(Object::as_name) {
                        font = encodings
                            .entry(name.to_vec())
                            .or_insert_with(|| {
                                self.resource(scope, b"Font", name)
                                    .and_then(|(_, o)| o.as_dict().ok())
                                    .and_then(|f| {
                                        f.get_font_encoding_with_limit(self.doc, MAX_STREAM_BYTES)
                                            .ok()
                                    })
                                    .map(Rc::new)
                            })
                            .clone();
                    }
                }
                "q" => saved.push(font.clone()),
                "Q" => {
                    if let Some(f) = saved.pop() {
                        font = f;
                    }
                }
                "Td" | "TD" => {
                    if number(a.get(1)) != 0.0 {
                        self.newline();
                    } else if number(a.first()) != 0.0 {
                        self.space();
                    }
                }
                "Tm" => {
                    let y = number(a.get(5));
                    match self.last_y {
                        Some(last) if (last - y).abs() < 0.01 => self.space(),
                        _ => self.newline(),
                    }
                    self.last_y = Some(y);
                }
                "T*" => self.newline(),
                "ET" => self.space(),
                "Tj" | "'" | "\"" | "TJ" => {
                    self.text_op(op.operator.as_str(), a, font.as_deref());
                }
                "Do" => self.form(a, scope, font.clone()),
                _ => {}
            }
        }
    }

    fn text_op(&mut self, operator: &str, a: &[Object], encoding: Option<&Encoding>) {
        match operator {
            "Tj" => self.show(encoding, a.first()),
            "'" => {
                self.newline();
                self.show(encoding, a.first());
            }
            "\"" => {
                self.newline();
                self.show(encoding, a.get(2));
            }
            _ => {
                for item in a
                    .first()
                    .and_then(|o| o.as_array().ok())
                    .into_iter()
                    .flatten()
                {
                    match item {
                        Object::Integer(_) | Object::Real(_) => {
                            if number(Some(item)) <= -WORD_GAP {
                                self.space();
                            }
                        }
                        s => self.show(encoding, Some(s)),
                    }
                }
            }
        }
    }

    /// `Do`: a form `XObject`'s content, with its own resources before the caller's, in the
    /// caller's font until it sets its own.
    fn form(&mut self, a: &[Object], scope: &[&'a Dictionary], font: Option<Font<'a>>) {
        let Some(Ok(name)) = a.first().map(Object::as_name) else {
            return;
        };
        let Some((Some(id), obj)) = self.resource(scope, b"XObject", name) else {
            return;
        };
        let Ok(stream) = obj.as_stream() else {
            return;
        };
        let is_form = stream
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|s| s == b"Form");
        if !is_form || self.forms.contains(&id) || self.forms.len() >= MAX_FORM_DEPTH {
            return;
        }
        let data = if stream.dict.get(b"Filter").is_ok() {
            match stream.decompressed_content_with_limit(MAX_STREAM_BYTES) {
                Ok(data) => data,
                Err(_) => return,
            }
        } else {
            stream.content.clone()
        };
        let own = stream
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|r| self.deref(r))
            .and_then(|r| r.as_dict().ok());
        let mut inner: Vec<&'a Dictionary> = own.into_iter().collect();
        inner.extend_from_slice(scope);
        self.forms.push(id);
        self.space();
        self.run(&data, &inner, font);
        self.space();
        self.forms.pop();
    }
}

/// Shortens `s` to at most `max` bytes, at a character's start.
fn truncate_at_char(s: &mut String, max: usize) {
    s.truncate(s.floor_char_boundary(max));
}

/// NFKC (ligatures to their letters), control characters to spaces, one space between words,
/// no empty lines.
#[must_use]
pub fn tidy(s: &str) -> String {
    let s: String = s
        .nfkc()
        .map(|c| if c != '\n' && c.is_control() { ' ' } else { c })
        .collect();
    s.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
