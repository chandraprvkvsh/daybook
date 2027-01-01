// Everything the page asks of the Rust side. The shapes are those of crates/daybook-core and app/src-tauri.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const KINDS = ["task", "note", "journal", "reminder", "question", "action"] as const;
export type Kind = (typeof KINDS)[number];
export type Item = {
  id: number;
  utterance: number | null;
  kind: Kind;
  text: string;
  quote: string | null;
  date: string | null;
  /** HH:MM:SS */
  time: string | null;
  doubt: boolean;
  draft: string | null;
  answer: string | null;
  cites: number[];
  created: string;
  done: string | null;
  fired: string | null;
  need: "time" | "confirm" | "check" | null;
  rings: string | null;
  said: string | null;
  source: "voice" | "typed" | null;
};
export type Utterance = {
  id: number;
  text: string;
  source: "voice" | "typed";
  created: string;
  state: "waiting" | "sorted" | "held";
  note: string | null;
  unsure: boolean;
};
export type Board = { now: string; open: Item[]; check: Item[]; today: Item[]; unsorted: Utterance[]; doneToday: number };
export type Page = {
  day: string;
  journal: string;
  standup: string;
  journalEdited: boolean;
  standupEdited: boolean;
  plain: boolean;
  made: string;
  stale: boolean;
};
export type Day = { day: string; items: Item[]; page: Page | null };
export type Status = { waiting: number; sorting: boolean; server: string | null };
export type Theme = "system" | "light" | "dark";
export type Settings = {
  theme: Theme;
  language: "hinglish" | "hindi" | "english";
  letterKeys: boolean;
  speak: boolean;
  voiceEnglish: string;
  voiceHindi: string;
  speed: number;
  server: { envFile: string | null; model: string | null };
  folder: string;
  version: string;
  voices: string[];
};
export type Talk = {
  phase: "idle" | "listening" | "hearing" | "thinking" | "speaking";
  handsFree: boolean;
  level: number;
  seconds: number;
  heard: string | null;
  saying: string | null;
  note: string | null;
  error: string | null;
};
export type Wish = "press" | "release" | "cancel" | "converse" | "stop";
export type Models = { speech: boolean; voice: boolean; install: { running: boolean; line: string; error: string | null } };
export type Change = { kind?: Kind; text?: string; date?: string; time?: string; done?: boolean; checked?: boolean };

export function messageOf(e: unknown): string {
  if (typeof e === "object" && e !== null && "message" in e) return String(e.message);
  return String(e);
}

export const api = {
  status: () => invoke<Status>("status"),
  board: () => invoke<Board>("board"),
  list: (kind: Kind | null, search: string) => invoke<Item[]>("list", { kind, search }),
  day: (day: string) => invoke<Day>("day", { day }),
  days: () => invoke<string[]>("days"),
  hear: (text: string, kind: Kind | null = null) => invoke<number>("hear", { text, kind }),
  change: (id: number, change: Change) => invoke<null>("change", { id, change }),
  remove: (id: number) => invoke<null>("remove", { id }),
  removeUtterance: (id: number) => invoke<null>("remove_utterance", { id }),
  file: (id: number, kind: Kind) => invoke<null>("file", { id, kind }),
  retry: (id: number) => invoke<null>("retry", { id }),
  askAgain: (id: number) => invoke<null>("ask_again", { id }),
  mergeBack: (id: number) => invoke<null>("merge_back", { id }),
  undo: (again: boolean) => invoke<string | null>("undo", { again }),
  writePage: (day: string, over: boolean) => invoke<Day>("write_page", { day, over }),
  editPage: (day: string, what: { journal?: string; standup?: string }) =>
    invoke<null>("edit_page", { day, journal: what.journal ?? null, standup: what.standup ?? null }),
  settings: () => invoke<Settings>("settings"),
  saveSettings: (settings: Settings) => invoke<null>("save_settings", { settings }),
  chooseEnvFile: () => invoke<boolean>("choose_env_file"),
  forgetEnvFile: () => invoke<null>("forget_env_file"),
  checkServer: () => invoke<number>("check_server"),
  models: () => invoke<Models>("models"),
  install: (speech: boolean) => invoke<null>("install", { speech }),
  talk: (wish: Wish) => invoke<null>("talk", { wish }),
  talkState: () => invoke<Talk>("talk_state"),
};

type Events = { changed: null; talk: Talk; filed: [number, number[]]; go: string };

export function on<K extends keyof Events>(name: K, then: (payload: Events[K]) => void): () => void {
  const stop = listen<Events[K]>(name, (e) => then(e.payload));
  return () => void stop.then((f) => f());
}
