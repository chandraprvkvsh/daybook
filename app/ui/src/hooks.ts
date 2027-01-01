import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { type Talk, api, messageOf, on } from "./bridge";

export type Loaded<T> = { data: T | null; fail: string | null; reload: () => void };

/** Load now, when `key` changes, and whenever the database changes. What was there stays on the screen meanwhile. */
export function useLoad<T>(key: string, load: () => Promise<T>): Loaded<T> {
  const [state, setState] = useState<{ key: string; data: T | null; fail: string | null }>({ key, data: null, fail: null });
  const latest = useRef(load);
  const turn = useRef(0);
  useEffect(() => {
    latest.current = load;
  });
  const reload = useCallback(() => {
    const mine = ++turn.current;
    latest.current().then(
      (data) => mine === turn.current && setState({ key, data, fail: null }),
      (e: unknown) => mine === turn.current && setState((old) => ({ key, data: old.key === key ? old.data : null, fail: messageOf(e) })),
    );
  }, [key]);
  useEffect(() => {
    reload();
    const turns = turn;
    return () => {
      turns.current++;
    };
  }, [reload]);
  useEffect(() => on("changed", reload), [reload]);
  const mine = state.key === key;
  return { data: mine ? state.data : null, fail: mine ? state.fail : null, reload };
}

const subscribe = (then: () => void) => {
  window.addEventListener("hashchange", then);
  return () => window.removeEventListener("hashchange", then);
};

export const go = (path: string) => {
  window.location.hash = `#${path}`;
};

export function usePath(): string {
  return useSyncExternalStore(subscribe, () => window.location.hash).replace(/^#/, "") || "/";
}

const IDLE: Talk = { phase: "idle", handsFree: false, level: 0, seconds: 0, heard: null, saying: null, note: null, error: null };

export function useTalk(): Talk {
  const [talk, setTalk] = useState(IDLE);
  useEffect(() => {
    api.talkState().then(setTalk, () => undefined);
    return on("talk", setTalk);
  }, []);
  return talk;
}

export const inField = (e: Event) =>
  e.target instanceof HTMLElement && (e.target.matches("input, textarea, select") || e.target.isContentEditable);
