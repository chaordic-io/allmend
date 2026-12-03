// SPDX-License-Identifier: AGPL-3.0-or-later
//! The PDF extractor (`vault_core::pdf::extract`, R-3.2.48) for the web build: a module of its
//! own, loaded only into the worker that reads PDFs and only when a vault has PDFs, with its
//! memory capped (`build.rs`). It answers in the helper's line protocol
//! (`vault_core::pdf::protocol`), so the worker hands the core the same lines the desktop's
//! helper process writes.

use vault_core::pdf::extract::{OpenError, Pdf, open};
use vault_core::pdf::protocol::Line;

/// An opened PDF.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
#[derive(Debug)]
pub struct PdfDoc {
    pdf: Pdf,
}

/// Opens a PDF: the document, or the line of its state (`encrypted`, `unreadable`) as the
/// error.
///
/// # Errors
/// The state line when the document can't be read.
pub fn open_doc(bytes: &[u8]) -> Result<PdfDoc, String> {
    match open(bytes) {
        Ok(pdf) => Ok(PdfDoc { pdf }),
        Err(OpenError::Encrypted) => Err(Line::Encrypted.to_json()),
        Err(OpenError::Unreadable) => Err(Line::Unreadable.to_json()),
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
impl PdfDoc {
    /// How many pages it has.
    #[must_use]
    pub fn pages(&self) -> u32 {
        self.pdf.pages()
    }

    /// The line that says it is open (`{"open":true,"pages":N}`).
    #[must_use]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(js_name = openLine))]
    pub fn open_line(&self) -> String {
        Line::Open {
            pages: self.pdf.pages(),
        }
        .to_json()
    }

    /// The line of page `page` (1-based): its text, and whether it was cut short at the page's
    /// cap.
    #[must_use]
    pub fn page(&self, page: u32) -> String {
        let read = self.pdf.page(page);
        Line::Page {
            page,
            text: read.text,
            cut: read.cut,
        }
        .to_json()
    }

    /// The last line (`{"done":true,"pages":N}`).
    #[must_use]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(js_name = doneLine))]
    pub fn done_line(&self) -> String {
        Line::Done {
            pages: self.pdf.pages(),
        }
        .to_json()
    }
}

/// `openPdf`: [`open_doc`] for JavaScript; the state line is thrown as a string.
///
/// # Errors
/// The state line when the document can't be read.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = openPdf)]
pub fn open_pdf(bytes: &[u8]) -> Result<PdfDoc, wasm_bindgen::JsValue> {
    open_doc(bytes).map_err(|line| wasm_bindgen::JsValue::from_str(&line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vault_core::pdf::protocol::parse;

    #[test]
    fn r_3_2_48_the_worker_s_lines_are_the_helper_s() {
        let doc =
            open_doc(&test_support::pdf::corpus("simple.pdf")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(doc.pages(), 3);
        assert_eq!(
            parse(doc.open_line().as_bytes()),
            Some(Line::Open { pages: 3 })
        );
        assert_eq!(
            parse(doc.page(3).as_bytes()),
            Some(Line::Page {
                page: 3,
                text: "Page three: the zebra crossing contract.".into(),
                cut: false,
            })
        );
        assert_eq!(
            parse(doc.done_line().as_bytes()),
            Some(Line::Done { pages: 3 })
        );
        assert_eq!(
            open_doc(&test_support::pdf::corpus("encrypted-user.pdf")).map(|d| d.pages()),
            Err(Line::Encrypted.to_json())
        );
        assert_eq!(
            open_doc(b"nothing").map(|d| d.pages()),
            Err(Line::Unreadable.to_json())
        );
    }
}
