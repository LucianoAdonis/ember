import { useState } from "react";
import { api, errorText } from "../lib/api";

export default function Unlock({ onUnlocked }: { onUnlocked: () => void }) {
  const [pass, setPass] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function unlock() {
    if (!pass || busy) return;
    setBusy(true);
    setError("");
    try {
      await api.vaultUnlock(pass);
      onUnlocked();
    } catch (e) {
      setError(errorText(e));
      setPass("");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="gate">
      <div className="gate-card">
        <div className="brand big">
          <span className="brand-mark">◆</span> Ember
        </div>
        <p>Your companions are locked in the vault.</p>
        <input
          type="password"
          autoFocus
          placeholder="Passphrase"
          value={pass}
          onChange={(e) => setPass(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && unlock()}
        />
        {error && <div className="error small">{error}</div>}
        <button className="primary" onClick={unlock} disabled={busy || !pass}>
          {busy ? "Unlocking…" : "Unlock"}
        </button>
        <p className="muted small">There is no way to recover a forgotten passphrase.</p>
      </div>
    </div>
  );
}
