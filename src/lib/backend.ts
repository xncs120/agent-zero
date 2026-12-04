import { addPluginListener, invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Rect } from "./geometry";

export type Platform = "windows" | "android";

export interface AppInfo {
  platform: Platform;
  version: string;
  folder: string;
}
export interface PcTarget {
  exe: string;
  title: string | null;
  click: string;
}
export interface GameInfo {
  id: string;
  name: string;
  pc: PcTarget | null;
  phone: { app: string } | null;
  scripts: number;
  images: number;
  problems: number;
}
export type InputKind = "number" | "text" | "yesno" | "choice" | "image" | "list";
export interface AskInfo {
  name: string;
  title: string;
  kind: InputKind;
  default: unknown;
  optional: boolean;
  min: number | null;
  max: number | null;
  options: string[];
}
export interface ScriptInfo {
  file: string;
  name: string;
  time: number;
  problems: number;
  asks: AskInfo[];
}
export interface FileText {
  text: string;
  version: string;
}
export interface Problem {
  file: string;
  line: number;
  message: string;
  warning: boolean;
}
export interface ImageEntry {
  name: string;
  width: number;
  height: number;
  near: boolean;
  shot: boolean;
}
/** What renaming an image, point or area changed. */
export interface Renamed {
  /** game.yaml and the scripts that use the name. */
  files: string[];
  /** Scripts that can't be read, so they still use the old name. */
  skipped: string[];
}
export interface ShotInfo {
  name: string;
  time: number;
  bytes: number;
}

export type Field = "target" | "images" | "area" | "names" | "number" | "seconds" | "formula" | "text" | "key" | "yesNo" | "vars" | "script" | "choice";
export interface Setting {
  key: string;
  title: string;
  kind: Field;
  default: string;
  options: string[];
}
export interface StepSpec {
  name: string;
  title: string;
  group: string;
  help: string;
  main: Setting;
  extra: Setting[];
  body: "no" | "steps";
}
export interface PlaceInfo {
  name: string;
  shape: number[];
}
export interface Vocabulary {
  images: string[];
  points: PlaceInfo[];
  areas: PlaceInfo[];
  scripts: string[];
  steps: StepSpec[];
  functions: string[];
}

export interface GameWindow {
  id: number;
  title: string;
  exe: string;
  width: number;
  height: number;
  minimized: boolean;
  elevated: boolean | null;
}
export interface Shot {
  name: string;
  width: number;
  height: number;
}
export interface Found {
  score: number;
  colour: number;
  rect: Rect;
  x: number;
  y: number;
}
export interface FindNow {
  places: Found[];
  minScore: number;
  minColour: number;
  ms: number;
  shot: Shot;
}
export interface RunInfo {
  id: string;
  game: string;
  file: string;
  name: string;
}
export type RunEvent =
  | { kind: "step"; file: string; line: number; text: string }
  | { kind: "finished"; text: string }
  | { kind: "stopped" }
  | { kind: "failed"; file: string; line: number; text: string };
export interface RunMessage {
  run: string;
  at: number;
  event: RunEvent;
}
export type Started = { kind: "ok"; run: RunInfo } | { kind: "problems"; problems: Problem[] };

export interface PhoneStatus {
  folder: string;
  filesAllowed: boolean;
  serviceOn: boolean;
  android: string;
  device: string;
}
export interface PhoneApp {
  name: string;
  app: string;
}

export interface Backend {
  appInfo(): Promise<AppInfo>;
  openFolder(game?: string): Promise<void>;

  listGames(): Promise<GameInfo[]>;
  addGame(name: string, text: string): Promise<string>;
  deleteGame(game: string): Promise<void>;

  readFile(game: string, file: string): Promise<FileText>;
  writeFile(game: string, file: string, text: string, version: string): Promise<FileText>;

  listScripts(game: string): Promise<ScriptInfo[]>;
  addScript(game: string, name: string, text: string): Promise<string>;
  /** Gives a script another file name and fixes the `run:` steps that use it. Returns the new file name. */
  renameScript(game: string, file: string, to: string): Promise<string>;
  deleteScript(game: string, file: string): Promise<void>;
  checkScript(game: string, file: string, text: string): Promise<Problem[]>;
  vocabulary(game: string): Promise<Vocabulary>;
  /** Renames an image, point or area, in game.yaml and every script that uses it. */
  renamePlace(game: string, from: string, to: string): Promise<Renamed>;

