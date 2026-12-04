//! What the checker says about scripts.

mod common;
use common::{TempGame, game};
use engine::script::{Pack, Problem, Script};

fn check(g: &TempGame, text: &str) -> Vec<Problem> {
    Script::parse(&g.0, "test.yaml", text).2
}

/// Checks a list of steps; returns "line: message" for every problem.
fn steps(g: &TempGame, steps: &str) -> Vec<String> {
    let body: String = steps.lines().map(|l| format!("  {l}\n")).collect();
    let text = format!("ask:\n  runs: {{ type: number, default: 3 }}\n  run: {{ type: number, default: 0 }}\nsteps:\n{body}");
    check(g, &text).into_iter().map(|p| format!("{}: {}", p.line - 4, p.message)).collect()
}

#[track_caller]
fn expect(g: &TempGame, src: &str, want: &[&str]) {
    let got = steps(g, src);
    assert_eq!(got.len(), want.len(), "{src}\n{got:#?}");
    for (g, w) in got.iter().zip(want) {
        assert!(g.starts_with(w) || g.contains(w), "{src}\n got: {g}\nwant: {w}");
    }
}

#[test]
fn the_sample_games_have_no_problems() {
    for name in ["fgo", "star_rail", "tower"] {
        let g = game(name);
        let pack = Pack::load(&g.0);
        assert_eq!(pack.problems, [], "{name}");
        for file in engine::script::script_files(&g.0) {
            let problems = Script::load(&g.0, &file).err();
            assert_eq!(problems, None, "{name}/{file}");
        }
    }
    let fgo = game("fgo");
    let pack = Pack::load(&fgo.0);
    assert_eq!(pack.name, "Fate/Grand Order");
    assert_eq!(pack.phone.unwrap().app, "com.aniplex.fategrandorder.en");
}

#[test]
fn typos_get_suggestions() {
    let g = game("fgo");
    expect(&g, "- tapp: attack", &["1: There is no step called 'tapp'. Did you mean 'tap'?"]);
    expect(&g, "- tap: atack", &["1: No image or point is called 'atack'. Did you mean 'attack'?"]);
    expect(&g, "- wait_for: reslt", &["1: There is no image called 'reslt'. Did you mean 'result'?"]);
    expect(&g, "- wait_for: result\n  timout: 30", &["2: 'timout' does not belong to 'wait_for'. Did you mean 'timeout'?"]);
    expect(&g, "- repeat: rnu\n  wait: 1", &["1: 'rnu' is not known here. Did you mean 'run'?"]);
    expect(&g, "- repeat: 3\n  until: sea(attack)\n  wait: 1", &["There is no function called 'sea'. Did you mean 'see'?"]);
    expect(&g, "- wait_still: wave", &["There is no area called 'wave'."]);
    expect(&g, "- run: frm", &["There is no script called 'frm'. Did you mean 'farm'?"]);
}

#[test]
fn removed_steps_are_named() {
    let g = game("fgo");
    for step in ["- if: run == 1\n  tap: attack", "- loop:\n    - see: attack\n      tap: attack", "- log: hi", "- set: { run: 1 }", "- code: |\n    x = 1;", "- each: [1, 2]\n  wait: 1", "- remember: card[1]", "- break", "- pick: [a, b]"] {
        let word = step[2..].split(':').next().unwrap();
        expect(&g, step, &[&format!("1: The step '{word}' no longer exists. Delete it.")]);
    }
    expect(&g, "- repeat: 3\n  do:\n    - break", &["3: The step 'break' no longer exists. Delete it."]);
    // Own steps are gone with actions.yaml: a game's old step names are unknown now.
    expect(&g, "- skill: { servant: 1, n: 3 }", &["1: There is no step called 'skill'."]);
    // Formulas can't act any more, only look.
    expect(&g, "- repeat: 1\n  until: tap(attack)\n  wait: 1", &["There is no function called 'tap'."]);
}

