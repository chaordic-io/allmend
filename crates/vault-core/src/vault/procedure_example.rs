// SPDX-License-Identifier: AGPL-3.0-or-later
//! The example procedure "New procedure" writes (R-3.1.90; docs/proposals/procedure-guidance.md
//! §3.2): a runnable worked example (an input, relative dates, a decision with an option that
//! branches and one that only records the choice, a step after the decision, and the section),
//! written for each of the twelve launch locales. The texts are data, one Markdown file per locale
//! under `procedure_example/`, chosen by locale tag as the starter templates are (R-3.1.88), so a
//! locale is a row here and never a branch (E4).
//!
//! A file holds the note's frontmatter (`type: procedure` and the locale's `inputs:`) and its body
//! after the title; [`procedure_example`] puts `# <title>` between them, as `create_note` writes a
//! note's title (R-3.10.15).

use super::starter::locale_row;

/// One locale's example: the locale as the app names its catalogue and the file's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcedureExample {
    /// The locale (`en-US`, `fr-FR`, `sv`).
    pub locale: &'static str,
    /// The frontmatter and the body after the title, LF line endings.
    pub text: &'static str,
}

/// An example from its locale, its text read from `procedure_example/<locale>.md`.
macro_rules! example {
    ($locale:literal) => {
        ProcedureExample {
            locale: $locale,
            text: include_str!(concat!("procedure_example/", $locale, ".md")),
        }
    };
}

/// Every locale's example, in the app's order of locales (the starter sets'); en-US, the first,
/// is the fallback.
pub static PROCEDURE_EXAMPLES: [ProcedureExample; 12] = [
    example!("en-US"),
    example!("en-GB"),
    example!("de-DE"),
    example!("de-CH"),
    example!("fr-FR"),
    example!("it-IT"),
    example!("es-ES"),
    example!("nl-NL"),
    example!("sv"),
    example!("da"),
    example!("nb"),
    example!("fi"),
];

/// The example a locale tag picks (R-3.1.90): as a starter set is picked (R-3.1.88), the same
/// language and region, else that language's first, else en-US.
#[must_use]
pub fn procedure_example_for(tag: &str) -> &'static ProcedureExample {
    &PROCEDURE_EXAMPLES[locale_row(tag, &PROCEDURE_EXAMPLES.map(|e| e.locale))]
}

/// The closing fence of the example's frontmatter.
const FENCE: &str = "\n---\n";

/// The note "New procedure" writes for `title` in the language `tag` picks (R-3.1.90): the
/// example's frontmatter, `# <title>`, a blank line, and the example's body.
#[must_use]
pub fn procedure_example(tag: &str, title: &str) -> String {
    let text = procedure_example_for(tag).text;
    // Every file has a frontmatter (a test pins it); without one the title goes first.
    let (frontmatter, body) = text
        .find(FENCE)
        .map_or(("", text), |at| text.split_at(at + FENCE.len()));
    format!("{frontmatter}# {title}\n\n{body}")
}

#[cfg(test)]
mod tests;
