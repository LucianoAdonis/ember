import { useState } from "react";
import { api, errorText } from "../lib/api";

const WORD = "ERASE";

/** Settings section: take everything out, or erase it. */
export default function YourData({ vaultOn }: { vaultOn: boolean }) {
  const [erasing, setErasing] = useState(false);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function exportAll() {
    setError("");
    try {
      const json = await api.exportEverything();
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([json], { type: "application/json" }));
      a.download = `ember-${new Date().toISOString().slice(0, 10)}.json`;
      a.click();
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function erase() {
    setBusy(true);
    setError("");
    try {
      await api.eraseEverything();
      window.location.reload();
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <>
      <h3 className="section">Your data</h3>
      <p className="muted small">
        Export writes your characters, chats, memories, ratings and profile to one JSON file, without engine keys.
        {vaultOn && " The file is not encrypted, even though your vault is on."} Ember can't import this file yet.
      </p>
      <div className="row">
        <button onClick={exportAll}>Export everything</button>
        {!erasing && (
          <button className="danger" onClick={() => setErasing(true)}>
            Erase everything…
          </button>
        )}
      </div>
      {erasing && (
        <>
          <label className="field">
            <span className="field-label">
              This deletes every character, chat, memory, setting and engine key, and turns the vault off. It can't be undone. Type {WORD} to
              confirm.
            </span>
            <input autoFocus value={typed} onChange={(e) => setTyped(e.target.value)} />
          </label>
          <div className="row">
            <button className="danger" disabled={busy || typed.trim() !== WORD} onClick={erase}>
              {busy ? "Erasing…" : "Erase everything"}
            </button>
            <button className="ghost" disabled={busy} onClick={() => (setErasing(false), setTyped(""))}>
              Cancel
            </button>
          </div>
        </>
      )}
      {error && <div className="error small">{error}</div>}
    </>
  );
}
