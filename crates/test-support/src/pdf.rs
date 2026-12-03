// SPDX-License-Identifier: AGPL-3.0-or-later
//! PDFs for tests (R-3.2.48): the golden corpus's folder, and PDFs built object by object for
//! what is too large or too hostile to keep as files (a thousand pages, a page that inflates to
//! hundreds of megabytes, a page whose content takes long to read).

use std::io::Write;
use std::path::PathBuf;

/// The golden corpus: `crates/vault-core/tests/pdf/`, with `expected.json`.
#[must_use]
pub fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../vault-core/tests/pdf")
}

/// A corpus file's bytes.
///
/// # Panics
/// When the file is missing.
#[must_use]
pub fn corpus(name: &str) -> Vec<u8> {
    std::fs::read(corpus_dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A PDF of `objects` (object `i + 1` is `objects[i]`; object 1 is the catalog) with a correct
/// cross-reference table.
#[must_use]
pub fn document(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// A stream object of `data`, `extra` added to its dictionary.
#[must_use]
pub fn stream(data: &[u8], extra: &str) -> Vec<u8> {
    let mut out = format!("<< /Length {}{extra} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

/// `data` compressed with zlib (`FlateDecode`).
///
/// # Panics
/// Never in practice (writing to memory).
#[must_use]
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    e.write_all(data).unwrap_or_else(|e| panic!("{e}"));
    e.finish().unwrap_or_else(|e| panic!("{e}"))
}

/// A PDF string literal of `s` (parentheses and backslashes escaped).
fn literal(s: &str) -> String {
    let escaped = s
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    format!("({escaped})")
}

/// A content stream showing `lines` in Helvetica, one under the other.
#[must_use]
pub fn text_content(lines: &[&str]) -> Vec<u8> {
    let mut ops = String::from("BT /F1 12 Tf 16 TL 72 760 Td ");
    for l in lines {
        ops.push_str(&literal(l));
        ops.push_str(" Tj T* ");
    }
    ops.push_str("ET");
    ops.into_bytes()
}

/// A PDF whose pages have the given content streams (each stream object as given, so a page's
/// content can be compressed or hostile), all with Helvetica as `/F1`.
#[must_use]
pub fn pages_of(contents: Vec<Vec<u8>>) -> Vec<u8> {
    let n = contents.len();
    let font = 3 + 2 * n;
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes(),
    ];
    for (i, content) in contents.into_iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font} 0 R >> >> /Contents {} 0 R >>",
                4 + 2 * i
            )
            .into_bytes(),
        );
        objects.push(content);
    }
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    document(&objects)
}

/// A PDF with one page per text, each page's text shown as one line.
#[must_use]
pub fn text_pdf(pages: &[&str]) -> Vec<u8> {
    pages_of(
        pages
            .iter()
            .map(|t| stream(&text_content(&[t]), ""))
            .collect(),
    )
}

/// The 1,000-page manual: page `n` reads "Page n of the long manual: marker0nnn".
#[must_use]
pub fn long_pdf(pages: u32) -> Vec<u8> {
    let texts: Vec<String> = (1..=pages)
        .map(|n| format!("Page {n} of the long manual: marker{n:04}"))
        .collect();
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    text_pdf(&refs)
}

/// A page whose compressed content inflates to `inflated` bytes of spaces (a flate bomb)
/// followed by text reading "inside the bomb", then a page reading "after the bomb page". A
/// reader that ignores the inflate limit sees "inside the bomb" on the first page; one that keeps
/// it sees no text there.
#[must_use]
pub fn bomb_pdf(inflated: usize) -> Vec<u8> {
    let mut content = vec![b' '; inflated];
    content.extend_from_slice(&text_content(&["inside the bomb"]));
    pages_of(vec![
        stream(&deflate(&content), " /Filter /FlateDecode"),
        stream(&text_content(&["after the bomb page"]), ""),
    ])
}

/// A page that draws one small compressed form `XObject` `draws` times, the form showing
/// `lines` lines of 100 letters (a few bytes compressed, far more text drawn), then a page
/// reading "after the flood page": text that grows by repetition, not by inflating.
#[must_use]
pub fn form_flood_pdf(lines: usize, draws: usize) -> Vec<u8> {
    let line = "flood".repeat(20);
    let texts = vec![line.as_str(); lines];
    let form = deflate(&text_content(&texts));
    let flood = "/F0 Do ".repeat(draws);
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 7 0 R >> /XObject << /F0 8 0 R >> >> /Contents 4 0 R >>".to_vec(),
        stream(flood.as_bytes(), ""),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>".to_vec(),
        stream(&text_content(&["after the flood page"]), ""),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
        stream(
            &form,
            " /Type /XObject /Subtype /Form /BBox [0 0 595 842] /Filter /FlateDecode",
        ),
    ];
    document(&objects)
}

/// A first page reading "before the slow page", a page whose content is `ops` text-position
/// operators (slow to read in full), and a last page reading "after the slow page".
#[must_use]
pub fn slow_pdf(ops: usize) -> Vec<u8> {
    let mut slow = String::from("BT /F1 12 Tf ");
    for _ in 0..ops {
        slow.push_str("1 0 Td (x) Tj ");
    }
    slow.push_str("ET");
    pages_of(vec![
        stream(&text_content(&["before the slow page"]), ""),
        stream(&deflate(slow.as_bytes()), " /Filter /FlateDecode"),
        stream(&text_content(&["after the slow page"]), ""),
    ])
}

/// A page whose content nests arrays `depth` deep after its text, then a normal page.
#[must_use]
pub fn deep_pdf(depth: usize) -> Vec<u8> {
    let mut deep = b"BT /F1 12 Tf 72 760 Td (deep page) Tj ET ".to_vec();
    deep.extend(std::iter::repeat_n(b'[', depth));
    deep.extend(std::iter::repeat_n(b']', depth));
    pages_of(vec![
        stream(&deep, ""),
        stream(&text_content(&["after the deep page"]), ""),
    ])
}
