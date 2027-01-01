import { useState } from "react";
import { type Settings as All, api, messageOf } from "../bridge";
import { useDo } from "../doing";
import { useLoad } from "../hooks";

const VOICES: Record<string, string> = {
  af_heart: "Heart (American)", af_bella: "Bella (American)", af_nicole: "Nicole (American)", am_michael: "Michael (American)",
  am_fenrir: "Fenrir (American)", bf_emma: "Emma (British)", hf_alpha: "Alpha", hf_beta: "Beta", hm_omega: "Omega", hm_psi: "Psi",
};

export function Settings() {
  const { run } = useDo();
  const { data: s } = useLoad("settings", api.settings);
  const { data: models } = useLoad("models", api.models);
  const [check, setCheck] = useState<string | null>(null);
  if (!s) return null;
  const set = (change: Partial<All>) => run(api.saveSettings({ ...s, ...change }));
  const select = (label: string, value: string, options: [string, string][], then: (v: string) => void) => (
    <label className="setting">
      <span>{label}</span>
      <select value={value} onChange={(e) => then(e.target.value)}>
        {options.map(([v, name]) => (
          <option key={v} value={v}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
  const toggle = (label: string, hint: string, value: boolean, then: (v: boolean) => void) => (
    <label className="setting">
      <span>
        {label}
        <span className="hint block">{hint}</span>
      </span>
      <input type="checkbox" checked={value} onChange={(e) => then(e.target.checked)} />
    </label>
  );
  const voices = (hindi: boolean) => s.voices.filter((v) => v.startsWith("h") === hindi).map((v): [string, string] => [v, VOICES[v] ?? v]);
  const test = () => {
    setCheck("Asking…");
    api.checkServer().then(
      (ms) => setCheck(`It answers, in ${ms} ms.`),
      (e: unknown) => setCheck(messageOf(e)),
    );
  };
  const model = (name: string, here: boolean, size: string, speech: boolean) => (
    <div className="setting">
      <span>
        {name}
        <span className="hint block">{here ? "Installed" : `Not installed. The download is ${size}.`}</span>
      </span>
      {!here && (
        <button disabled={models?.install.running} onClick={() => run(api.install(speech))}>
          Download
        </button>
      )}
    </div>
  );
  return (
    <div className="settings">
      <header className="page-head">
        <h1>Settings</h1>
      </header>
      <section className="sheet" aria-label="Look and keys">
        <h2>Look and keys</h2>
        {select("Theme", s.theme, [["system", "Like the system"], ["light", "Light"], ["dark", "Dark"]], (theme) => set({ theme: theme as All["theme"] }))}
        {toggle("Single-letter keys", "1 to 6, J, K, C, E, S and others. Turn them off if speech control types for you", s.letterKeys, (letterKeys) => set({ letterKeys }))}
      </section>
      <section className="sheet" aria-label="Speaking">
        <h2>Speaking</h2>
        {select("You speak", s.language, [["hinglish", "Hindi and English mixed"], ["hindi", "Hindi"], ["english", "English"]], (language) => set({ language: language as All["language"] }))}
        {toggle("Speak the result after push-to-talk", "In a conversation it is always spoken", s.speak, (speak) => set({ speak }))}
        {select("Voice for English", s.voiceEnglish, voices(false), (voiceEnglish) => set({ voiceEnglish }))}
        {select("Voice for Hindi", s.voiceHindi, voices(true), (voiceHindi) => set({ voiceHindi }))}
        {select("Pace", String(s.speed), [["0.85", "Slow"], ["1", "Normal"], ["1.15", "Fast"], ["1.3", "Faster"]], (v) => set({ speed: Number(v) }))}
        {models && model("Speech to text", models.speech, "3 GB; it takes 1 GB afterwards", true)}
        {models && model("Voice", models.voice, "350 MB", false)}
        {models?.install.running && <p className="hint" role="status">{models.install.line}</p>}
        {models?.install.error && <p className="error">{models.install.error}</p>}
        <p className="hint">
          To talk from anywhere, give the command <code>daybook --talk</code> a shortcut in the keyboard settings of your desktop. It begins, and the next time it files.
        </p>
      </section>
      <section className="sheet" aria-label="Language model">
        <h2>Language model</h2>
        <p className="hint">
          An OpenAI-compatible server on this computer or in your own network sorts, answers and writes. Addresses on the internet are refused.
          The address and key are read when they are needed and never stored or shown here.
        </p>
        <div className="setting">
          <span>
            Settings from
            <span className="hint block">{s.server.envFile ?? "opencode, or the environment"}</span>
          </span>
          <span className="buttons">
            <button onClick={() => run(api.chooseEnvFile())}>Choose a file…</button>
            {s.server.envFile && (
              <button className="plain" onClick={() => run(api.forgetEnvFile())}>
                Forget it
              </button>
            )}
          </span>
        </div>
        <div className="setting">
          <span role="status">{check ?? "Without a server everything is kept and sorted later."}</span>
          <button onClick={test}>Test</button>
        </div>
      </section>
      <section className="sheet" aria-label="Your data">
        <h2>Your data</h2>
        <p className="hint">
          Everything is in one folder on this computer: <code>{s.folder}</code>. Sound is deleted as soon as it has become text. What you delete stays in the trash for 30 days.
        </p>
        <p className="hint">Daybook {s.version}</p>
      </section>
    </div>
  );
}
