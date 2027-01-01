import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import type { Board, Item, Talk } from "../bridge";
import { blocks, due, isLate, soon } from "../words";

const calls: [string, unknown][] = [];
let board: Board;
const listeners: Record<string, (e: { payload: unknown }) => void> = {};
const IDLE: Talk = { phase: "idle", handsFree: false, level: 0, seconds: 0, heard: null, saying: null, note: null, error: null };

vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, then: (e: { payload: unknown }) => void) => {
    listeners[name] = then;
    return Promise.resolve(() => undefined);
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (name: string, args: unknown) => {
    calls.push([name, args]);
    const answers: Record<string, unknown> = {
      board,
      list: board.today,
      status: { waiting: 0, sorting: false, server: null },
      settings: { theme: "dark", letterKeys: true, server: {}, voices: [] },
      talk_state: IDLE,
      undo: "Done",
      hear: 1,
    };
    return Promise.resolve(answers[name] ?? null);
  },
}));

const { App } = await import("../App");

function item(id: number, change: Partial<Item>): Item {
  return {
    id, utterance: id, kind: "task", text: `item ${id}`, quote: null, date: null, time: null, doubt: false, draft: null, answer: null, cites: [],
    created: "2027-01-07T09:00:00", done: null, fired: null, need: null, rings: null, said: "said", source: "voice", ...change,
  };
}

const did = (name: string) => calls.filter(([n]) => n === name).map(([, a]) => a);

beforeEach(() => {
  calls.length = 0;
  window.location.hash = "";
  const milk = item(1, { text: "buy milk", date: "2027-01-07" });
  const mail = item(2, { kind: "action", text: "mail Asha", need: "confirm", draft: "<b>Running late</b>" });
  board = { now: "2027-01-07T10:00:00", open: [milk, mail], check: [], today: [milk, mail], unsorted: [], doneToday: 0 };
});

test("an action can only be copied, kept or dismissed, and its text is only text", async () => {
  render(<App />);
  const needs = await screen.findByRole("region", { name: "Needs you" });
  expect(within(needs).getByText("<b>Running late</b>")).toBeTruthy();
  const names = within(needs).getAllByRole("button").map((b) => b.textContent.trim());
  expect(names).toEqual(["mail Asha", "Copy text", "Make it a task", "I did it", "Dismiss"]);
});

test("a list is worked with the keyboard", async () => {
  const user = userEvent.setup();
  render(<App />);
  const row = await within(await screen.findByRole("region", { name: "Due today" })).findByRole("button", { name: /buy milk/ });
  act(() => row.focus());
  await user.keyboard(" ");
  expect(did("change")).toEqual([{ id: 1, change: { done: true } }]);
  await user.keyboard("2");
  expect(did("change")[1]).toEqual({ id: 1, change: { kind: "note" } });
  await user.keyboard("{Control>}z{/Control}");
  expect(did("undo")).toEqual([{ again: false }]);
  act(() => row.focus());
  await user.keyboard("{Delete}");
  expect(did("remove")).toEqual([{ id: 1 }]);
});

test("letters and digits in the field are only text", async () => {
  const user = userEvent.setup();
  render(<App />);
  await user.type(await screen.findByLabelText("Say it or type it"), "2 kg rice j e ?{Enter}");
  expect(did("hear")).toEqual([{ text: "2 kg rice j e ?", kind: null }]);
  expect(did("change")).toEqual([]);
  await waitFor(() => expect(screen.getByLabelText<HTMLTextAreaElement>("Say it or type it").value).toBe(""));
});

test("push-to-talk follows the key, and escape discards", async () => {
  const user = userEvent.setup();
  render(<App />);
  await screen.findByText("Due today");
  await user.keyboard("{Control>}{Shift>}[Space>]");
  expect(did("talk")).toEqual([{ wish: "press" }]);
  act(() => listeners.talk?.({ payload: { ...IDLE, phase: "hearing" } }));
  expect(await screen.findByText(/Listening. Let go/)).toBeTruthy();
  await new Promise((f) => setTimeout(f, 300));
  await user.keyboard("[/Space]{/Shift}{/Control}");
  expect(did("talk")).toEqual([{ wish: "press" }, { wish: "release" }]);
  await user.keyboard("{Escape}");
  expect(did("talk").at(-1)).toEqual({ wish: "cancel" });
});

test("what was filed can be moved with one digit", async () => {
  const user = userEvent.setup();
  render(<App />);
  await screen.findByText("Due today");
  act(() => listeners.filed?.({ payload: [1, [1]] }));
  await screen.findByRole("group", { name: "Change the bucket" });
  screen.getByLabelText("Say it or type it").focus();
  await user.keyboard("4");
  expect(did("change")).toEqual([{ id: 1, change: { kind: "reminder" } }]);
});

test("dates are said as people say them", () => {
  const at = (date: string, time: string | null = null) => due({ date, time }, "2027-01-07");
  expect([at("2027-01-07", "17:00:00"), at("2027-01-08"), at("2027-01-11"), at("2027-02-01"), at("2028-01-01")]).toEqual([
    "Today, 17:00", "Tomorrow", "Mon", "1 Feb", "1 Jan 2028",
  ]);
  expect(isLate(item(1, { date: "2027-01-07" }), "2027-01-07T23:00:00")).toBe(false);
  expect(isLate(item(1, { date: "2027-01-07", time: "09:00:00" }), "2027-01-07T10:00:00")).toBe(true);
  expect(soon(new Date(2027, 0, 31, 23, 30)).map((s) => `${s.date} ${s.time}`)).toEqual(["2027-02-01 00:30", "2027-02-01 20:00", "2027-02-01 09:00"]);
});

test("a standup is read into its parts", () => {
  expect(blocks("**Done**\n- a\n- b\n\n**Next**\n- c")).toEqual([{ title: "Done", lines: ["a", "b"] }, { title: "Next", lines: ["c"] }]);
});