  listImages(game: string): Promise<ImageEntry[]>;
  readImage(game: string, name: string): Promise<ArrayBuffer>;
  readSource(game: string, name: string): Promise<ArrayBuffer>;
  saveImage(game: string, name: string, shot: string, rect: Rect): Promise<[number, number]>;
  deleteImage(game: string, name: string): Promise<void>;

  listShots(game: string): Promise<ShotInfo[]>;
  readShot(game: string, name: string): Promise<ArrayBuffer>;
  deleteShot(game: string, name: string): Promise<void>;
  /** A box in work-size units, and the size of the whole picture in those units. */
  toWork(width: number, height: number, rect: Rect): Promise<[Rect, number, number]>;

  // Windows
  pcStatus(): Promise<{ elevated: boolean; stopKey: string; stopKeyProblem: string | null }>;
  listWindows(): Promise<GameWindow[]>;
  takeShot(game: string, window: number | null, stamp: string): Promise<Shot>;
  findNow(game: string, image: string): Promise<FindNow>;
  runScript(game: string, file: string, text: string | null, answers: Record<string, unknown>, stamp: string): Promise<Started>;
  runStatus(): Promise<RunInfo | null>;
  stopRun(): Promise<void>;
  restartAsAdmin(): Promise<void>;
  onRun(listener: (m: RunMessage) => void): Promise<() => void>;

  // Android
  phoneStatus(): Promise<PhoneStatus>;
  openSettings(page: "files" | "service" | "app"): Promise<void>;
  showButton(): Promise<void>;
  listApps(): Promise<PhoneApp[]>;
}

const real: Backend = {
  appInfo: () => invoke("app_info"),
  openFolder: (game) => invoke("open_folder", { game: game ?? null }),
  listGames: () => invoke("list_games"),
  addGame: (name, text) => invoke("add_game", { name, text }),
  deleteGame: (game) => invoke("delete_game", { game }),
  readFile: (game, file) => invoke("read_file", { game, file }),
  writeFile: (game, file, text, version) => invoke("write_file", { game, file, text, version }),
  listScripts: (game) => invoke("list_scripts", { game }),
  addScript: (game, name, text) => invoke("add_script", { game, name, text }),
  renameScript: (game, file, to) => invoke("rename_script", { game, file, to }),
  deleteScript: (game, file) => invoke("delete_script", { game, file }),
  checkScript: (game, file, text) => invoke("check_script", { game, file, text }),
  renamePlace: (game, from, to) => invoke("rename_place", { game, from, to }),
  vocabulary: (game) => invoke("vocabulary", { game }),
  listImages: (game) => invoke("list_images", { game }),
  readImage: (game, name) => invoke("read_image", { game, name }),
  readSource: (game, name) => invoke("read_source", { game, name }),
  saveImage: (game, name, shot, rect) => invoke("save_image", { game, name, shot, rect }),
  deleteImage: (game, name) => invoke("delete_image", { game, name }),
  listShots: (game) => invoke("list_shots", { game }),
  readShot: (game, name) => invoke("read_shot", { game, name }),
  deleteShot: (game, name) => invoke("delete_shot", { game, name }),
  toWork: (width, height, rect) => invoke("to_work", { width, height, rect }),
  pcStatus: () => invoke("pc_status"),
  listWindows: () => invoke("list_windows"),
  takeShot: (game, window, stamp) => invoke("take_shot", { game, window, stamp }),
  findNow: (game, image) => invoke("find_now", { game, image }),
  runScript: (game, file, text, answers, stamp) => invoke("run_script", { game, file, text, answers, stamp }),
  runStatus: () => invoke("run_status"),
  stopRun: () => invoke("stop_run"),
  restartAsAdmin: () => invoke("restart_as_admin"),
  // On the phone the run happens in the service, which sends its events through the plugin.
  onRun: async (listener) => {
    if (!/Android/i.test(navigator.userAgent)) return listen<RunMessage>("run", (e) => listener(e.payload));
    const l = await addPluginListener<RunMessage>("agent", "run", listener);
    return () => void l.unregister();
  },
  phoneStatus: () => invoke("phone_status"),
  openSettings: (page) => invoke("open_settings", { page }),
  showButton: () => invoke("show_button"),
  listApps: () => invoke("list_apps"),
};

/** In a plain browser (during development) a pretend backend stands in for the app. */
export async function loadBackend(): Promise<Backend> {
  if (isTauri()) return real;
  return (await import("./mock")).mock;
}
