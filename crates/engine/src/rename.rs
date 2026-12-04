//! Changes the name of an image, point or area inside single values, and puts the changed values
//! back into a file without touching anything else in it (comments, spacing, other values).
//!
//! Which values use names is decided by the checker (script.rs), which reads files the same way a
//! run does. This file only knows how each kind of value holds a name.

use crate::yaml::{Src, Style};

/// How a value uses names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// The value is one name: `wait_for: victory`.
    Name,
    /// A name with positions, or a formula: `tap: skill[1][2]`.
    Target,
    /// A formula: `until: see(victory)`. Names are words in it.
    Formula,
    /// A text with `${formula}` parts.
    Text,
}

impl Use {
    pub fn apply(self, text: &str, from: &str, to: &str) -> String {
        match self {
            Use::Name => word(text, from, to),
            Use::Target => target(text, from, to),
            Use::Formula => formula(text, from, to),
            Use::Text => in_text(text, from, to),
        }
    }
}

/// A value that uses the old name.
#[derive(Clone, Debug)]
pub struct Spot {
    pub at: Src,
    pub how: Use,
    /// The value as it was read, without quotes.
    pub value: String,
}

fn word(text: &str, from: &str, to: &str) -> String {
    if text.trim() == from { text.replacen(from, to, 1) } else { text.to_string() }
}

