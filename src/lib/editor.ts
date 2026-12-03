import { type ComputedRef, type InjectionKey, type Ref, inject } from "vue";
import type { Problem, Vocabulary } from "./backend";
import type { ListRef, ScriptView, StepView } from "./scriptDoc";

/** What the parts of the editor share. */
export interface Editor {
  game: string;
  view: ComputedRef<ScriptView>;
  words: Ref<Vocabulary>;
  problems: Ref<Problem[]>;
  /** Makes one change to the script. Can be undone. */
  change(f: (v: ScriptView) => void): void;
  /** Opens the list of steps to choose from. */
  add(list: ListRef, index: number): void;
  /** Runs one step alone. Not on phones. */
  try: ((v: StepView) => void) | null;
  /** Looks at the game's images and names again. */
  reload(): Promise<void>;
  /** The line that something outside pointed at. */
  wanted: Ref<number>;
}

export const EDITOR: InjectionKey<Editor> = Symbol("editor");
export const useEditor = (): Editor => inject(EDITOR)!;

export const GROUPS = ["Act", "Wait", "Repeat", "More"];
export const colour = (group: string) => `var(--${group === "" ? "own" : group.toLowerCase()})`;
