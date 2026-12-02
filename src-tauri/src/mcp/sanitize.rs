//! Output hygiene for mail content returned to the agent (prompt injection, ASCII smuggling,
//! hidden text, unbounded fields). Every mail-derived string goes through these helpers.

use std::sync::LazyLock;

use regex::Regex;

use crate::mbox::Address;
use crate::state::is_invisible_format_char;

/// Maximum length (characters) of one header field (subject, display name, label…).
pub const MAX_HEADER_CHARS: usize = 1000;
/// Maximum length (characters) of one formatted address (`Name <addr>`).
pub const MAX_ADDRESS_CHARS: usize = 320;
/// Maximum number of entries of an address list (`to`, `cc`), with a `*_more` count beyond.
pub const MAX_ADDRESSES: usize = 50;
/// Maximum number of labels of a message or a mailbox, with a `labels_more` count beyond.
pub const MAX_LABELS: usize = 100;
/// Maximum length (characters) of a snippet.
pub const MAX_SNIPPET_CHARS: usize = 200;

/// Flag set on a message whose returned text lost invisible or smuggling characters.
pub const FLAG_INVISIBLE_REMOVED: &str = "invisible_chars_removed";
/// Flag set on a message whose HTML hides text with CSS.
pub const FLAG_HIDDEN_HTML: &str = "hidden_html_suspected";

/// Characters that are invisible to the user but readable by a model (ASCII smuggling): Unicode
/// tag characters and the variation selectors supplement, on top of the format characters of
/// [`is_invisible_format_char`].
fn is_smuggling_char(c: char) -> bool {
    is_invisible_format_char(c)
        || matches!(c, '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Accumulates the per-message flags while its strings are sanitised.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Hygiene {
    pub invisible_removed: bool,
}

impl Hygiene {
    /// Multi-line text (body): control characters dropped except `\n` and `\t`, `\r` dropped,
    /// U+2028 / U+2029 mapped to `\n`, invisible and smuggling characters dropped.
    pub fn text(&mut self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '\n' | '\t' => out.push(c),
                '\u{2028}' | '\u{2029}' => out.push('\n'),
                '\r' => {}
                c if c.is_control() => self.invisible_removed = true,
                c if is_smuggling_char(c) => self.invisible_removed = true,
                c => out.push(c),
            }
        }
        out
    }

    /// Single-line field (subject, name, label): like [`Hygiene::text`], then line breaks and
    /// tabs become spaces, runs of spaces collapse, edges trimmed, at most `max` characters.
    pub fn line(&mut self, s: &str, max: usize) -> String {
        let text = self.text(s);
        let mut out = String::with_capacity(text.len());
        let mut last_space = false;
        for c in text.chars() {
            let c = if c == '\n' || c == '\t' { ' ' } else { c };
            if c == ' ' {
                if !last_space && !out.is_empty() {
                    out.push(' ');
                }
                last_space = true;
            } else {
                out.push(c);
                last_space = false;
            }
        }
        truncate_chars(out.trim_end(), max).0
    }

    /// `Name <addr>`, or the bare address / name.
    pub fn address(&mut self, a: &Address) -> String {
        let name = a
            .name
            .as_deref()
            .map(|n| self.line(n, MAX_ADDRESS_CHARS))
            .filter(|n| !n.is_empty());
        let addr = a
            .address
            .as_deref()
            .map(|n| self.line(n, MAX_ADDRESS_CHARS))
            .filter(|n| !n.is_empty());
        let formatted = match (name, addr) {
            (Some(name), Some(addr)) if name != addr => format!("{name} <{addr}>"),
            (_, Some(addr)) => addr,
            (Some(name), None) => name,
            (None, None) => String::new(),
        };
        truncate_chars(&formatted, MAX_ADDRESS_CHARS).0
    }

    /// At most [`MAX_ADDRESSES`] formatted addresses, plus the number of omitted ones.
    pub fn addresses(&mut self, list: &[Address]) -> (Vec<String>, usize) {
        let out: Vec<String> = list
            .iter()
            .take(MAX_ADDRESSES)
            .map(|a| self.address(a))
            .filter(|a| !a.is_empty())
            .collect();
        (out, list.len().saturating_sub(MAX_ADDRESSES))
    }

    /// At most [`MAX_LABELS`] labels, plus the number of omitted ones.
    pub fn labels(&mut self, labels: &[String]) -> (Vec<String>, usize) {
        let out = labels
            .iter()
            .take(MAX_LABELS)
            .map(|l| self.line(l, MAX_HEADER_CHARS))
            .filter(|l| !l.is_empty())
            .collect();
        (out, labels.len().saturating_sub(MAX_LABELS))
    }

    /// Snippet or preview of the index (HTML-escaped, `<b>` highlights): tags dropped,
    /// entities decoded, sanitised as one line, at most [`MAX_SNIPPET_CHARS`].
    pub fn snippet(&mut self, escaped: &str) -> String {
        let without_tags = escaped.replace("<b>", "").replace("</b>", "");
        let decoded = html_escape::decode_html_entities(&without_tags);
        self.line(&decoded, MAX_SNIPPET_CHARS)
    }
}