/// `name`, `name[formula][formula]` or `=formula`, as the checker reads targets.
fn target(text: &str, from: &str, to: &str) -> String {
    let lead = text.len() - text.trim_start().len();
    let (space, body) = text.split_at(lead);
    if let Some(f) = body.strip_prefix('=') {
        return format!("{space}={}", formula(f, from, to));
    }
    let cut = body.find('[').unwrap_or(body.len());
    let mut out = format!("{space}{}", word(&body[..cut], from, to));
    let mut rest = &body[cut..];
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        // Formulas may hold brackets themselves.
        let mut depth = 0;
        let end = rest[i..].char_indices().find_map(|(k, c)| {
            depth += (c == '[') as i32 - (c == ']') as i32;
            (depth == 0).then_some(i + k)
        });
        let Some(end) = end else { break };
        out.push('[');
        out.push_str(&formula(&rest[i + 1..end], from, to));
        out.push(']');
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Renames the word `from` in a formula. Text in quotes changes only when it is exactly the
/// name, since formulas may give names as text: `if see(a) { "boss" } else { "next" }`. Function
/// calls (`from(…)`) and properties (`x.from`) keep their names.
pub fn formula(text: &str, from: &str, to: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut i = 0;
    let swap = |out: &mut String, copied: &mut usize, start: usize, end: usize| {
        out.push_str(&text[*copied..start]);
        out.push_str(to);
        *copied = end;
    };
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            i = text[i..].find('\n').map_or(b.len(), |n| i + n);
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i = text[i + 2..].find("*/").map_or(b.len(), |n| i + 4 + n);
        } else if matches!(c, b'"' | b'`' | b'\'') {
            let mut j = i + 1;
            while j < b.len() && b[j] != c {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let end = j.min(b.len());
            if c != b'\'' && text.get(i + 1..end) == Some(from) {
                swap(&mut out, &mut copied, i + 1, end);
            }
            i = end + 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let before = text[..start].trim_end().bytes().last();
            let after = text[i..].trim_start().bytes().next();
            if &text[start..i] == from && before != Some(b'.') && after != Some(b'(') {
                swap(&mut out, &mut copied, start, i);
            }
        } else if c.is_ascii_digit() {
            // 1e5 or 0x1f are numbers, not names.
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out.push_str(&text[copied.min(text.len())..]);
    out
}

/// The `${formula}` parts of a text, read as the checker does: each ends at the first }.
fn in_text(t: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find("${") {
        let Some(end) = rest[i..].find('}') else { break };
        out.push_str(&rest[..i + 2]);
        out.push_str(&formula(&rest[i + 2..i + end], from, to));
        out.push('}');
        rest = &rest[i + end + 1..];
    }
    out.push_str(rest);
    out
}

fn double_quoted(t: &str) -> String {
    let mut out = String::from('"');
    for c in t.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The file with each found value changed. Values keep their quotes; everything else stays as it
/// was, byte for byte.
pub fn apply(src: &str, found: &[&Spot], from: &str, to: &str) -> String {
    let mut found: Vec<&Spot> = found.to_vec();
    found.sort_by_key(|f| f.at.start);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for f in found {
        let (start, end) = (f.at.start, f.at.end);
        let Some(raw) = src.get(start..end).filter(|_| start >= copied) else { continue };
        let quoted = |q: char| raw.len() >= 2 && raw.starts_with(q) && raw.ends_with(q);
        let new = match f.at.style {
            // The written text is the value, give or take line breaks and indents, which names
            // and formulas never span.
            Style::Plain | Style::Block => f.how.apply(raw, from, to),
            Style::Single if quoted('\'') => {
                let inner = &raw[1..raw.len() - 1];
                let v = if inner == f.value { f.how.apply(inner, from, to) } else { f.how.apply(&f.value, from, to).replace('\'', "''") };
                format!("'{v}'")
            }
            Style::Double if quoted('"') => {
                let inner = &raw[1..raw.len() - 1];
                if inner == f.value { format!("\"{}\"", f.how.apply(inner, from, to)) } else { double_quoted(&f.how.apply(&f.value, from, to)) }
            }
            _ => continue,
        };
        out.push_str(&src[copied..start]);
        out.push_str(&new);
        copied = end;
    }
    out.push_str(&src[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_change_only_the_name() {
        let f = |t: &str| formula(t, "boss", "dragon");
        assert_eq!(f("see(boss) && count(boss) > 1"), "see(dragon) && count(dragon) > 1");
        assert_eq!(f("see(bossy) || see(big_boss) || boss2 > 1"), "see(bossy) || see(big_boss) || boss2 > 1");
        assert_eq!(f(r#"if see(a) { "boss" } else { "boss is here" }"#), r#"if see(a) { "dragon" } else { "boss is here" }"#);
        assert_eq!(f("x.boss + boss(1) + 'b'"), "x.boss + boss(1) + 'b'", "properties, calls and characters stay");
        assert_eq!(f("see(boss) // boss\n/* boss */ + boss"), "see(dragon) // boss\n/* boss */ + dragon");
        assert_eq!(f(r#""a\"boss" + boss"#), r#""a\"boss" + dragon"#);
        assert_eq!(f("1boss + 0xboss"), "1boss + 0xboss");
        assert_eq!(f("café + boss"), "café + dragon");
        assert_eq!(f("\"open"), "\"open");
    }

    #[test]
    fn targets_and_texts() {
        let t = |s: &str| target(s, "card", "slot");
        assert_eq!(t("card"), "slot");
        assert_eq!(t(" card[1][count(card)] "), " slot[1][count(slot)] ");
        assert_eq!(t("card[a[1]]"), "slot[a[1]]");
        assert_eq!(t("=if see(x) { card } else { exit }"), "=if see(x) { slot } else { exit }");
        assert_eq!(t("cards[1]"), "cards[1]");
        assert_eq!(t("card[1"), "slot[1");
        assert_eq!(in_text("Got ${count(card)} card, ${x}", "card", "slot"), "Got ${count(slot)} card, ${x}");
        assert_eq!(word("  card ", "card", "slot"), "  slot ");
        assert_eq!(word("cards", "card", "slot"), "cards");
    }

    #[test]
    fn quotes_stay_as_they_were() {
        let src = "a: boss # boss\nb: 'boss'\nc: \"=see(boss) && x == \\\"y\\\"\"\nd: '=see(boss) && x == ''y'''\n";
        let n = crate::yaml::parse(src).unwrap();
        let found: Vec<Spot> = ["a", "b", "c", "d"]
            .iter()
            .map(|k| {
                let v = n.get(k).unwrap();
                Spot { at: v.at, how: if *k < "c" { Use::Name } else { Use::Formula }, value: v.as_text().unwrap() }
            })
            .collect();
        let out = apply(src, &found.iter().collect::<Vec<_>>(), "boss", "dragon");
        assert_eq!(out, "a: dragon # boss\nb: 'dragon'\nc: \"=see(dragon) && x == \\\"y\\\"\"\nd: '=see(dragon) && x == ''y'''\n");
        let again = crate::yaml::parse(&out).unwrap();
        assert_eq!(again.get("c").unwrap().as_text().unwrap(), "=see(dragon) && x == \"y\"");
        assert_eq!(again.get("d").unwrap().as_text().unwrap(), "=see(dragon) && x == 'y'");
    }
}
