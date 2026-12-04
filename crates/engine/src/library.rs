//! The Agent Zero folder: games, their scripts and images, and loose screenshots.
//!
//! Nothing is ever deleted for good: it moves to the trash folder.

use crate::find::{self, PictureError};
use crate::frame::Rect;
use crate::place::Slots;
use crate::scale::WorkSize;
use crate::script::{self, GAME_FILE, IMAGES_DIR, InputKind, Pack, PcTarget, PhoneTarget, SCRIPTS_DIR, Script, is_name, script_files};
use crate::spec;
use serde::Serialize;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct Library {
    base: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
pub struct GameInfo {
    pub id: String,
    pub name: String,
    pub pc: Option<PcTarget>,
    pub phone: Option<PhoneTarget>,
    pub scripts: usize,
    pub images: usize,
    /// Mistakes in the game's own files.
    pub problems: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScriptInfo {
    pub file: String,
    pub name: String,
    /// Last change, in milliseconds since 1970.
    pub time: u64,
    pub problems: usize,
    pub asks: Vec<AskInfo>,
}

/// A question to ask before a script runs.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskInfo {
    pub name: String,
    pub title: String,
    pub kind: InputKind,
    pub default: serde_json::Value,
    pub optional: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileText {
    pub text: String,
    /// Changes whenever the text changes. Send it back when saving.
    pub version: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImageEntry {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Whether it is only looked for in one part of the screen.
    pub near: bool,
    /// Whether the screenshot it came from was kept.
    pub shot: bool,
}

/// What renaming an image, point or area changed.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Renamed {
    /// game.yaml and the scripts that use the name.
    pub files: Vec<String>,
    /// Scripts that can't be read, so they still use the old name.
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShotInfo {
    pub name: String,
    pub time: u64,
    pub bytes: u64,
}

/// Everything the editor offers for a game.
#[derive(Clone, Debug, Serialize)]
pub struct Vocabulary {
    pub images: Vec<String>,
    pub points: Vec<PlaceInfo>,
    pub areas: Vec<PlaceInfo>,
    pub scripts: Vec<String>,
    pub steps: &'static [spec::StepSpec],
    pub functions: &'static [&'static str],
}
#[derive(Clone, Debug, Serialize)]
pub struct PlaceInfo {
    pub name: String,
    /// How many positions each level of lists has.
    pub shape: Vec<usize>,
}

/// Each game's screenshots, and the copies kept for cutting an image again (named like the image).
const SHOTS_DIR: &str = "shots";
/// The picture "Find now" shows. It is not a screenshot to cut images from.
pub const FIND_SHOT: &str = "find.png";
const TRASH_DIR: &str = "trash";

type Res<T> = Result<T, String>;

fn io<T>(r: std::io::Result<T>, what: &str, path: &Path) -> Res<T> {
    r.map_err(|e| format!("{what} {}: {e}", path.display()))
}

/// File names made of plain characters, so they never point outside their folder.
fn is_plain(name: &str, ext: &str) -> bool {
    name.len() > ext.len()
        && name.len() <= 80
        && name.ends_with(ext)
        && !name.starts_with('.')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn version(text: &str) -> String {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// A short file name for a display name. Never empty.
fn slug(name: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { fallback.into() } else { out }
}

fn free_name(taken: impl Fn(&str) -> bool, base: &str) -> String {
    if !taken(base) {
        return base.into();
    }
    (2..).map(|n| format!("{base}-{n}")).find(|n| !taken(n)).expect("numbers never run out")
}

/// Writes to a temporary file first, so nobody ever reads half a file.
fn write_file(path: &Path, text: &str) -> Res<()> {
    if let Some(dir) = path.parent() {
        io(std::fs::create_dir_all(dir), "Can't create", dir)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    io(std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, path)), "Can't write", path)
}

impl Library {
    pub fn new(base: &Path) -> Library {
        Library { base: base.to_path_buf() }
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    fn games_dir(&self) -> PathBuf {
        self.base.join("games")
    }

    /// A game's folder, if there is such a game.
    pub fn dir(&self, id: &str) -> Res<PathBuf> {
        let dir = self.games_dir().join(id);
        if is_plain(id, "") && dir.is_dir() { Ok(dir) } else { Err("This game does not exist any more.".into()) }
    }

    /// Moves a file or folder to the trash. Returns where it went.
    fn trash(&self, path: &Path, label: &str) -> Res<PathBuf> {
        let to = self.base.join(TRASH_DIR);
        io(std::fs::create_dir_all(&to), "Can't create", &to)?;
        let to = to.join(free_name(|n| to.join(n).exists(), &format!("{}-{label}", millis(SystemTime::now()) / 1000)));
        io(std::fs::rename(path, &to), "Can't move", path)?;
        Ok(to)
    }

    // ---- games
    pub fn games(&self) -> Vec<GameInfo> {
        let mut out: Vec<GameInfo> = std::fs::read_dir(self.games_dir())
            .map(|d| d.flatten().filter(|f| f.path().is_dir()).filter_map(|f| f.file_name().into_string().ok()).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter(|id| is_plain(id, ""))
            .map(|id| {
                let dir = self.games_dir().join(&id);
                let p = Pack::load(&dir);
                GameInfo { name: p.name, pc: p.pc, phone: p.phone, scripts: script_files(&dir).len(), images: p.images.len(), problems: p.problems.iter().filter(|p| !p.warning).count(), id }
            })
            .collect();
        out.sort_by_key(|g| (g.name.to_lowercase(), g.id.clone()));
        out
    }

    /// Creates a game with its folders. `text` becomes its game file.
    pub fn add_game(&self, name: &str, text: &str) -> Res<String> {
        let games = self.games_dir();
        let id = free_name(|n| games.join(n).exists(), &slug(name, "game"));
        let dir = games.join(&id);
        for sub in [IMAGES_DIR, SCRIPTS_DIR] {
            io(std::fs::create_dir_all(dir.join(sub)), "Can't create", &dir)?;
        }
        write_file(&dir.join(GAME_FILE), text)?;
        Ok(id)
    }

    pub fn delete_game(&self, id: &str) -> Res<()> {
        self.trash(&self.dir(id)?, id).map(|_| ())
    }

    // ---- text files
    /// `file` is game.yaml or the name of a script.
    fn text_path(&self, id: &str, file: &str) -> Res<PathBuf> {
        let dir = self.dir(id)?;
        match file {
            GAME_FILE => Ok(dir.join(file)),
            _ if is_plain(file, ".yaml") => Ok(dir.join(SCRIPTS_DIR).join(file)),
            _ => Err("That is not a script's name.".into()),
        }
    }

    pub fn read(&self, id: &str, file: &str) -> Res<FileText> {
        let path = self.text_path(id, file)?;
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            r => io(r, "Can't read", &path)?,
        };
        Ok(FileText { version: version(&text), text })
    }

    /// Saves a file that was read as `known`. Refuses when someone else changed it since.
    pub fn write(&self, id: &str, file: &str, text: &str, known: &str) -> Res<FileText> {
        let path = self.text_path(id, file)?;
        if self.read(id, file)?.version != known {
            return Err(format!("CHANGED: {file} was changed by another program."));
        }
        write_file(&path, text)?;
        Ok(FileText { version: version(text), text: text.into() })
    }

    // ---- scripts
    pub fn scripts(&self, id: &str) -> Res<Vec<ScriptInfo>> {
        let dir = self.dir(id)?;
        let mut out: Vec<ScriptInfo> = script_files(&dir)
            .into_iter()
            .filter(|f| is_plain(f, ".yaml"))
            .map(|file| {
                let path = dir.join(SCRIPTS_DIR).join(&file);
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let (_, script, problems) = Script::parse(&dir, &file, &text);
                ScriptInfo {
                    name: script.as_ref().map(|s| s.name.clone()).or_else(|| name_in(&text)).unwrap_or_else(|| file.trim_end_matches(".yaml").into()),
                    time: path.metadata().and_then(|m| m.modified()).map_or(0, millis),
                    problems: problems.iter().filter(|p| !p.warning).count(),
                    asks: script.map(|s| s.ask.iter().map(ask_info).collect()).unwrap_or_default(),
                    file,
                }
            })
            .collect();
        out.sort_by_key(|s| (s.name.to_lowercase(), s.file.clone()));
        Ok(out)
    }

    pub fn add_script(&self, id: &str, name: &str, text: &str) -> Res<String> {
        let dir = self.dir(id)?.join(SCRIPTS_DIR);
        let file = free_name(|n| dir.join(format!("{n}.yaml")).exists(), &slug(name, "script")) + ".yaml";
        write_file(&dir.join(&file), text)?;
        Ok(file)
    }

    /// Gives a script another file name, and points `run:` steps in the other scripts at it.
    /// `to` may leave out ".yaml". Returns the new file name.
    pub fn rename_script(&self, id: &str, from: &str, to: &str) -> Res<String> {
        let to = to.trim();
        let to = if to.ends_with(".yaml") { to.to_string() } else { format!("{to}.yaml") };
        if from == GAME_FILE || to == GAME_FILE {
            return Err("game.yaml is the game's own file.".into());
        }
        if !is_plain(&to, ".yaml") {
            return Err("Use letters, digits, - and _ for the file name.".into());
        }
        let old = self.text_path(id, from)?;
        if !old.is_file() {
            return Err("This script does not exist any more.".into());
        }
        if to == from {
            return Ok(to);
        }
        let new = self.text_path(id, &to)?;
        // Windows file names ignore case, so "Farm" and "farm" are the same file there.
        if new.exists() && !to.eq_ignore_ascii_case(from) {
            return Err(format!("There is already a script called '{to}'."));
        }
        io(std::fs::rename(&old, &new), "Can't rename", &old)?;
        let dir = self.dir(id)?.join(SCRIPTS_DIR);
        for f in script_files(&self.dir(id)?) {
            let path = dir.join(&f);
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if let Some(changed) = point_runs(&text, from, &to) {
                write_file(&path, &changed)?;
            }
        }
        Ok(to)
    }

    pub fn delete_script(&self, id: &str, file: &str) -> Res<()> {
        if file == GAME_FILE {
            return Err("That is not a script.".into());
        }
        self.trash(&self.text_path(id, file)?, &format!("{id}-{file}")).map(|_| ())
    }

    /// Everything worth saying about a text, saved or not. `file` is a script or game.yaml.
    pub fn check(&self, id: &str, file: &str, text: &str) -> Res<Vec<crate::script::Problem>> {
        self.text_path(id, file)?;
        let dir = self.dir(id)?;
        Ok(match file {
            GAME_FILE => Pack::check(&dir, file, text),
            _ => Script::parse(&dir, file, text).2,
        })
    }

    // ---- names
    /// Gives an image, point or area another name, in game.yaml and in every script and rule that
    /// uses it. An image's picture and the screenshot it came from are renamed too.
    pub fn rename_place(&self, id: &str, from: &str, to: &str) -> Res<Renamed> {
        let dir = self.dir(id)?;
        let to = to.trim();
        if from == to {
            return Ok(Renamed::default());
        }
        if !is_name(to) {
            return Err(format!("'{to}' can't be used as a name. Use small letters, digits and _, starting with a letter."));
        }
        let pack = Pack::load(&dir);
        let used = |n: &str| pack.images.contains_key(n) || pack.points.contains_key(n) || pack.areas.contains_key(n);
        if !used(from) {
            return Err(format!("There is nothing called '{from}' any more."));
        }
        if used(to) {
            return Err(format!("'{to}' is already used. Choose another name."));
        }
        let script::RenamePlan { texts, skipped } = script::rename_plan(&dir, from, to)?;
        if pack.images.contains_key(from) {
            let png = |sub: &str, n: &str| dir.join(sub).join(format!("{n}.png"));
            io(std::fs::rename(png(IMAGES_DIR, from), png(IMAGES_DIR, to)), "Can't rename", &png(IMAGES_DIR, from))?;
            if png(SHOTS_DIR, from).is_file() {
                io(std::fs::rename(png(SHOTS_DIR, from), png(SHOTS_DIR, to)), "Can't rename", &png(SHOTS_DIR, from))?;
            }
        }
        let mut files = vec![];
        for (file, text) in texts {
            write_file(&self.text_path(id, &file)?, &text)?;
            files.push(file);
        }
        Ok(Renamed { files, skipped })
    }

    // ---- images
    fn image_path(&self, id: &str, name: &str) -> Res<PathBuf> {
        if !is_name(name) {
            return Err("Use small letters, digits and _ for the name.".into());
        }
        Ok(self.dir(id)?.join(IMAGES_DIR).join(format!("{name}.png")))
    }
    /// The screenshot an image was cut from.
    fn source_path(&self, id: &str, name: &str) -> Res<PathBuf> {
        self.image_path(id, name)?;
        Ok(self.dir(id)?.join(SHOTS_DIR).join(format!("{name}.png")))
    }

    pub fn images(&self, id: &str) -> Res<Vec<ImageEntry>> {
        let dir = self.dir(id)?;
        let pack = Pack::load(&dir);
        Ok(pack
            .images
            .iter()
            .map(|(name, info)| {
                let (width, height) = image::image_dimensions(&info.file).unwrap_or((0, 0));
                ImageEntry { name: name.to_string(), width, height, near: info.area.is_some(), shot: dir.join(SHOTS_DIR).join(format!("{name}.png")).exists() }
            })
            .collect())
    }

    pub fn read_image(&self, id: &str, name: &str) -> Res<Vec<u8>> {
        let path = self.image_path(id, name)?;
        io(std::fs::read(&path), "Can't read", &path)
    }

    pub fn read_source(&self, id: &str, name: &str) -> Res<Vec<u8>> {
        let path = self.source_path(id, name)?;
        io(std::fs::read(&path), "Can't read", &path)
    }

    /// Cuts an image out of one of the game's screenshots and keeps a copy of that screenshot under
    /// the image's name, so the image can be cut again even after the screenshot is deleted.
    pub fn save_image(&self, id: &str, name: &str, shot: &str, rect: Rect) -> Res<(u32, u32)> {
        let to = self.image_path(id, name)?;
        let from = self.shot_path(id, shot)?;
        let size = find::save_crop(&from, rect, &to).map_err(|e: PictureError| e.to_string())?;
        let keep = self.source_path(id, name)?;
        // Copying a file onto itself would empty it.
        if keep != from {
            io(std::fs::copy(&from, &keep), "Can't copy", &from)?;
        }
        Ok(size)
    }

    pub fn delete_image(&self, id: &str, name: &str) -> Res<()> {
        self.trash(&self.image_path(id, name)?, &format!("{id}-{name}.png"))?;
        let source = self.source_path(id, name)?;
        if source.exists() {
            self.trash(&source, &format!("{id}-{name}-shot.png"))?;
        }
        Ok(())
    }

    // ---- screenshots, kept in each game's folder
    pub fn shot_path(&self, id: &str, name: &str) -> Res<PathBuf> {
        if is_plain(name, ".png") { Ok(self.dir(id)?.join(SHOTS_DIR).join(name)) } else { Err("That is not a screenshot's name.".into()) }
    }

    /// A game's screenshots, newest first. Leaves out the copies kept for its images and the picture
    /// of "Find now".
    pub fn shots(&self, id: &str) -> Res<Vec<ShotInfo>> {
        let dir = self.dir(id)?;
        let images = dir.join(IMAGES_DIR);
        let mut out: Vec<ShotInfo> = std::fs::read_dir(dir.join(SHOTS_DIR))
            .map(|d| d.flatten().collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| {
                let name = f.file_name().into_string().ok().filter(|n| is_plain(n, ".png") && n != FIND_SHOT && !images.join(n).exists())?;
                let meta = f.metadata().ok().filter(|m| m.is_file())?;
                Some(ShotInfo { name, time: millis(meta.modified().ok()?), bytes: meta.len() })
            })
            .collect();
        out.sort_by(|a, b| b.time.cmp(&a.time).then(b.name.cmp(&a.name)));
        Ok(out)
    }

    pub fn delete_shot(&self, id: &str, name: &str) -> Res<()> {
        self.trash(&self.shot_path(id, name)?, &format!("{id}-{name}")).map(|_| ())
    }

    // ---- the editor
    pub fn vocabulary(&self, id: &str) -> Res<Vocabulary> {
        let dir = self.dir(id)?;
        let p = Pack::load(&dir);
        fn places<T>(m: &std::collections::BTreeMap<std::rc::Rc<str>, Slots<T>>) -> Vec<PlaceInfo> {
            m.iter().map(|(n, s)| PlaceInfo { name: n.to_string(), shape: s.shape() }).collect()
        }
        Ok(Vocabulary {
            images: p.images.keys().map(|n| n.to_string()).collect(),
            points: places(&p.points),
            areas: places(&p.areas),
            scripts: script_files(&dir).into_iter().map(|f| f.trim_end_matches(".yaml").to_string()).collect(),
            steps: spec::STEPS,
            functions: crate::script::FUNCTIONS,
        })
    }

    // ---- logs
    /// Where a run writes its log and, when it fails, its last picture.
    pub fn log_path(&self, id: &str, stamp: &str, script: &str, ext: &str) -> Res<PathBuf> {
        Ok(self.dir(id)?.join("logs").join(format!("{stamp}-{}{ext}", slug(script.trim_end_matches(".yaml"), "script"))))
    }
}

/// The work-size position of screenshot pixels, for writing points and areas.
pub fn to_work(width: u32, height: u32, rect: Rect) -> (Rect, u32, u32) {
    let s = WorkSize::for_screen(width, height);
    (s.rect_from_screen(rect), s.width, s.height)
}

/// Changes `run: from` lines to `run: to`, keeping everything else as written. None when nothing changed.
fn point_runs(text: &str, from: &str, to: &str) -> Option<String> {
    let (from, to) = (from.trim_end_matches(".yaml"), to.trim_end_matches(".yaml"));
    let mut changed = false;
    let lines: Vec<String> = text
        .split_inclusive('\n')
        .map(|line| {
            let Some(at) = line.find("run:") else { return line.to_string() };
            let lead = line[..at].trim();
            if !(lead.is_empty() || lead == "-") {
                return line.to_string();
            }
            let rest = &line[at + 4..];
            let value_at = rest.len() - rest.trim_start().len();
            let value = &rest[value_at..];
            let end = value.find(|c: char| c.is_whitespace() || c == '#').unwrap_or(value.len());
            let (word, tail) = value.split_at(end);
            let bare = word.trim_matches(|c| c == '"' || c == '\'');
            let quote = &word[..word.len() - word.trim_start_matches(['"', '\'']).len()];
            if bare != from && bare != format!("{from}.yaml") {
                return line.to_string();
            }
            changed = true;
            let ext = if bare.ends_with(".yaml") { ".yaml" } else { "" };
            format!("{}run:{}{quote}{to}{ext}{quote}{tail}", &line[..at], &rest[..value_at])
        })
        .collect();
    changed.then(|| lines.concat())
}

fn name_in(text: &str) -> Option<String> {
    crate::yaml::parse(text).ok()?.get("name")?.as_text()
}

fn ask_info(i: &crate::script::Input) -> AskInfo {
    AskInfo {
        name: i.name.to_string(),
        title: i.title.clone(),
        kind: i.kind,
        default: i.default.as_ref().map_or(serde_json::Value::Null, plain),
        optional: i.optional,
        min: i.min,
        max: i.max,
        options: i.options.clone(),
    }
}

/// Fixed values for the forms. Formulas are shown as text with their =.
fn plain(v: &crate::script::Val) -> serde_json::Value {
    use crate::script::Val;
    use serde_json::Value;
    match v {
        Val::Fixed(d) if d.is_unit() => Value::Null,
        Val::Fixed(d) => d
            .as_bool()
            .map(Value::from)
            .or_else(|_| d.as_int().map(Value::from))
            .or_else(|_| d.as_float().map(Value::from))
            .unwrap_or_else(|_| Value::from(d.to_string())),
        Val::Formula(f) => Value::from(format!("={f}")),
        Val::List(l) => Value::Array(l.iter().map(plain).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }
    fn library(name: &str) -> (Temp, Library) {
        let dir = std::env::temp_dir().join(format!("agent-zero-lib-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (Temp(dir.clone()), Library::new(&dir))
    }
    const GAME: &str = "format: 1\nname: My Game\nrun_on:\n  pc: { exe: game.exe }\n";

    #[test]
    fn games_come_and_go() {
        let (t, l) = library("games");
        assert!(l.games().is_empty());
        let a = l.add_game("My Game!", GAME).unwrap();
        let b = l.add_game("My Game!", GAME).unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("my-game", "my-game-2"));
        assert_eq!(l.add_game("星穹铁道", GAME).unwrap(), "game");
        let g = &l.games()[1];
        assert_eq!((g.name.as_str(), g.scripts, g.images, g.problems, g.pc.as_ref().unwrap().exe.as_str()), ("My Game", 0, 0, 0, "game.exe"));
        assert!(t.0.join("games/my-game/images").is_dir() && t.0.join("games/my-game/scripts").is_dir());
        l.delete_game("my-game").unwrap();
        assert_eq!(l.games().len(), 2);
        let trash: Vec<_> = std::fs::read_dir(t.0.join("trash")).unwrap().flatten().collect();
        assert!(trash.len() == 1 && trash[0].path().join("game.yaml").exists(), "deleted games can be taken back");
        assert!(l.delete_game("my-game").is_err());
    }

    #[test]
    fn names_never_leave_the_folder() {
        let (_t, l) = library("paths");
        let id = l.add_game("g", GAME).unwrap();
        for bad in ["..", "../g", "g/..", "a\\b", "", ".hidden", "/etc"] {
            assert!(l.dir(bad).is_err(), "{bad:?}");
        }
        for bad in ["../x.yaml", "a/b.yaml", "x.txt", ".yaml", ".x.yaml", "C:x.yaml"] {
            assert!(l.read(&id, bad).is_err() && l.delete_script(&id, bad).is_err(), "{bad:?}");
        }
        for bad in ["../x", "A", "a-b", "a.b", "", "1a", "if"] {
            assert!(l.read_image(&id, bad).is_err() && l.delete_image(&id, bad).is_err(), "{bad:?}");
        }
        assert!(l.delete_script(&id, "game.yaml").is_err());
        for bad in ["../a.png", "a/b.png", "a.jpg", ".png"] {
            assert!(l.shot_path(&id, bad).is_err() && l.delete_shot(&id, bad).is_err(), "{bad:?}");
        }
        assert!(l.shots("../g").is_err());
    }

    #[test]
    fn saving_notices_changes_from_outside() {
        let (t, l) = library("save");
        let id = l.add_game("g", GAME).unwrap();
        let f = l.add_script(&id, "Farm it", "name: Farm it\nsteps: []\n").unwrap();
        assert_eq!(f, "farm-it.yaml");
        assert_eq!(l.add_script(&id, "Farm it", "").unwrap(), "farm-it-2.yaml");
        let one = l.read(&id, &f).unwrap();
        let two = l.write(&id, &f, "name: B\n", &one.version).unwrap();
        assert_ne!(one.version, two.version);
        assert!(l.write(&id, &f, "name: C\n", &one.version).unwrap_err().starts_with("CHANGED"));
        std::fs::write(t.0.join("games/g/scripts/farm-it.yaml"), "name: D\n").unwrap();
        assert!(l.write(&id, &f, "name: E\n", &two.version).is_err());
        assert_eq!(l.read(&id, &f).unwrap().text, "name: D\n");
        // Only scripts and game.yaml can be read or written.
        assert!(l.read(&id, "actions.yaml").is_err());
        l.delete_script(&id, &f).unwrap();
        assert_eq!(l.scripts(&id).unwrap().len(), 1);
    }

    #[test]
    fn renaming_a_script_fixes_the_runs_that_use_it() {
        let (_t, l) = library("rename");
        let id = l.add_game("g", GAME).unwrap();
        let farm = l.add_script(&id, "farm", "name: Farm\nsteps:\n  - wait: 1\n").unwrap();
        let main = l.add_script(&id, "main", "steps:\n  - run: farm   # go\n  - run: \"farm.yaml\"\n  - run: farmer\n  - repeat: 2\n    do:\n      - run: farm\n").unwrap();
        l.add_script(&id, "other", "steps: []\n").unwrap();
        assert_eq!(l.rename_script(&id, &farm, "daily").unwrap(), "daily.yaml");
        assert_eq!(l.read(&id, &main).unwrap().text, "steps:\n  - run: daily   # go\n  - run: \"daily.yaml\"\n  - run: farmer\n  - repeat: 2\n    do:\n      - run: daily\n");
        assert!(l.read(&id, "farm.yaml").is_err());
        assert_eq!(l.check(&id, &main, &l.read(&id, &main).unwrap().text).unwrap().len(), 1, "only 'farmer' is missing");
        assert!(l.rename_script(&id, "daily.yaml", "other").unwrap_err().contains("already"));
        assert!(l.rename_script(&id, "daily.yaml", "game").is_err());
        assert!(l.rename_script(&id, "daily.yaml", "../x").is_err());
        assert!(l.rename_script(&id, "daily.yaml", "has space").is_err());
        assert_eq!(l.rename_script(&id, "daily.yaml", "daily.yaml").unwrap(), "daily.yaml");
    }

    #[test]
    fn texts_are_checked_before_they_are_saved() {
        let (_t, l) = library("check");
        let id = l.add_game("g", GAME).unwrap();
        let ask = |file: &str, text: &str| l.check(&id, file, text).unwrap().into_iter().map(|p| format!("{}:{}", p.file, p.line)).collect::<Vec<_>>();
        assert_eq!(ask("game.yaml", "format: 1\nspeed: 5\n"), ["game.yaml:2"]);
        assert_eq!(ask("new.yaml", "steps:\n  - hit\n"), ["new.yaml:2"]);
        assert_eq!(ask("new.yaml", "steps:\n  - wait: 1\n"), Vec::<String>::new(), "not saved yet, but checked all the same");
        assert!(l.check(&id, "../x.yaml", "").is_err());
    }

    #[test]
    fn scripts_are_listed_with_what_they_ask() {
        let (_t, l) = library("scripts");
        let id = l.add_game("g", GAME).unwrap();
        l.add_script(&id, "b", "name: Beta\nask:\n  runs: { type: number, default: 5, title: How many? }\n  mode: { type: choice, options: [a, b], default: a }\nsteps:\n  - wait: 1\n").unwrap();
        l.add_script(&id, "a", "name: Alpha\nsteps:\n  - tapp: x\n").unwrap();
        l.add_script(&id, "c", "steps: [\n").unwrap();
        let s = l.scripts(&id).unwrap();
        assert_eq!(s.iter().map(|s| (s.name.as_str(), s.problems)).collect::<Vec<_>>(), [("Alpha", 1), ("Beta", 0), ("c", 1)]);
        assert_eq!(serde_json::to_value(&s[1].asks).unwrap()[0], serde_json::json!({ "name": "runs", "title": "How many?", "kind": "number", "default": 5, "optional": false, "min": null, "max": null, "options": [] }));
    }

    #[test]
    fn images_are_cut_from_screenshots() {
        let (t, l) = library("images");
        let id = l.add_game("g", GAME).unwrap();
        let px: Vec<u8> = (0..1920u32 * 1080).flat_map(|i| [(i / 7 % 251) as u8, (i / 1920 % 247) as u8, (i % 13 * 19) as u8, 255]).collect();
        // Screenshots live in the game's own folder, not in the shared one.
        find::save_rgba(&t.0.join("games/g/shots/one.png"), &px, 1920, 1080).unwrap();
        find::save_rgba(&t.0.join("shots/elsewhere.png"), &px, 1920, 1080).unwrap();
        find::save_rgba(&t.0.join("games/g/shots/find.png"), &px, 1920, 1080).unwrap();
        let names = |l: &Library| l.shots(&id).unwrap().into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(&l), ["one.png"]);
        let rect = Rect { x: 300, y: 150, w: 90, h: 60 };
        assert_eq!(l.save_image(&id, "start", "one.png", rect).unwrap(), (60, 40));
        let i = &l.images(&id).unwrap()[0];
        assert_eq!((i.name.as_str(), i.width, i.height, i.near, i.shot), ("start", 60, 40, false, true));
        assert!(l.read_image(&id, "start").unwrap().starts_with(b"\x89PNG") && l.read_source(&id, "start").is_ok());
        assert_eq!(names(&l), ["one.png"], "the copy kept for the image is not listed");
        assert!(l.save_image(&id, "Start", "one.png", rect).is_err());
        assert!(l.save_image(&id, "other", "two.png", rect).is_err());
        let v = l.vocabulary(&id).unwrap();
        assert_eq!((v.images, v.steps.iter().any(|s| s.name == "tap")), (vec!["start".to_string()], true));
        l.delete_image(&id, "start").unwrap();
        assert!(l.images(&id).unwrap().is_empty() && l.read_source(&id, "start").is_err());
        l.delete_shot(&id, "one.png").unwrap();
        assert!(names(&l).is_empty());
    }

    #[test]
    fn renaming_a_place_changes_every_use() {
        let (t, l) = library("names");
        let game = r#"format: 1
name: My Game
points:
  boss: [640, 360]   # start of the fight
  skill:
    - [100, 600]
    - [200, 600]
areas:
  card: { left: 10, top: 20, width: 100, height: 200 }
images:
  start: { in: card }
  victory: { in: [0, 0, 300, 200] }
always:
  - see: start
    tap: start
  - when: see(start) && count(victory) > 0
    do:
      - tap: boss
"#;
        let id = l.add_game("g", game).unwrap();
        let g = t.0.join("games/g");
        let px = vec![90u8; 40 * 30 * 4];
        for f in ["images/start.png", "images/victory.png", "shots/start.png"] {
            find::save_rgba(&g.join(f), &px, 40, 30).unwrap();
        }
        let a = r#"name: A
ask:
  pic: { type: image, default: start }
  times: { type: number, default: 2 }
steps:
  - tap: start            # start here
  - wait_for: [start, victory]
  - wait_gone: 'start'
  - tap: "=if see(start) { \"start\" } else { \"victory\" }"
  - repeat: times
    until: see(start) || times > 1
    do:
      - tap: skill[1]
  - stop: "Saw ${count(start)} start"
  - run: b
    with: { image: start, label: start }
"#;
        let b = "name: B\nask:\n  image: { type: image }\n  label: { type: text }\nsteps:\n  - wait_still: card\n  - swipe: boss\n    to: skill[2]\n  - repeat: 2\n    until: see(victory, card)\n    do:\n      - wait: 1\n";
        for (f, text) in [("a.yaml", a), ("b.yaml", b), ("broken.yaml", "steps: [\n")] {
            std::fs::write(g.join("scripts").join(f), text).unwrap();
        }
        let mistakes = |l: &Library, f: &str| l.check(&id, f, &l.read(&id, f).unwrap().text).unwrap().into_iter().filter(|p| !p.warning).map(|p| p.message).collect::<Vec<_>>();
        assert!(mistakes(&l, "a.yaml").is_empty() && mistakes(&l, "b.yaml").is_empty(), "{:?}", mistakes(&l, "a.yaml"));

        // Names that can't be used.
        for (to, why) in [("victory", "already used"), ("times", "question called 'times'"), ("Big Start", "can't be used"), ("see", "can't be used")] {
            let e = l.rename_place(&id, "start", to).unwrap_err();
            assert!(e.contains(why), "{to}: {e}");
        }
        assert!(l.rename_place(&id, "nothing", "x").unwrap_err().contains("nothing called 'nothing'"));
        assert!(g.join("images/start.png").exists(), "nothing changed");

        // An image: its picture, its copy of the screenshot, the game file and the scripts.
        let r = l.rename_place(&id, "start", "begin").unwrap();
        assert_eq!((r.files, r.skipped), (vec!["game.yaml".to_string(), "a.yaml".into()], vec!["broken.yaml".to_string()]));
        assert!(g.join("images/begin.png").exists() && !g.join("images/start.png").exists() && g.join("shots/begin.png").exists());
        let text = |f: &str| l.read(&id, f).unwrap().text;
        assert_eq!(text("game.yaml"), game.replace("  start: { in", "  begin: { in").replace("see: start\n    tap: start", "see: begin\n    tap: begin").replace("see(start) &&", "see(begin) &&"));
        assert_eq!(
            text("a.yaml"),
            r#"name: A
ask:
  pic: { type: image, default: begin }
  times: { type: number, default: 2 }
steps:
  - tap: begin            # start here
  - wait_for: [begin, victory]
  - wait_gone: 'begin'
  - tap: "=if see(begin) { \"begin\" } else { \"victory\" }"
  - repeat: times
    until: see(begin) || times > 1
    do:
      - tap: skill[1]
  - stop: "Saw ${count(begin)} start"
  - run: b
    with: { image: begin, label: start }
"#
        );
        assert_eq!(text("b.yaml"), b);

        // An area and a list of points.
        l.rename_place(&id, "card", "hand").unwrap();
        l.rename_place(&id, "skill", "skills").unwrap();
        assert!(text("game.yaml").contains("  hand: { left: 10") && text("game.yaml").contains("begin: { in: hand }") && text("game.yaml").contains("  skills:\n    - [100, 600]"));
        assert_eq!(text("b.yaml"), b.replace("card", "hand").replace("skill[", "skills["));
        assert!(text("a.yaml").contains("- tap: skills[1]"));
        assert!(mistakes(&l, "a.yaml").is_empty() && mistakes(&l, "b.yaml").is_empty(), "{:?} {:?}", mistakes(&l, "a.yaml"), mistakes(&l, "b.yaml"));
        assert!(Pack::load(&g).problems.iter().all(|p| p.warning), "{:?}", Pack::load(&g).problems);
        assert_eq!(l.rename_place(&id, "boss", "boss").unwrap().files.len(), 0, "the same name changes nothing");
        // A game file that can't be read stops it before anything changes.
        std::fs::write(g.join("game.yaml"), text("game.yaml") + "points: [\n").unwrap();
        assert!(l.rename_place(&id, "begin", "go").is_err());
        assert!(g.join("images/begin.png").exists() && text("a.yaml").contains("tap: begin "));
    }

    #[test]
    fn file_names_are_short_and_plain() {
        assert_eq!(slug("  Farm: 3 turns!  ", "x"), "farm-3-turns");
        assert_eq!(slug("日本", "x"), "x");
        assert!(slug(&"a b ".repeat(60), "x").len() <= 41);
        assert_eq!(free_name(|n| ["a", "a-2"].contains(&n), "a"), "a-3");
    }
}
