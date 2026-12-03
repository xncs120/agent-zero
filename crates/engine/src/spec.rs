//! Every built-in step, described once. The checker uses this to know which settings a step has,
//! and the editor builds its forms from it.

use serde::Serialize;

/// What kind of value a setting takes, which decides its form in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    None,
    /// An image, point or area, possibly with a position: `skill[1][2]`.
    Target,
    Images,
    Area,
    /// Images to choose from, in order. An item may be a list: all of them must show.
    Names,
    Number,
    Seconds,
    Formula,
    Text,
    Key,
    YesNo,
    /// Names with values.
    Vars,
    /// Another script of this game.
    Script,
    Choice,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Setting {
    pub key: &'static str,
    pub title: &'static str,
    pub kind: Field,
    /// Shown as a hint in the form. Empty when there is none.
    pub default: &'static str,
    pub options: &'static [&'static str],
}

/// Steps inside a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Body {
    No,
    Steps,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct StepSpec {
    pub name: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub help: &'static str,
    /// The value written right after the step's name.
    pub main: Setting,
    pub extra: &'static [Setting],
    pub body: Body,
}

const fn set(key: &'static str, title: &'static str, kind: Field, default: &'static str) -> Setting {
    Setting { key, title, kind, default, options: &[] }
}
const TIMEOUT: Setting = set("timeout", "Wait at most (seconds)", Field::Seconds, "10");
const OPTIONAL: Setting = set("optional", "Carry on if it never shows", Field::YesNo, "no");
const PATIENT: Setting = set("optional", "Carry on when the time is up", Field::YesNo, "no");
const NOTHING: Setting = set("", "", Field::None, "");
const UNTIL: Setting = set("until", "Stop early when", Field::Formula, "");

pub const STEPS: &[StepSpec] = &[
    StepSpec { name: "tap", title: "Tap", group: "Act", help: "Waits for an image and taps it, or taps a point or area right away.", main: set("", "What", Field::Target, ""), extra: &[TIMEOUT, OPTIONAL], body: Body::No },
    StepSpec { name: "hold", title: "Hold", group: "Act", help: "Presses and holds.", main: set("", "What", Field::Target, ""), extra: &[set("seconds", "Seconds", Field::Seconds, "1"), TIMEOUT, OPTIONAL], body: Body::No },
    StepSpec {
        name: "swipe",
        title: "Swipe",
        group: "Act",
        help: "Swipes across an area, or from one point to another.",
        main: set("", "Area or start", Field::Target, ""),
        extra: &[
            set("to", "End", Field::Target, ""),
            Setting { options: &["up", "down", "left", "right"], ..set("dir", "Direction across the area", Field::Choice, "up") },
            set("seconds", "Seconds", Field::Seconds, "0.5"),
        ],
        body: Body::No,
    },
    StepSpec { name: "key", title: "Press key", group: "Act", help: "Presses a key. On a phone only back and home work.", main: set("", "Key", Field::Key, ""), extra: &[set("seconds", "Hold (seconds)", Field::Seconds, "0.07")], body: Body::No },
    StepSpec { name: "wait", title: "Wait", group: "Wait", help: "Does nothing for a while.", main: set("", "Seconds", Field::Seconds, ""), extra: &[], body: Body::No },
    StepSpec { name: "wait_for", title: "Wait until it shows", group: "Wait", help: "Waits until one of the images shows.", main: set("", "Images", Field::Images, ""), extra: &[TIMEOUT, PATIENT], body: Body::No },
    StepSpec { name: "wait_gone", title: "Wait until it's gone", group: "Wait", help: "Waits until none of the images show.", main: set("", "Images", Field::Images, ""), extra: &[TIMEOUT, PATIENT], body: Body::No },
    StepSpec { name: "wait_still", title: "Wait until nothing moves", group: "Wait", help: "Waits until the screen, or an area of it, stops changing.", main: set("", "Area (empty: whole screen)", Field::Area, ""), extra: &[set("seconds", "Still for (seconds)", Field::Seconds, "1"), TIMEOUT, PATIENT], body: Body::No },
    StepSpec { name: "repeat", title: "Repeat", group: "Repeat", help: "Runs steps several times.", main: set("", "Times", Field::Number, ""), extra: &[UNTIL], body: Body::Steps },
    StepSpec { name: "break", title: "Leave the loop", group: "Repeat", help: "Leaves the innermost repeat.", main: NOTHING, extra: &[], body: Body::No },
    StepSpec { name: "pick", title: "Pick the best", group: "More", help: "Looks at several places and taps the best ones first.", main: set("", "How many", Field::Number, "1"), extra: &[set("from", "Places (a list of areas)", Field::Area, ""), set("best", "Best first", Field::Names, ""), set("skip", "Avoid", Field::Images, "")], body: Body::No },
    StepSpec { name: "run", title: "Run another script", group: "More", help: "Runs another script of this game, then carries on.", main: set("", "Script", Field::Script, ""), extra: &[set("with", "Answers", Field::Vars, "")], body: Body::No },
    StepSpec { name: "stop", title: "Stop the script", group: "More", help: "Ends the script with a message.", main: set("", "Message", Field::Text, ""), extra: &[], body: Body::No },
];

pub fn step(name: &str) -> Option<&'static StepSpec> {
    STEPS.iter().find(|s| s.name == name)
}

/// Keys that steps accept next to their own name, for telling steps and settings apart. `see` and
/// `when` start the rules under `always` in game.yaml.
pub fn is_setting(key: &str) -> bool {
    matches!(key, "do" | "see" | "when") || STEPS.iter().any(|s| s.extra.iter().any(|e| e.key == key))
}

/// Steps that Agent Zero once had, to explain why a script that uses them no longer runs.
pub const REMOVED: &[&str] = &["if", "unless", "switch", "loop", "each", "set", "remember", "forget", "log", "code"];

/// Keyboard keys that `key` understands.
pub fn is_key(name: &str) -> bool {
    let named = [
        "esc", "enter", "space", "tab", "backspace", "delete", "insert", "home", "end", "pageup", "pagedown", "up", "down", "left", "right", "shift", "ctrl",
        "alt", "back",
    ];
    let lower = name.to_lowercase();
    named.contains(&lower.as_str())
        || (lower.len() == 1 && lower.chars().all(|c| c.is_ascii_alphanumeric()))
        || lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_consistent() {
        for (i, s) in STEPS.iter().enumerate() {
            assert!(STEPS[..i].iter().all(|o| o.name != s.name), "{} is listed twice", s.name);
            assert!(!s.title.is_empty() && !s.help.is_empty(), "{}", s.name);
            assert!(!is_setting(s.name), "{} is both a step and a setting", s.name);
            for e in s.extra {
                assert!(!e.key.is_empty() && !e.title.is_empty(), "{}", s.name);
                assert_eq!(e.kind == Field::Choice, !e.options.is_empty(), "{}.{}", s.name, e.key);
            }
        }
        assert!(step("tap").is_some() && step("tapp").is_none());
        assert!(REMOVED.iter().all(|r| step(r).is_none()));
    }

    #[test]
    fn keys() {
        for k in ["v", "V", "1", "F4", "f12", "Esc", "enter", "back"] {
            assert!(is_key(k), "{k}");
        }
        for k in ["", "f0", "f25", "vv", "é", "ctrl+c"] {
            assert!(!is_key(k), "{k}");
        }
    }
}
