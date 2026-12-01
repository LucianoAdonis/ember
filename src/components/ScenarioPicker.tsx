import { useState } from "react";
import { blankScenario, SCENARIO_PRESETS } from "../lib/defaults";
import type { Character, Scenario } from "../lib/types";
import { Area, Text } from "./Fields";

export default function ScenarioPicker({
  character,
  onStart,
  onCancel,
}: {
  character: Character;
  onStart: (title: string, scenario: Scenario, greeting: number | null) => void;
  onCancel?: () => void;
}) {
  const [s, setS] = useState<Scenario>(blankScenario());
  const [greeting, setGreeting] = useState<number | null>(character.greetings.length ? 0 : null);
  const set = (patch: Partial<Scenario>) => setS({ ...s, ...patch });

  return (
    <div className="modal-back">
      <div className="modal">
        <h2>New chat with {character.name}</h2>
        <p className="muted small">Pick a scene, write your own, or leave it empty to just talk. The character knows the real time of day when no scene is set.</p>
        <div className="presets">
          <button className={!s.title && !s.setup ? "active" : ""} onClick={() => setS(blankScenario())}>
            Just talk
          </button>
          {SCENARIO_PRESETS.map((p) => (
            <button key={p.title} className={s.title === p.title ? "active" : ""} onClick={() => setS({ ...p })}>
              {p.title}
            </button>
          ))}
        </div>
        <div className="two">
          <Text label="Scene" value={s.title} onChange={(v) => set({ title: v })} />
          <Text label="Location" value={s.location} onChange={(v) => set({ location: v })} />
          <Text label="Time" value={s.timeOfDay} onChange={(v) => set({ timeOfDay: v })} />
          <Text label="Weather" value={s.weather} onChange={(v) => set({ weather: v })} />
        </div>
        <Text label={`${character.name} is wearing`} value={s.outfit} onChange={(v) => set({ outfit: v })} />
        <Area label="Setup" rows={3} value={s.setup} onChange={(v) => set({ setup: v })} hint="{{char}} and {{user}} are replaced with names." />
        <label className="check">
          <input type="checkbox" checked={s.narrator} onChange={(e) => set({ narrator: e.target.checked })} />
          Narrate the surroundings too
        </label>
        {character.greetings.length > 1 && (
          <label className="field">
            <span className="field-label">Opening message</span>
            <select value={greeting ?? -1} onChange={(e) => setGreeting(Number(e.target.value) < 0 ? null : Number(e.target.value))}>
              <option value={-1}>None, I'll start</option>
              {character.greetings.map((g, i) => (
                <option key={i} value={i}>
                  {g.slice(0, 80)}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="row end">
          {onCancel && (
            <button className="ghost" onClick={onCancel}>
              Cancel
            </button>
          )}
          <button
            className="primary"
            onClick={() => onStart(s.title || new Date().toLocaleDateString(undefined, { month: "short", day: "numeric" }), s, s.setup ? null : greeting)}
          >
            Start chat
          </button>
        </div>
      </div>
    </div>
  );
}