#[test]
fn positions_are_checked() {
    let g = game("fgo");
    expect(&g, "- tap: skill[1]", &["'skill' is a list. Write 2 positions, like skill[1][1]."]);
    expect(&g, "- tap: skill[1][4]", &["'skill' has positions 1 to 3, not 4."]);
    expect(&g, "- tap: skill[run][runs + 1]", &[]);
    expect(&g, "- tap: skill[rnu][1]", &["'rnu' is not known here. Did you mean 'run'?"]);
    expect(&g, "- tap: attack[1]", &["'attack' is not a list, so it takes no [ ]."]);
    expect(&g, "- tap: skill[1", &["A ] is missing in 'skill[1'."]);
    expect(&g, "- tap: [640, 360]\n- tap: { right: 20, bottom: 10 }\n- tap: =\"attack\"", &[]);
    expect(&g, "- tap: [640]", &["A point needs two numbers"]);
}

#[test]
fn steps_explain_what_they_need() {
    let g = game("fgo");
    expect(&g, "- tap", &["'tap' needs a value, like 'tap: …'."]);
    expect(&g, "- timeout: 5", &["'timeout' is a setting. The step it belongs to is missing."]);
    expect(&g, "- stuck: 5", &["There is no step called 'stuck'."]);
    expect(&g, "- see: attack\n  tap: attack", &["1: 'see' starts a rule, and rules belong under 'always' in game.yaml."]);
    expect(&g, "- see: attack", &["1: 'see' starts a rule, and rules belong under 'always' in game.yaml."]);
}

#[test]
fn more_step_mistakes() {
    let g = game("fgo");
    expect(&g, "- repeat: 3", &["What to do is missing here."]);
    expect(&g, "- repeat: 3\n  do:\n    - wait: 1\n  tap: attack", &["4: 'tap' can't stand next to 'do'."]);
    expect(&g, "- key: F25", &["'F25' is not a key."]);
    expect(&g, "- key: v\n  seconds: 0.5", &[]);
    expect(&g, "- wait: -1", &["The waiting time must be at least 0."]);
    expect(&g, "- wait: soon", &["'soon' is not known here."]);
    expect(&g, "- repeat: runs +\n  wait: 1", &["This formula can't be read `runs +`"]);
    expect(&g, "- stop: Run ${rnu} of ${runs}", &["'rnu' is not known here. Did you mean 'run'?"]);
    expect(&g, "- stop: Run ${run", &["A } is missing after ${."]);
    expect(&g, "- swipe: attack", &["Add 'to': where the swipe ends."]);
    expect(&g, "- swipe: next\n  to: card[2]\n  seconds: 1", &[]);
    expect(&g, "- swipe: next\n  to: quest\n  dir: up", &["'dir' does not belong to 'swipe'."]);
    // Areas are for looking, not targets.
    expect(&g, "- swipe: support_list\n  to: next", &["'support_list' is an area, but an image or point is needed here."]);
    expect(&g, "- tap: wave_number", &["'wave_number' is an area, but an image or point is needed here."]);
    expect(&g, "- hold: support_list", &["'support_list' is an area"]);
    expect(&g, "- wait_still: support_list\n- repeat: 2\n  until: see(attack, support_list)\n  wait: 1", &[]);
    expect(&g, "- run: test", &["A script can't run itself."]);
    expect(&g, "- run: farm\n  with: { runs: 2 }", &[]);
    expect(&g, "-", &["A step is missing here."]);
    expect(&g, "- tap: attack\n  optional: maybe", &["Write true or false here."]);
}

