import { useEffect, useState } from "react";
import { api, errorText } from "../lib/api";
import { GENERATE_IDEAS } from "../lib/defaults";
import type { Character, EngineConfig } from "../lib/types";

/** Describe a companion in a few sentences; the model writes the whole sheet. */
export default function CreateWithAI({ onDone, onCancel }: { onDone: (c: Character) => void; onCancel: () => void }) {
  const [text, setText] = useState("");
  const [engines, setEngines] = useState<EngineConfig[]>([]);
  const [engineId, setEngineId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    api.listEngines().then(setEngines).catch(() => {});
  }, []);

  async function go() {
    if (!text.trim() || busy) return;
    setBusy(true);
    setError("");
    try {
      onDone(await api.generateCharacter(text.trim(), engineId || null));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="modal-back">
      <div className="modal">
        <h2>Create a companion with AI</h2>
        <p className="muted small">
          Describe who you want: age, look, personality, job, world, how you know each other. The model writes the full sheet
          (sliders, backstory, voice, greetings, lore) and opens it in the studio for you to tune.
        </p>
        <textarea
          rows={5}
          autoFocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="A 31-year-old architect from Lisbon, confident and witty, secretly a hopeless romantic. We met on a delayed train…"
        />
        <div className="ideas">
          {GENERATE_IDEAS.map((idea) => (
            <button key={idea} className="chip-button" onClick={() => setText(idea)}>
              {idea.slice(0, 48)}…
            </button>
          ))}
        </div>
        <div className="row">
          <label className="field grow">
            <span className="field-label">Write it with</span>
            <select value={engineId} onChange={(e) => setEngineId(e.target.value)}>
              <option value="">Default engine</option>
              {engines.map((e) => (
                <option key={e.id} value={e.id}>
                  {e.name}
                </option>
              ))}
            </select>
          </label>
        </div>
        <p className="muted small">A bigger model writes richer characters. Every character Ember creates is an adult.</p>
        {error && <div className="error small">{error}</div>}
        <div className="row end">
          <button className="ghost" onClick={onCancel}>
            Cancel
          </button>
          <button className="primary" onClick={go} disabled={busy || !text.trim()}>
            {busy ? "Writing the character…" : "Create"}
          </button>
        </div>
      </div>
    </div>
  );
}