/// `s` cut at `max` characters; `true` if something was cut.
pub fn truncate_chars(s: &str, max: usize) -> (String, bool) {
    match s.char_indices().nth(max) {
        Some((end, _)) => (s.get(..end).unwrap_or_default().to_string(), true),
        None => (s.to_string(), false),
    }
}

/// Number of characters of `s`.
pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

static HIDDEN_CSS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)display\s*:\s*none|visibility\s*:\s*hidden|(?:font-size|opacity|max-height)\s*:\s*0+(?:\.0+)?(?:px|pt|em|rem|%)?\s*(?:[;}'\x22!]|$)",
    )
    .inspect_err(|e| log::error!("hidden CSS pattern: {e}"))
    .ok()
});

/// Cheap detection of text hidden with CSS in the HTML the user sees (`display:none`,
/// `visibility:hidden`, `font-size:0`, `opacity:0`, `max-height:0`): such text still reaches the
/// plain text given to the agent.
pub fn hidden_html_suspected(html: &str) -> bool {
    HIDDEN_CSS.as_ref().is_some_and(|re| re.is_match(html))
}

/// Query for the audit log: at most 200 characters, control characters dropped.
pub fn audit_query(query: &str) -> String {
    let cleaned: String = query.chars().filter(|c| !c.is_control()).collect();
    truncate_chars(&cleaned, 200).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invisible_and_smuggling_characters_are_dropped_and_flagged() {
        let mut h = Hygiene::default();
        let smuggled = "Pay\u{E0049}\u{E0047}\u{E004E}now\u{200B}\u{202E}\u{E0100}\u{7}!";
        assert_eq!(h.text(smuggled), "Paynow!");
        assert!(h.invisible_removed);
        let mut clean = Hygiene::default();
        assert_eq!(clean.text("line 1\r\nline\t2\u{2028}3"), "line 1\nline\t2\n3");
        assert!(!clean.invisible_removed);
    }

    #[test]
    fn lines_are_single_line_and_bounded() {
        let mut h = Hygiene::default();
        assert_eq!(h.line("  Re:\n  hello\t world  ", 100), "Re: hello world");
        assert_eq!(h.line(&"é".repeat(2000), MAX_HEADER_CHARS).chars().count(), 1000);
    }

    #[test]
    fn addresses_are_formatted_and_capped() {
        let mut h = Hygiene::default();
        let alice = Address {
            name: Some("Alice\u{200B} Doe".into()),
            address: Some("alice@example.com".into()),
        };
        assert_eq!(h.address(&alice), "Alice Doe <alice@example.com>");
        assert!(h.invisible_removed);
        let bare = Address {
            name: None,
            address: Some("bob@example.com".into()),
        };
        assert_eq!(h.address(&bare), "bob@example.com");
        let many = vec![bare; 60];
        let (list, more) = h.addresses(&many);
        assert_eq!((list.len(), more), (50, 10));
    }

    #[test]
    fn snippets_lose_their_markup_and_entities() {
        let mut h = Hygiene::default();
        assert_eq!(
            h.snippet("Tom &amp; Jerry &lt;3 <b>invoice</b> &quot;due&quot;"),
            "Tom & Jerry <3 invoice \"due\""
        );
        assert_eq!(h.snippet(&"a".repeat(500)).len(), MAX_SNIPPET_CHARS);
    }

    #[test]
    fn hidden_css_is_detected() {
        for html in [
            "<div style=\"display:none\">x</div>",
            "<span style='font-size: 0px;'>x</span>",
            "<p style=\"opacity:0\">x</p>",
            "<p style=\"VISIBILITY : hidden\">x</p>",
            "<div style=\"max-height:0;overflow:hidden\">x</div>",
        ] {
            assert!(hidden_html_suspected(html), "{html}");
        }
        for html in ["<p style=\"font-size:0.9em\">x</p>", "<p style=\"opacity:0.5\">x</p>", "<p>display none</p>"] {
            assert!(!hidden_html_suspected(html), "{html}");
        }
    }

    #[test]
    fn audit_query_is_bounded_without_controls() {
        assert_eq!(audit_query("from:a\nb"), "from:ab");
        assert_eq!(audit_query(&"x".repeat(500)).len(), 200);
    }
}