#[test]
fn script_settings_are_checked() {
    let g = game("fgo");
    let msgs = |t: &str| check(&g, t).into_iter().map(|p| format!("{}: {}", p.line, p.message)).collect::<Vec<_>>();
    assert_eq!(msgs("name: x\nstps: []\n"), ["2: 'stps' does not belong to a script. Did you mean 'steps'?"]);
    assert_eq!(msgs("ask:\n  Runs: { type: number }\n"), ["2: 'Runs' can't be used as a name. Use small letters, digits and _."]);
    assert_eq!(msgs("ask:\n  runs: { type: nmber }\n"), ["2: The type of 'runs' must be one of: number, text, yesno, choice, image, list."]);
    assert_eq!(msgs("ask:\n  mode: { type: choice }\n"), ["2: 'mode' needs options to choose from."]);
    assert_eq!(msgs("ask:\n  mode: { type: choice, options: [a, b], default: c }\n"), ["2: 'mode' must be one of: a, b."]);
    assert_eq!(msgs("vars:\n  x: 2\n"), ["1: 'vars' does not belong to a script."]);
    assert_eq!(msgs("ask:\n  attack: { type: number }\n"), ["2: 'attack' is already the name of an image, point or area."]);
    assert_eq!(msgs("ask:\n  loop: { type: number }\n"), ["2: 'loop' can't be used as a name. Use small letters, digits and _."]);
    assert_eq!(msgs("limit: forever\n"), ["1: 'limit' is the longest run in minutes."]);
    assert_eq!(msgs("- tap: attack\n"), ["1: A script starts with 'name:' and 'steps:'."]);
    assert_eq!(msgs("steps:\n  - stop: Out: of AP\n"), ["2: There is a ': ' inside this text. Put the whole text in quotes."]);
    assert_eq!(msgs(""), Vec::<String>::new(), "an empty script is fine, it just does nothing");
}

#[test]
fn game_files_are_checked_too() {
    let g = game("fgo");
    let write = |f: &str, t: &str| std::fs::write(g.0.join(f), t).unwrap();
    let msgs = || Pack::load(&g.0).problems.into_iter().map(|p| format!("{}:{}: {}", p.file, p.line, p.message)).collect::<Vec<_>>();
    // An actions.yaml from before is left alone: own steps no longer exist.
    write("actions.yaml", "not: [even yaml");
    assert_eq!(msgs(), Vec::<String>::new());
    write(
        "game.yaml",
        "format: 2\nname: X\nrun_on:\n  pc: { title: a }\n  tv: {}\npace: 99\npoints:\n  a: [1]\n  attack: [1, 2]\nareas:\n  b: { left: 1, top: 2, width: 3 }\nimages:\n  atack: { score: 0.9 }\n  attack: { in: nowhere, score: 5 }\nalways:\n  - see: conection_lost\n    tap: retry\n",
    );
    assert_eq!(
        msgs(),
        [
            "game.yaml:1: This file was made for a newer Agent Zero.",
            "game.yaml:6: 'pace' is the pause after a tap, from 0 to 10 seconds.",
            "game.yaml:5: 'tv' does not belong to 'run_on'.",
            "game.yaml:4: 'pc' needs 'exe', like StarRail.exe.",
            "game.yaml:8: A point needs two numbers, like [640, 360].",
            "game.yaml:9: 'attack' is already the name of an image, point or area.",
            "game.yaml:11: 'height' is missing.",
            "game.yaml:13: There is no picture called 'atack.png' in the images folder. Did you mean 'attack'?",
            "game.yaml:14: There is no single area called 'nowhere'.",
            "game.yaml:14: 'score' must be a number from 0.3 to 1.",
            "game.yaml:16: There is no image called 'conection_lost'. Did you mean 'connection_lost'?",
        ]
    );
    std::fs::write(g.0.join("images/Start-Quest.png"), b"x").unwrap();
    assert!(msgs()[0].contains("The image 'Start-Quest.png' can't be used."));
    std::fs::remove_file(g.0.join("game.yaml")).unwrap();
    assert!(msgs().iter().any(|m| m.starts_with("game.yaml:1: game.yaml can't be read")));
}

#[test]
fn a_problem_in_the_game_stops_its_scripts_but_a_warning_does_not() {
    let g = game("tower");
    assert_eq!(Script::load(&g.0, "climb.yaml").err(), None);
    std::fs::write(g.0.join("images/Bad Name.png"), b"x").unwrap();
    assert!(Script::load(&g.0, "climb.yaml").is_ok(), "a warning");
    let yaml = std::fs::read_to_string(g.0.join("game.yaml")).unwrap();
    std::fs::write(g.0.join("game.yaml"), yaml + "\npace: fast\n").unwrap();
    let problems = Script::load(&g.0, "climb.yaml").err().unwrap();
    assert!(problems.iter().any(|p| !p.warning && p.file == "game.yaml"));
    assert!(Script::load(&g.0, "nope.yaml").err().unwrap()[0].message.contains("can't be read"));
}
