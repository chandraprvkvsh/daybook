import { useEffect, useRef, useState } from "react";
import { type Item, KINDS, type Status, type Talk, api } from "./bridge";
import { useDo } from "./doing";
import { Icon } from "./icons";
import { NAMES, due } from "./words";

export type Filed = { items: Item[]; key: number };

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
const BARS = [0.35, 0.6, 0.85, 1, 0.8, 0.55, 0.3];

function Meter({ level }: { level: number }) {
  return (
    <span className="meter" aria-hidden="true">
      {BARS.map((b, n) => (
        <span key={n} style={{ transform: `scaleY(${Math.max(0.12, Math.min(1, level * 1.3) * b)})` }} />
      ))}
    </span>
  );
}

const PHASES: Record<Talk["phase"], string> = {
  idle: "",
  listening: "Listening. Just speak.",
  hearing: "Hearing you…",
  thinking: "One moment…",
  speaking: "Speaking. You can interrupt.",
};

export function CaptureBar({ talk, status, filed, today, press, release }: {
  talk: Talk;
  status: Status | null;
  filed: Filed | null;
  today: string;
  press: () => void;
  release: () => void;
}) {
  const { run } = useDo();
  const [text, setText] = useState("");
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = box.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = `${Math.min(160, el.scrollHeight)}px`;
    }
  }, [text]);
  const send = () => {
    if (!text.trim()) return;
    // The words stay in the field until they are safe.
    run(api.hear(text).then(() => setText("")));
  };
  const active = talk.phase !== "idle";
  const only = filed?.items.length === 1 ? filed.items[0] : undefined;
  return (
    <div className={`dock ${active ? "is-active" : ""} ${talk.handsFree ? "hands-free" : ""}`}>
      {(talk.error ?? talk.note) && (
        <p className={talk.error ? "dock-line error" : "dock-line"} role={talk.error ? "alert" : "status"}>
          {talk.error ?? talk.note}
        </p>
      )}
      {active && talk.handsFree && (talk.saying ?? talk.heard) && <p className="dock-line said">{talk.saying ?? `“${talk.heard ?? ""}”`}</p>}
      {!active && filed && filed.items.length > 0 && (
        <div className="dock-line filed" key={filed.key}>
          {only ? (
            <>
              <span className={`badge ${only.kind}`}>
                <Icon name={only.kind} size={15} /> {NAMES[only.kind]}
              </span>
              <span className="filed-text">
                {only.text}
                {due(only, today) && ` · ${due(only, today) ?? ""}`}
              </span>
              <span className="filed-keys" role="group" aria-label="Change the bucket">
                {KINDS.map((k, n) => (
                  <button key={k} className="square small" aria-label={`Make it a ${NAMES[k].toLowerCase()}`} aria-pressed={only.kind === k} title={`${NAMES[k]} (${n + 1})`} onClick={() => run(api.change(only.id, { kind: k }), `Moved to ${NAMES[k].toLowerCase()}`)}>
                    <Icon name={k} size={15} />
                  </button>
                ))}
              </span>
            </>
          ) : (
            <span className="filed-text">
              {filed.items.length} items filed: {filed.items.map((i) => i.text).join(", ")}
            </span>
          )}
          <button className="plain" onClick={() => run(api.undo(false))}>
            Undo
          </button>
        </div>
      )}
      <div className="bar">
        <button
          className="mic"
          aria-label={talk.phase === "hearing" && !talk.handsFree ? "Stop and file" : "Speak"}
          aria-pressed={active}
          disabled={talk.handsFree}
          onPointerDown={(e) => e.button === 0 && press()}
          onPointerUp={release}
          onKeyDown={(e) => {
            if ((e.key === "Enter" || e.key === " ") && !e.repeat) {
              e.preventDefault();
              press();
            }
          }}
          onKeyUp={(e) => (e.key === "Enter" || e.key === " ") && release()}
        >
          <Icon name={talk.phase === "hearing" && !talk.handsFree ? "stop" : "mic"} size={20} />
        </button>
        {active ? (
          <div className="live">
            <Meter level={talk.phase === "listening" || talk.phase === "hearing" ? talk.level : 0} />
            <span className="still-dot" aria-hidden="true" />
            <span>{talk.handsFree ? PHASES[talk.phase] : talk.phase === "thinking" ? "Turning speech into text…" : "Listening. Let go or tap to file."}</span>
            {talk.phase === "hearing" && <span className="number">{clock(talk.seconds)}</span>}
          </div>
        ) : (
          <textarea
            ref={box}
            id="capture"
            rows={1}
            aria-label="Say it or type it"
            placeholder="Say it or type it. Sorting comes by itself."
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                send();
              }
            }}
          />
        )}
        {active ? (
          <button className="plain" onClick={() => void api.talk(talk.handsFree ? "stop" : "cancel")}>
            {talk.handsFree ? "End" : "Discard"} <kbd>Esc</kbd>
          </button>
        ) : text.trim() ? (
          <button className="primary square" aria-label="File it" onClick={send}>
            <Icon name="send" />
          </button>
        ) : (
          <button className="converse" onClick={() => void api.talk("converse")}>
            <Icon name="talk" /> Conversation
          </button>
        )}
      </div>
      {!active && status && status.waiting > 0 && (
        <p className="dock-line hint" role="status">
          {status.server ? `${status.waiting} kept, not sorted yet: ${status.server}.` : "Sorting…"}
        </p>
      )}
    </div>
  );
}
