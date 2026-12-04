//! Reads YAML into a tree that remembers line numbers, for helpful messages.
//!
//! Plain values are understood exactly as the editor's YAML library does. Shortcuts that make files
//! hard to follow (anchors, aliases, tags) are refused.

use saphyr::Scalar;
use saphyr_parser::{Event, Parser, ScalarStyle, ScanError, Span};

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub line: usize,
    pub kind: Kind,
    /// Where a plain value is written, so it can be changed without touching the rest.
    pub at: Src,
}

/// The bytes a value takes up in the file, quotes included, and how it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Src {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Lists, maps and values that were not written at all.
    #[default]
    None,
    Plain,
    Single,
    Double,
    /// `|` or `>`: the text starts on the next line.
    Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Seq(Vec<Node>),
    Map(Vec<Entry>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub line: usize,
    pub value: Node,
    /// Where the key is written.
    pub key_at: Src,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YamlError {
    pub line: usize,
    pub message: String,
}

const MAX_DEPTH: usize = 60;

pub fn parse(src: &str) -> Result<Node, YamlError> {
    // The parser counts characters; edits need bytes.
    let bytes = (!src.is_ascii()).then(|| src.char_indices().map(|(i, _)| i).chain([src.len()]).collect());
    let mut p = Builder { events: Parser::new_from_str(src), bytes };
    loop {
        match p.next()? {
            (Event::StreamStart | Event::DocumentStart(_) | Event::Nothing, _) => {}
            (Event::StreamEnd | Event::DocumentEnd, _) => return Ok(Node { line: 1, kind: Kind::Null, at: Src::default() }),
            (event, span) => {
                let root = p.node(event, span, 0)?;
                loop {
                    match p.next()? {
                        (Event::StreamEnd, _) => return Ok(root),
                        (Event::DocumentEnd | Event::Nothing, _) => {}
                        (_, span) => return Err(err(span, "Only one document per file, please. Remove the '---' line and what follows it.")),
                    }
                }
            }
        }
    }
}

fn err(span: Span, message: &str) -> YamlError {
    YamlError { line: span.start.line(), message: message.into() }
}

struct Builder<'a> {
    events: Parser<'a, saphyr_parser::StrInput<'a>>,
    /// The byte where each character starts, when they are not all one byte.
    bytes: Option<Vec<usize>>,
}

impl<'a> Builder<'a> {
    fn next(&mut self) -> Result<(Event<'a>, Span), YamlError> {
        match self.events.next() {
            Some(Ok(e)) => Ok(e),
            Some(Err(e)) => Err(explain(&e)),
            None => Ok((Event::StreamEnd, Span::default())),
        }
    }

    fn byte(&self, char_index: usize) -> usize {
        match &self.bytes {
            None => char_index,
            Some(b) => b.get(char_index).copied().unwrap_or_else(|| *b.last().unwrap_or(&0)),
        }
    }

    fn node(&mut self, event: Event<'a>, span: Span, depth: usize) -> Result<Node, YamlError> {
        if depth > MAX_DEPTH {
            return Err(err(span, "This is nested too deeply."));
        }
        let (anchor, tag) = match &event {
            Event::Scalar(_, _, a, t) => (*a, t.is_some()),
            Event::SequenceStart(a, t) | Event::MappingStart(a, t) => (*a, t.is_some()),
            _ => (0, false),
        };
        if tag {
            return Err(err(span, "A value can't start with '!'. Use 'unless:' instead of 'if:', or put the value in quotes."));
        }
        if anchor != 0 {
            return Err(err(span, "A value can't start with '&'. To reuse steps, make them an action. Otherwise put the value in quotes."));
        }
        let line = span.start.line();
        let mut at = Src { start: self.byte(span.start.index()), end: self.byte(span.end.index()), style: Style::None };
        let kind = match event {
            Event::Scalar(text, style, ..) => match Scalar::parse_from_cow_and_metadata(text, style, None) {
                Some(Scalar::Boolean(b)) => Kind::Bool(b),
                Some(Scalar::Integer(i)) => Kind::Int(i),
                Some(Scalar::FloatingPoint(f)) => Kind::Float(f.into_inner()),
                Some(Scalar::String(s)) => {
                    at.style = match style {
                        ScalarStyle::Plain => Style::Plain,
                        ScalarStyle::SingleQuoted => Style::Single,
                        ScalarStyle::DoubleQuoted => Style::Double,
                        ScalarStyle::Literal | ScalarStyle::Folded => Style::Block,
                    };
                    Kind::Str(s.into_owned())
                }
                Some(Scalar::Null) | None => Kind::Null,
            },
            Event::SequenceStart(..) => {
                let mut items = vec![];
                loop {
                    match self.next()? {
                        (Event::SequenceEnd, _) => break Kind::Seq(items),
                        (e, s) => items.push(self.node(e, s, depth + 1)?),
                    }
                }
            }
            Event::MappingStart(..) => {
                let mut entries: Vec<Entry> = vec![];
                loop {
                    let (e, s) = match self.next()? {
                        (Event::MappingEnd, _) => break Kind::Map(entries),
                        other => other,
                    };
                    let key = self.node(e, s, depth + 1)?;
                    let key_at = key.at;
                    let (key, line) = match key.as_text() {
                        Some(t) => (t, key.line),
                        None => return Err(err(s, "A setting's name must be plain text.")),
                    };
                    if let Some(first) = entries.iter().find(|o| o.key == key) {
                        return Err(YamlError { line, message: format!("'{key}' is written twice (first on line {}).", first.line) });
                    }
                    let (e, s) = self.next()?;
                    let value = self.node(e, s, depth + 1)?;
                    // An empty value sits on the next line for the parser; the key's line helps more.
                    let value = if value.kind == Kind::Null { Node { line, ..value } } else { value };
                    entries.push(Entry { key, line, value, key_at });
                }
            }
            Event::Alias(_) => return Err(err(span, "A value can't start with '*'. Put it in quotes.")),
            _ => Kind::Null,
        };
        Ok(Node { line, kind, at })
    }
}

