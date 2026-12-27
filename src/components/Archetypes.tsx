import { useEffect, useState } from "react";
import { api, errorText } from "../lib/api";
import { PERSONALITY_SLIDERS, STAGE_LEVELS, STAGES } from "../lib/defaults";
import type { Archetype, Character } from "../lib/types";
import { MIN_AGE } from "../lib/types";
import { NumberField, Select, Slider, Text } from "./Fields";

const PRONOUNS = ["she/her", "he/him", "they/them"];

/** Cards for every ready-made character. */
export function ArchetypeGallery({ onPick }: { onPick: (a: Archetype) => void }) {
  const [list, setList] = useState<Archetype[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    api.listArchetypes().then(setList).catch((e) => setError(errorText(e)));
  }, []);
  return (
    <>
      {error && <div className="error small">{error}</div>}
      <div className="archetypes">
        {list.map((a) => (
          <button key={a.id} className="archetype" onClick={() => onPick(a)}>
            <strong>{a.title}</strong>
            <span>{a.blurb}</span>
          </button>
        ))}
      </div>
    </>
  );
}

/** The few things most people change first. Everything else stays editable in the studio. */
export function ArchetypeTweak({
  archetype,
  onStart,
  onStudio,
  onCancel,
}: {
  archetype: Archetype;
  onStart: (saved: Character) => void;
  onStudio: (draft: Character) => void;
  onCancel: () => void;
}) {
  const [c, setC] = useState<Character>(archetype.character);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const set = (patch: Partial<Character>) => setC({ ...c, ...patch });
  const ready = !!c.name.trim() && c.age >= MIN_AGE;

  async function start() {
    setBusy(true);
    setError("");
    try {
      onStart(await api.saveCharacter(c));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <div className="modal-back">
      <div className="modal">
        <h2>{archetype.title}</h2>
        <p className="muted small">{archetype.blurb}</p>
        <div className="two">
          <Text label="Name" value={c.name} onChange={(v) => set({ name: v })} />
          <NumberField
            label="Age"
            value={c.age}
            min={MIN_AGE}
            max={999}
            onChange={(v) => set({ age: v })}
            hint={c.age < MIN_AGE ? "Characters must be 18 or over." : undefined}
          />
          <Select
            label="Pronouns"
            value={c.pronouns}
            onChange={(v) => set({ pronouns: v })}
            options={PRONOUNS.map((p) => ({ value: p, label: p }))}
          />
          <Select
            label="You two are"
            value={c.relationship.stage}
            onChange={(stage) => set({ relationship: { ...c.relationship, stage, ...STAGE_LEVELS[stage] } })}
            options={STAGES.map((s) => ({ value: s, label: s[0].toUpperCase() + s.slice(1) }))}
          />
          {PERSONALITY_SLIDERS.filter((s) => archetype.knobs.includes(s.key)).map((s) => (
            <Slider
              key={s.key}
              label={s.label}
              low={s.low}
              high={s.high}
              value={c.personality[s.key]}
              onChange={(v) => set({ personality: { ...c.personality, [s.key]: v } })}
            />
          ))}
        </div>
        {c.relationship.stage !== archetype.character.relationship.stage && (
          <p className="muted small">
            How you met and the opening messages stay as written. To change them, choose "Change everything" and open Relationship or
            Greetings.
          </p>
        )}
        {error && <div className="error small">{error}</div>}
        <div className="row end">
          <button className="ghost" onClick={onCancel}>
            Cancel
          </button>
          <button onClick={() => onStudio(c)}>Change everything</button>
          <button className="primary" onClick={start} disabled={busy || !ready}>
            Save and chat
          </button>
        </div>
      </div>
    </div>
  );
}
