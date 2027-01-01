import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type Item, KINDS, api, messageOf, on } from "./bridge";
import { CaptureBar, type Filed } from "./CaptureBar";
import { Palette, Shortcuts } from "./Dialogs";
import { DoContext, type Doing } from "./doing";
import { go, inField, useLoad, usePath, useTalk } from "./hooks";
import { Icon, type IconName } from "./icons";
import { Detail } from "./Rows";
import { Journal } from "./screens/Journal";
import { Actions, All, Reminders } from "./screens/Lists";
import { Settings } from "./screens/Settings";
import { Today } from "./screens/Today";
import { NAMES, dayOf } from "./words";

export type ListProps = { open: (id: number) => void; openId: number | null };

const PLACES: [string, string, IconName][] = [
  ["/", "Today", "today"],
  ["/all", "All", "all"],
  ["/journal", "Journal", "journal"],
  ["/reminders", "Reminders", "reminder"],
  ["/actions", "Actions", "action"],
  ["/settings", "Settings", "settings"],
];
const GO: Record<string, string> = { t: "/", a: "/all", j: "/journal", s: "/journal", r: "/reminders", x: "/actions" };
/** A press shorter than this keeps listening until the next one. */
const TAP = 250;
const STAY = 7000;

export function App() {
  const path = usePath();
  const talk = useTalk();
  const status = useLoad("status", api.status).data;
  const settings = useLoad("settings", api.settings).data;
  const board = useLoad("board", api.board).data;
  const [openId, setOpenId] = useState<number | null>(null);
  const [toast, setToast] = useState<{ text: string; undo: boolean; bad: boolean; key: number } | null>(null);
  const [filed, setFiled] = useState<Filed | null>(null);
  const [dialog, setDialog] = useState<"keys" | "palette" | null>(null);
  const [spoken, setSpoken] = useState("");
  const item = useLoad(`item ${openId ?? ""}`, () => (openId === null ? Promise.resolve(null) : api.list(null, "").then((all) => all.find((i) => i.id === openId) ?? null))).data;

  const say = useCallback((text: string, undo: boolean, bad = false) => setToast({ text, undo, bad, key: Date.now() }), []);
  const doing = useMemo<Doing>(
    () => ({
      run: (what, done, after) => {
        void what
          .then(
            () => done && say(done, true),
            (e: unknown) => say(messageOf(e), false, true),
          )
          .finally(after);
      },
      copy: (text) => {
        navigator.clipboard.writeText(text).then(
          () => say("Copied", false),
          () => say("The clipboard cannot be used", false, true),
        );
      },
    }),
    [say],
  );

  useEffect(() => {
    if (!toast || toast.bad) return;
    const end = setTimeout(() => setToast(null), STAY);
    return () => clearTimeout(end);
  }, [toast]);
  useEffect(() => {
    if (!filed) return;
    const end = setTimeout(() => setFiled(null), STAY);
    return () => clearTimeout(end);
  }, [filed]);
  useEffect(() => {
    const theme = settings?.theme ?? "system";
    if (theme === "system") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = theme;
  }, [settings?.theme]);
  useEffect(() => on("go", go), []);
  useEffect(
    () =>
      on("filed", ([, ids]) => {
        void api.list(null, "").then((all) => {
          const items = ids.map((id) => all.find((i) => i.id === id)).filter((i): i is Item => i !== undefined);
          setFiled({ items, key: Date.now() });
          setSpoken(items.map((i) => `${NAMES[i.kind]} filed: ${i.text}. ${i.answer ?? ""}`).join(" ") || "Nothing to file");
        });
      }),
    [],
  );
  // The bucket may be changed while it is shown.
  const known = filed && { ...filed, items: filed.items.map((i) => board?.today.find((n) => n.id === i.id) ?? i) };

  const pressed = useRef(0);
  const phase = talk.phase;
  const press = useCallback(() => {
    if (phase === "hearing") {
      pressed.current = 0;
      void api.talk("release");
    } else {
      pressed.current = Date.now();
      void api.talk("press");
    }
  }, [phase]);
  const release = useCallback(() => {
    if (pressed.current && Date.now() - pressed.current > TAP) {
      pressed.current = 0;
      void api.talk("release");
    }
  }, []);

  const undo = useCallback(
    (again: boolean) =>
      void api.undo(again).then(
        (what) => {
          setFiled(null);
          say(what ? `${again ? "Did again" : "Undid"}: ${what.toLowerCase()}` : again ? "Nothing to do again" : "Nothing to undo", false);
        },
        (e: unknown) => say(messageOf(e), false, true),
      ),
    [say],
  );

  const letters = settings?.letterKeys ?? true;
  const goes = useRef(0);
  const filedOne = known?.items.length === 1 ? known.items[0] : undefined;
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      const ctrl = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      const stop = () => e.preventDefault();
      if (ctrl && e.shiftKey && e.code === "Space") {
        stop();
        if (!e.repeat) press();
        return;
      }
      if (ctrl && e.shiftKey && key === "l") {
        stop();
        void api.talk(talk.handsFree ? "stop" : "converse");
        return;
      }
      if (document.querySelector("dialog[open]")) return;
      if (ctrl && key === "k") {
        stop();
        setDialog("palette");
        return;
      }
      if (ctrl && key === ",") {
        stop();
        go("/settings");
        return;
      }
      if (e.key === "Escape") {
        if (phase !== "idle") void api.talk(talk.handsFree ? "stop" : "cancel");
        else if (inField(e)) (e.target as HTMLElement).blur();
        else if (openId !== null) {
          const row = document.querySelector<HTMLElement>(`[data-row="${openId}"]`);
          setOpenId(null);
          row?.focus();
        }
        return;
      }
      const digit = "123456".indexOf(e.key);
      const field = inField(e);
      if (field && (e.target as HTMLElement).id === "capture" && digit >= 0 && filedOne && !(e.target as HTMLTextAreaElement).value && letters) {
        stop();
        doing.run(api.change(filedOne.id, { kind: KINDS[digit] }), "Moved");
        return;
      }
      if (field) return;
      if (ctrl && key === "z") {
        stop();
        undo(e.shiftKey);
        return;
      }
      if (ctrl || e.altKey) return;
      const rows = [...document.querySelectorAll<HTMLElement>("main [data-row]")];
      const here = document.activeElement instanceof HTMLElement ? document.activeElement.closest<HTMLElement>("[data-row]") : null;
      const move = (by: number) => {
        stop();
        const next = here ? rows.indexOf(here) + by : by > 0 ? 0 : rows.length - 1;
        rows[Math.max(0, Math.min(rows.length - 1, next))]?.focus();
      };
      if (e.key === "ArrowDown") { move(1); return; }
      if (e.key === "ArrowUp") { move(-1); return; }
      const id = here ? Number(here.dataset.row) : null;
      if (id !== null && e.key === " ") {
        stop();
        const known = [...(board?.open ?? []), ...(board?.today ?? [])].find((i) => i.id === id);
        const done = known ? known.done !== null : here?.closest(".is-done") !== null;
        doing.run(api.change(id, { done: !done }), done ? "Opened again" : "Done");
        return;
      }
      if (id !== null && (e.key === "Delete" || e.key === "Backspace")) {
        stop();
        move(rows.at(-1) === here ? -1 : 1);
        if (openId === id) setOpenId(null);
        doing.run(api.remove(id), "Deleted");
        return;
      }
      if (!letters) return;
      if (Date.now() - goes.current < 1500 && GO[key]) {
        goes.current = 0;
        stop();
        go(GO[key]);
        return;
      }
      goes.current = 0;
      const later = (sel: string) => setTimeout(() => document.querySelector<HTMLElement>(sel)?.focus(), 60);
      if (key === "g") goes.current = Date.now();
      else if (key === "j") move(1);
      else if (key === "k") move(-1);
      else if (e.key === "?") setDialog("keys");
      else if (key === "c") {
        stop();
        document.getElementById("capture")?.focus();
      } else if (e.key === "/") {
        stop();
        go("/all");
        later("#search");
      } else if (digit >= 0 && (id !== null || filedOne)) {
        doing.run(api.change(id ?? filedOne?.id ?? 0, { kind: KINDS[digit] }), "Moved");
      } else if (id !== null && (key === "e" || key === "s")) {
        stop();
        setOpenId(id);
        later(key === "e" ? "#detail-text" : "#detail-date");
      }
    };
    const up = (e: KeyboardEvent) => {
      if (e.code === "Space" || e.key === "Control" || e.key === "Shift") release();
    };
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
    };
  }, [board, doing, filedOne, letters, openId, phase, press, release, talk.handsFree, undo]);

  const list: ListProps = { open: setOpenId, openId };
  const needs = (board?.unsorted.length ?? 0) + (board?.open.filter((i) => i.need).length ?? 0);
  return (
    <DoContext.Provider value={doing}>
      <div className="shell">
        <a className="skip" href="#capture" onClick={(e) => (e.preventDefault(), document.getElementById("capture")?.focus())}>
          Skip to typing
        </a>
        <nav className="side" aria-label="Screens">
          <div className="brand">
            <svg width="26" height="26" viewBox="0 0 26 26" aria-hidden="true">
              <rect width="26" height="26" rx="7" />
              <path d="M7 11v4M10 8.5v9M13 6.5v13M16 10v6M19 11.5v3" />
            </svg>
            <span>Daybook</span>
          </div>
          <ul>
            {PLACES.map(([to, name, icon]) => (
              <li key={to}>
                <a href={`#${to}`} aria-current={path === to ? "page" : undefined} title={name}>
                  <Icon name={icon} />
                  <span>{name}</span>
                  {to === "/" && needs > 0 && <span className="count" aria-label={`${needs} need you`}>{needs}</span>}
                </a>
              </li>
            ))}
          </ul>
          <div className="side-foot">
            {status?.server && (
              <a className="chip warn" href="#/settings" title={status.server}>
                <Icon name="warn" size={15} /> <span>Offline</span>
              </a>
            )}
            <button className="plain" onClick={() => setDialog("keys")} title="Keys">
              <Icon name="keyboard" /> <span>Keys</span> <kbd>?</kbd>
            </button>
          </div>
        </nav>
        <div className="work">
          <main tabIndex={-1}>
            <div className="page">
              {path === "/" && <Today {...list} />}
              {path === "/all" && <All {...list} />}
              {path === "/journal" && <Journal {...list} />}
              {path === "/reminders" && <Reminders {...list} />}
              {path === "/actions" && <Actions {...list} />}
              {path === "/settings" && <Settings />}
            </div>
          </main>
          {item && <Detail key={item.id} item={item} close={() => setOpenId(null)} open={setOpenId} />}
          <CaptureBar talk={talk} status={status} filed={known} today={board?.now.slice(0, 10) ?? dayOf(new Date())} press={press} release={release} />
        </div>
        {toast && (
          <div className={`toast ${toast.bad ? "bad" : ""}`} role={toast.bad ? "alert" : "status"} key={toast.key}>
            {toast.text}
            {toast.undo && (
              <button className="plain" onClick={() => undo(false)}>
                Undo <kbd>Ctrl Z</kbd>
              </button>
            )}
            {toast.bad && (
              <button className="square small" aria-label="Close" onClick={() => setToast(null)}>
                <Icon name="close" size={15} />
              </button>
            )}
          </div>
        )}
        <div className="hidden" role="status">
          {spoken}
        </div>
        {dialog === "keys" && <Shortcuts close={() => setDialog(null)} />}
        {dialog === "palette" && <Palette close={() => setDialog(null)} open={setOpenId} places={PLACES} />}
      </div>
    </DoContext.Provider>
  );
}