/// Turns the parser's wording into advice.
fn explain(e: &ScanError) -> YamlError {
    let info = e.info();
    let has = |s: &str| info.contains(s);
    let message = if has("tabs disallowed") || has("tab cannot") {
        "Use spaces at the start of the line, not tabs.".into()
    } else if has("mapping values are not allowed") || has("illegal placement of ':'") {
        "There is a ': ' inside this text. Put the whole text in quotes.".into()
    } else if has("scanning a tag") || has("tag") && has("did not find") {
        "A value can't start with '!'. Use 'unless:' instead of 'if:', or put the value in quotes.".into()
    } else if has("unknown anchor") || has("anchor") || has("alias") {
        "A value can't start with '*' or '&'. Put it in quotes.".into()
    } else if has("flow mapping") || has("flow sequence") || has("flow-map") || has("flow collection") {
        "Something inside { } or [ ] isn't right. In there, a value with brackets, commas or ${ } needs quotes.".into()
    } else if has("expected '-' indicator") {
        "This line isn't lined up with the list above it. Every '- ' in a list starts in the same column.".into()
    } else if has("block mapping") || has("expected key") || has("simple key") {
        "This line isn't lined up with the lines above it, or a ':' is missing.".into()
    } else if has("ecursion limit") {
        "This is nested too deeply.".into()
    } else if has("quoted scalar") || has("quoted string") || has("end of stream") {
        "A quote or bracket isn't closed.".into()
    } else {
        let mut c = info.chars();
        c.next().map(|f| f.to_uppercase().chain(c).chain(['.']).collect()).unwrap_or_else(|| "This isn't valid YAML.".to_string())
    };
    YamlError { line: e.marker().line().max(1), message }
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        self.entries().iter().find(|e| e.key == key).map(|e| &e.value)
    }

    /// The settings of a map; nothing for anything else.
    pub fn entries(&self) -> &[Entry] {
        match &self.kind {
            Kind::Map(m) => m,
            _ => &[],
        }
    }

    /// The items of a list; nothing for anything else.
    pub fn items(&self) -> &[Node] {
        match &self.kind {
            Kind::Seq(v) => v,
            _ => &[],
        }
    }

    /// Plain values as text; None for lists, maps and empty values.
    pub fn as_text(&self) -> Option<String> {
        match &self.kind {
            Kind::Str(s) => Some(s.clone()),
            Kind::Int(i) => Some(i.to_string()),
            Kind::Float(f) => Some(f.to_string()),
            Kind::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }

    pub fn as_num(&self) -> Option<f64> {
        match self.kind {
            Kind::Int(i) => Some(i as f64),
            Kind::Float(f) if f.is_finite() => Some(f),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        self.kind == Kind::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(src: &str) -> (usize, String) {
        let e = parse(src).expect_err(src);
        (e.line, e.message)
    }

    #[test]
    fn values_mean_what_the_editor_thinks() {
        let n = parse("a: no\nb: on\nc: 12\nd: 1.10\ne: true\nf: ~\ng: '12'\nh: F4\ni: 12:30\nj: =x + 1\nk:\n").unwrap();
        let kinds: Vec<&Kind> = n.entries().iter().map(|e| &e.value.kind).collect();
        let s = |t: &str| Kind::Str(t.into());
        assert_eq!(kinds, [&s("no"), &s("on"), &Kind::Int(12), &Kind::Float(1.1), &Kind::Bool(true), &Kind::Null, &s("12"), &s("F4"), &s("12:30"), &s("=x + 1"), &Kind::Null]);
    }

    #[test]
    fn lines_are_remembered() {
        let n = parse("# comment\nname: x\nsteps:\n  - tap: a\n\n  - wait: 1\n  - if: b\n    do:\n      - stop\n").unwrap();
        let steps = n.get("steps").unwrap().items();
        assert_eq!(steps.iter().map(|s| s.line).collect::<Vec<_>>(), [4, 6, 7]);
        assert_eq!(steps[2].get("do").unwrap().items()[0].line, 9);
        assert_eq!(n.entries()[1].line, 3);
        // An empty value points at its own key, not at the line after it.
        let n = parse("steps:\n  - wait_still:\n  - wait: 1\n").unwrap();
        assert_eq!(n.get("steps").unwrap().items()[0].entries()[0].value.line, 2);
    }

    #[test]
    fn values_know_where_they_are_written() {
        let src = "# café\nsteps:\n  - tap: start   # é\n  - wait_for: [a, 'b''c', \"d\\\"e\"]\n  - repeat: 2\n    until: |\n      see(x)\n    do: [ { tap: é_x } ]\n";
        let n = parse(src).unwrap();
        let steps = n.get("steps").unwrap().items();
        let raw = |n: &Node| (&src[n.at.start..n.at.end], n.at.style);
        assert_eq!(raw(steps[0].get("tap").unwrap()), ("start", Style::Plain));
        let w = steps[1].get("wait_for").unwrap().items();
        assert_eq!([raw(&w[0]), raw(&w[1]), raw(&w[2])], [("a", Style::Plain), ("'b''c'", Style::Single), ("\"d\\\"e\"", Style::Double)]);
        assert_eq!(raw(steps[2].get("until").unwrap()).1, Style::Block);
        assert!(raw(steps[2].get("until").unwrap()).0.starts_with("see(x)\n"));
        assert_eq!(raw(steps[2].get("do").unwrap().items()[0].get("tap").unwrap()), ("é_x", Style::Plain));
        let key = &steps[0].entries()[0];
        assert_eq!(&src[key.key_at.start..key.key_at.end], "tap");
        // Numbers and lists are not text, so they are never changed.
        assert_eq!(steps[2].get("repeat").unwrap().at.style, Style::None);
    }

    #[test]
    fn empty_files_are_fine() {
        for src in ["", "\n\n", "# only a comment\n", "---\n"] {
            assert!(parse(src).unwrap().is_null(), "{src:?}");
        }
    }

    #[test]
    fn mistakes_get_advice() {
        for (src, line, hint) in [
            ("a:\n\t- x\n", 2, "not tabs"),
            ("steps:\n  - stop: Out: of AP\n", 2, "in quotes"),
            ("steps:\n  - if: !see(x)\n", 2, "unless"),
            ("steps:\n  - if: !see\n", 2, "unless"),
            ("steps:\n  - tap: a\n   - tap: b\n", 3, "lined up"),
            ("steps:\n  - set: { t: ${x} }\n", 2, "needs quotes"),
            ("steps:\n  - skill: { at: s[1] }\n", 2, "needs quotes"),
            ("a: 1\nb: 2\na: 3\n", 3, "written twice (first on line 1)"),
            ("a: &k 1\n", 1, "'&'"),
            ("a: *k\n", 1, "'*'"),
            ("a: 1\n---\nb: 2\n", 2, "one document"),
            ("a: \"open\nb: 1\n", 1, "isn't closed"),
        ] {
            let (l, m) = bad(src);
            assert!(m.contains(hint), "{src:?} said: {m}");
            assert!(l.abs_diff(line) <= 1, "{src:?} said line {l}");
        }
    }

    #[test]
    fn very_deep_nesting_is_refused_not_a_crash() {
        assert!(bad(&format!("{}{}", "[".repeat(500), "]".repeat(500))).1.contains("nested too deeply"));
        bad(&"[".repeat(100_000));
        bad(&"- ".repeat(100_000));
        assert!(parse(&format!("a: {}{}", "[".repeat(20), "]".repeat(20))).is_ok());
    }
}
