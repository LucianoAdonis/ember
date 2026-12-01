import { useEffect, useState } from "react";
import { Area, Select, Slider, Text } from "../components/Fields";
import { api, errorText } from "../lib/api";
import type { AppSettings, UserProfile } from "../lib/types";

export default function Settings({ settings, onSettings }: { settings: AppSettings; onSettings: (s: AppSettings) => void }) {
  const [s, setS] = useState(settings);
  const [p, setP] = useState<UserProfile | null>(null);
  const [saved, setSaved] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    api.getProfile().then(setP);
  }, []);

  async function save() {
    setError("");
    try {
      await api.saveSettings(s);
      if (p) await api.saveProfile(p);
      onSettings(s);
      setSaved("Saved");
      setTimeout(() => setSaved(""), 1500);
    } catch (e) {
      setError(errorText(e));
    }
  }

  return (
    <div className="page narrow">
      <header className="page-head">
        <h1>Settings</h1>
        <div className="row">
          {saved && <span className="saved">{saved}</span>}
          <button className="primary" onClick={save}>
            Save
          </button>
        </div>
      </header>
      {error && <div className="error">{error}</div>}

      <h3 className="section">About you</h3>
      <p className="muted small">Every character knows this about you.</p>
      {p && (
        <>
          <div className="two">
            <Text label="Your name" value={p.name} onChange={(v) => setP({ ...p, name: v })} />
            <Text label="Pronouns" value={p.pronouns} onChange={(v) => setP({ ...p, pronouns: v })} />
          </div>
          <Area label="About you" rows={3} value={p.about} onChange={(v) => setP({ ...p, about: v })} placeholder="Job, hobbies, what you look like" />
        </>
      )}

      <h3 className="section">Chat</h3>
      <Select
        label="How replies arrive"
        value={s.delivery}
        onChange={(v) => setS({ ...s, delivery: v })}
        options={[
          { value: "delayed", label: "Like texting: typing indicator, then the whole message" },
          { value: "stream", label: "Live: watch the text being written" },
        ]}
      />
      {s.delivery === "delayed" && (
        <Slider label="Typing speed (characters per second)" min={8} max={80} value={s.typingCps} onChange={(v) => setS({ ...s, typingCps: v })} low="Slow, realistic" high="Fast" />
      )}
      <label className="check">
        <input type="checkbox" checked={s.autoReflect} onChange={(e) => setS({ ...s, autoReflect: e.target.checked })} />
        Let characters remember things and change their mood as you talk (one extra short model call per message)
      </label>
      <label className="check">
        <input type="checkbox" checked={s.autoSuggest} onChange={(e) => setS({ ...s, autoSuggest: e.target.checked })} />
        Suggest three replies after each message
      </label>

      <h3 className="section">Look</h3>
      <Select
        label="Theme"
        value={s.theme}
        onChange={(v) => setS({ ...s, theme: v })}
        options={[
          { value: "dark", label: "Dark" },
          { value: "light", label: "Light" },
        ]}
      />
    </div>
  );
}
