import { useEffect, useState } from "react";
import { Area, Select, Slider, Text } from "../components/Fields";
import { api, errorText } from "../lib/api";
import Updates from "../components/Updates";
import YourData from "../components/YourData";
import type { AppSettings, UserProfile, VaultStatus } from "../lib/types";

export default function Settings({
  settings,
  onSettings,
  vault,
  onVault,
}: {
  settings: AppSettings;
  onSettings: (s: AppSettings) => void;
  vault: VaultStatus;
  onVault: () => void;
}) {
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

      <Vault vault={vault} onVault={onVault} />

      <YourData vaultOn={vault.enabled} />

      <h3 className="section">Defaults for new companions</h3>
      <p className="muted small">
        Open any character in the studio and press "Use as defaults" to make its sliders, voice, content and model settings the
        starting point for every new companion. Version 0.3.0 also kept a copy of the whole character there, liked replies
        included. Pressing it again, or resetting here, removes that copy.
      </p>
      <button
        onClick={async () => {
          await api.saveCharacterDefaults(null);
          setSaved("Defaults reset");
          setTimeout(() => setSaved(""), 1500);
        }}
      >
        Reset to Ember's defaults
      </button>

      <Updates />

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

function Vault({ vault, onVault }: { vault: VaultStatus; onVault: () => void }) {
  const [current, setCurrent] = useState("");
  const [pass, setPass] = useState("");
  const [again, setAgain] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const [error, setError] = useState("");

  async function run(f: () => Promise<void>, done: string) {
    setBusy(true);
    setError("");
    setMsg("");
    try {
      await f();
      setMsg(done);
      setCurrent("");
      setPass("");
      setAgain("");
      onVault();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const mismatch = pass && again && pass !== again;
  return (
    <>
      <h3 className="section">Vault</h3>
      <p className="muted small">
        {vault.enabled
          ? "On. Characters, chats, memories, your profile and engine keys are encrypted with your passphrase (Argon2id + XChaCha20-Poly1305). Ember asks for it every time it opens."
          : "Lock everything behind a passphrase. Characters, chats, memories, your profile and engine keys are encrypted on disk and can't be read without it."}
      </p>
      {vault.enabled && (
        <label className="field">
          <span className="field-label">Current passphrase</span>
          <input type="password" value={current} onChange={(e) => setCurrent(e.target.value)} />
        </label>
      )}
      <div className="two">
        <label className="field">
          <span className="field-label">{vault.enabled ? "New passphrase" : "Passphrase"}</span>
          <input type="password" value={pass} onChange={(e) => setPass(e.target.value)} />
        </label>
        <label className="field">
          <span className="field-label">Repeat it</span>
          <input type="password" value={again} onChange={(e) => setAgain(e.target.value)} />
          {mismatch && <span className="hint">They don't match.</span>}
        </label>
      </div>
      <p className="muted small">There is no recovery: if you forget the passphrase, the data is gone.</p>
      <div className="row">
        <button
          className="primary"
          disabled={busy || !pass || pass !== again || (vault.enabled && !current)}
          onClick={() => run(() => api.vaultSetPassphrase(vault.enabled ? current : null, pass), vault.enabled ? "Passphrase changed." : "Vault is on.")}
        >
          {busy ? "Working…" : vault.enabled ? "Change passphrase" : "Turn on vault"}
        </button>
        {vault.enabled && (
          <button className="danger" disabled={busy || !current} onClick={() => run(() => api.vaultDisable(current), "Vault is off.")}>
            Turn off vault
          </button>
        )}
      </div>
      {msg && <div className="ok small">{msg}</div>}
      {error && <div className="error small">{error}</div>}
    </>
  );
}
