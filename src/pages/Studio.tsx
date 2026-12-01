import { useEffect, useRef, useState } from "react";
import type { View } from "../App";
import Avatar from "../components/Avatar";
import { Area, Chips, NumberField, Select, Slider, Text } from "../components/Fields";
import { api, errorText } from "../lib/api";
import { blankCharacter, PERSONALITY_SLIDERS, STAGES } from "../lib/defaults";
import type { Character, EngineConfig, Message } from "../lib/types";
import { MIN_AGE } from "../lib/types";

const TABS = [
  "Identity",
  "Appearance",
  "Personality",
  "Voice",
  "Backstory",
  "Relationship",
  "Content",
  "Greetings",
  "Model",
] as const;
type Tab = (typeof TABS)[number];

const cap = (s: string) => s[0].toUpperCase() + s.slice(1);

export default function Studio({ id, draft, go }: { id?: string; draft?: Character; go: (v: View) => void }) {
  const [c, setC] = useState<Character | null>(draft ?? null);
  const [tab, setTab] = useState<Tab>(draft && draft.age < MIN_AGE ? "Identity" : "Identity");
  const [error, setError] = useState(draft && draft.age < MIN_AGE ? "This card doesn't say how old the character is. Set an adult age (18 or over) to save it." : "");
  const [saved, setSaved] = useState("");
  const [engines, setEngines] = useState<EngineConfig[]>([]);
  const [models, setModels] = useState<string[]>([]);

  useEffect(() => {
    if (draft) return;
    if (id) api.getCharacter(id).then(setC).catch((e) => setError(errorText(e)));
    else setC(blankCharacter());
  }, [id, draft]);
  useEffect(() => {
    api.listEngines().then(setEngines);
  }, []);

  if (!c) return <div className="page" />;

  // Shallow-path updater: set("personality", {...}) style.
  const set = <K extends keyof Character>(k: K, v: Character[K]) => setC({ ...c, [k]: v });
  const sub = <K extends "appearance" | "personality" | "speech" | "backstory" | "relationship" | "content" | "model">(
    k: K,
    patch: Partial<Character[K]>,
  ) => setC({ ...c, [k]: { ...c[k], ...patch } });

  async function save() {
    setError("");
    try {
      const out = await api.saveCharacter(c!);
      setC(out);
      setSaved("Saved");
      setTimeout(() => setSaved(""), 1500);
      return out;
    } catch (e) {
      setError(errorText(e));
      return null;
    }
  }

  async function exportCard() {
    const saved = await save();
    if (!saved) return;
    const json = await api.exportCard(saved.id);
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([json], { type: "application/json" }));
    a.download = `${saved.name.replace(/[^\w-]+/g, "_")}.card.json`;
    a.click();
  }

  async function remove() {
    if (!c!.id) return go({ page: "characters" });
    if (!window.confirm(`Delete ${c!.name} and all their chats and memories?`)) return;
    await api.deleteCharacter(c!.id);
    go({ page: "characters" });
  }

  function pickAvatar(file: File) {
    const r = new FileReader();
    r.onload = () => set("avatar", r.result as string);
    r.readAsDataURL(file);
  }

  async function loadModels(engineId: string) {
    const e = engines.find((x) => x.id === (engineId || engines[0]?.id));
    if (!e) return;
    try {
      setModels(await api.engineModels(e));
    } catch (err) {
      setError(errorText(err));
    }
  }

  const ageBad = c.age < MIN_AGE;

  return (
    <div className="page studio">
      <header className="page-head">
        <div className="row">
          <button className="ghost" onClick={() => go({ page: "characters" })}>
            ← Characters
          </button>
          <h1>{c.name || "New character"}</h1>
        </div>
        <div className="row">
          {saved && <span className="saved">{saved}</span>}
          {c.id && <button onClick={() => go({ page: "chat", characterId: c.id })}>Chat</button>}
          <button onClick={exportCard}>Export card</button>
          <button className="danger" onClick={remove}>
            Delete
          </button>
          <button className="primary" onClick={save} disabled={ageBad || !c.name.trim()}>
            Save
          </button>
        </div>
      </header>
      {error && <div className="error">{error}</div>}

      <div className="studio-body">
        <nav className="tabs">
          {TABS.map((t) => (
            <button key={t} className={t === tab ? "active" : ""} onClick={() => setTab(t)}>
              {t}
            </button>
          ))}
        </nav>

        <section className="studio-form">
          {tab === "Identity" && (
            <>
              <div className="avatar-row">
                <Avatar src={c.avatar} name={c.name} size={96} />
                <div className="col">
                  <label className="button-like">
                    Choose picture
                    <input type="file" accept="image/*" hidden onChange={(e) => e.target.files?.[0] && pickAvatar(e.target.files[0])} />
                  </label>
                  {c.avatar && (
                    <button className="ghost" onClick={() => set("avatar", null)}>
                      Remove picture
                    </button>
                  )}
                </div>
              </div>
              <div className="two">
                <Text label="Name" value={c.name} onChange={(v) => set("name", v)} placeholder="Mia Laurent" />
                <NumberField
                  label="Age"
                  value={c.age}
                  min={MIN_AGE}
                  max={999}
                  onChange={(v) => set("age", v)}
                  hint={ageBad ? "Characters must be 18 or over." : undefined}
                />
                <Text label="Pronouns" value={c.pronouns} onChange={(v) => set("pronouns", v)} />
                <Text label="Occupation" value={c.occupation} onChange={(v) => set("occupation", v)} placeholder="Pastry chef" />
                <Text label="Lives in" value={c.location} onChange={(v) => set("location", v)} />
                <Chips label="Tags" value={c.tags} onChange={(v) => set("tags", v)} />
              </div>
              <Text label="Tagline" value={c.tagline} onChange={(v) => set("tagline", v)} placeholder="One line shown on the character card" />
            </>
          )}

          {tab === "Appearance" && (
            <>
              <div className="two">
                <Area label="Body" rows={2} value={c.appearance.body} onChange={(v) => sub("appearance", { body: v })} placeholder="Height, build" />
                <Area label="Face" rows={2} value={c.appearance.face} onChange={(v) => sub("appearance", { face: v })} />
                <Area label="Hair" rows={2} value={c.appearance.hair} onChange={(v) => sub("appearance", { hair: v })} />
                <Area label="Eyes" rows={2} value={c.appearance.eyes} onChange={(v) => sub("appearance", { eyes: v })} />
              </div>
              <Area label="Style" rows={2} value={c.appearance.style} onChange={(v) => sub("appearance", { style: v })} placeholder="How they usually dress" />
              <Text label="Current outfit" value={c.appearance.currentOutfit} onChange={(v) => sub("appearance", { currentOutfit: v })} />
              <h3 className="section">Pictures</h3>
              <p className="muted small">
                Used when the character sends a picture (local image engine, coming in a later version). Keep it a description of
                this fictional character, never a real person.
              </p>
              <Area label="Image prompt" rows={3} value={c.appearance.imagePrompt} onChange={(v) => sub("appearance", { imagePrompt: v })} />
              <Area
                label="Negative prompt"
                rows={2}
                value={c.appearance.imageNegativePrompt}
                onChange={(v) => sub("appearance", { imageNegativePrompt: v })}
              />
            </>
          )}

          {tab === "Personality" && (
            <>
              <div className="sliders">
                {PERSONALITY_SLIDERS.map((s) => (
                  <Slider
                    key={s.key}
                    label={s.label}
                    low={s.low}
                    high={s.high}
                    value={c.personality[s.key]}
                    onChange={(v) => sub("personality", { [s.key]: v })}
                  />
                ))}
              </div>
              <Chips label="Traits" value={c.personality.traits} onChange={(v) => sub("personality", { traits: v })} placeholder="e.g. bakes when stressed" />
              <div className="two">
                <Chips label="Likes" value={c.personality.likes} onChange={(v) => sub("personality", { likes: v })} />
                <Chips label="Dislikes" value={c.personality.dislikes} onChange={(v) => sub("personality", { dislikes: v })} />
              </div>
            </>
          )}

          {tab === "Voice" && (
            <>
              <Select
                label="Writing style"
                value={c.speech.style}
                onChange={(v) => sub("speech", { style: v })}
                options={[
                  { value: "texting", label: "Texting: short casual messages" },
                  { value: "roleplay", label: "Roleplay: dialogue with *actions*" },
                  { value: "prose", label: "Prose: novel-style paragraphs" },
                ]}
              />
              <div className="two">
                <Text label="Tone" value={c.speech.tone} onChange={(v) => sub("speech", { tone: v })} placeholder="dry, teasing, soft" />
                <Text label="Language" value={c.speech.language} onChange={(v) => sub("speech", { language: v })} />
              </div>
              <Text label="Vocabulary" value={c.speech.vocabulary} onChange={(v) => sub("speech", { vocabulary: v })} placeholder="slang, formal, Spanish words mixed in" />
              <Chips label="Catchphrases" value={c.speech.catchphrases} onChange={(v) => sub("speech", { catchphrases: v })} />
              <Slider label="Emoji" low="Never" high="Constantly" value={c.speech.emojiUse} onChange={(v) => sub("speech", { emojiUse: v })} />
            </>
          )}

          {tab === "Backstory" && (
            <>
              <Area label="History" rows={6} value={c.backstory.history} onChange={(v) => sub("backstory", { history: v })} />
              <Area label="Family" rows={3} value={c.backstory.family} onChange={(v) => sub("backstory", { family: v })} />
              <Area label="Goals and dreams" rows={3} value={c.backstory.goals} onChange={(v) => sub("backstory", { goals: v })} />
              <Chips label="Secrets (shared once trust is high)" value={c.backstory.secrets} onChange={(v) => sub("backstory", { secrets: v })} />
            </>
          )}

          {tab === "Relationship" && (
            <>
              <Select
                label="Where you two are"
                value={c.relationship.stage}
                onChange={(v) => sub("relationship", { stage: v })}
                options={STAGES.map((s) => ({ value: s, label: cap(s) }))}
              />
              <Area label="How you met" rows={3} value={c.relationship.howWeMet} onChange={(v) => sub("relationship", { howWeMet: v })} />
              <Area label="Shared history" rows={3} value={c.relationship.sharedHistory} onChange={(v) => sub("relationship", { sharedHistory: v })} />
              <Text label="What they call you" value={c.relationship.whatTheyCallUser} onChange={(v) => sub("relationship", { whatTheyCallUser: v })} placeholder="babe, by your name" />
              <h3 className="section">Right now</h3>
              <p className="muted small">These move on their own as you talk. Set them here to start from a different place.</p>
              <div className="two">
                <Slider label="Affection" value={c.relationship.affection} onChange={(v) => sub("relationship", { affection: v })} />
                <Slider label="Trust" value={c.relationship.trust} onChange={(v) => sub("relationship", { trust: v })} />
              </div>
              <Text label="Mood" value={c.relationship.mood} onChange={(v) => sub("relationship", { mood: v })} />
            </>
          )}

          {tab === "Content" && (
            <>
              <Select
                label="How explicit"
                value={c.content.explicitness}
                onChange={(v) => sub("content", { explicitness: v })}
                options={[
                  { value: "clean", label: "Clean: fade to black" },
                  { value: "suggestive", label: "Suggestive: romance and flirting" },
                  { value: "explicit", label: "Explicit: adult content allowed" },
                ]}
              />
              <Slider label="Romance" low="Platonic" high="Intensely romantic" value={c.content.romance} onChange={(v) => sub("content", { romance: v })} />
              <Chips label="Never bring up" value={c.content.avoidTopics} onChange={(v) => sub("content", { avoidTopics: v })} />
              <Area
                label="Extra instructions"
                rows={4}
                value={c.customInstructions}
                onChange={(v) => set("customInstructions", v)}
                hint="Added to the end of the character's instructions. {{char}} and {{user}} are replaced with names."
              />
            </>
          )}

          {tab === "Greetings" && (
            <>
              {(c.greetings.length ? c.greetings : [""]).map((g, i) => (
                <Area
                  key={i}
                  label={i === 0 ? "First message" : `Alternative greeting ${i}`}
                  rows={3}
                  value={g}
                  onChange={(v) => {
                    const next = [...(c.greetings.length ? c.greetings : [""])];
                    next[i] = v;
                    set("greetings", next);
                  }}
                />
              ))}
              <button className="ghost" onClick={() => set("greetings", [...c.greetings, ""])}>
                + Add another greeting
              </button>
              <Area
                label="Default scenario"
                rows={3}
                value={c.defaultScenario}
                onChange={(v) => set("defaultScenario", v)}
                hint="Used when a chat doesn't pick a scenario of its own."
              />
              <Area
                label="Example dialogue"
                rows={8}
                value={c.exampleDialogues}
                onChange={(v) => set("exampleDialogues", v)}
                placeholder={"{{user}}: Morning!\n{{char}}: Mm. Five more minutes. Bring coffee and I'll consider getting up."}
                hint="A few exchanges that show how they talk. The most effective way to set their voice."
              />
            </>
          )}

          {tab === "Model" && (
            <>
              <div className="two">
                <Select
                  label="Engine"
                  value={c.model.engineId}
                  onChange={(v) => {
                    sub("model", { engineId: v });
                    setModels([]);
                  }}
                  options={[{ value: "", label: "Default engine" }, ...engines.map((e) => ({ value: e.id, label: e.name }))]}
                />
                <label className="field">
                  <span className="field-label">Model</span>
                  <div className="row">
                    <input
                      list="model-list"
                      value={c.model.model}
                      placeholder="Engine default"
                      onChange={(e) => sub("model", { model: e.target.value })}
                    />
                    <button onClick={() => loadModels(c.model.engineId)}>Load list</button>
                  </div>
                  <datalist id="model-list">
                    {models.map((m) => (
                      <option key={m} value={m} />
                    ))}
                  </datalist>
                </label>
              </div>
              <div className="two">
                <Slider label="Temperature" min={0} max={2} step={0.05} value={c.model.temperature} onChange={(v) => sub("model", { temperature: v })} low="Predictable" high="Wild" />
                <Slider label="Min-p" min={0} max={0.5} step={0.01} value={c.model.minP} onChange={(v) => sub("model", { minP: v })} />
                <Slider label="Top-p" min={0} max={1} step={0.01} value={c.model.topP} onChange={(v) => sub("model", { topP: v })} />
                <Slider label="Repetition penalty" min={1} max={1.5} step={0.01} value={c.model.repeatPenalty} onChange={(v) => sub("model", { repeatPenalty: v })} />
                <NumberField label="Max reply tokens" value={c.model.maxTokens} min={16} max={8192} onChange={(v) => sub("model", { maxTokens: v })} />
                <NumberField
                  label="Context size (tokens)"
                  value={c.model.contextTokens}
                  min={1024}
                  max={1048576}
                  step={1024}
                  onChange={(v) => sub("model", { contextTokens: v })}
                  hint="Match the context the model is loaded with."
                />
              </div>
            </>
          )}
        </section>

        <Preview character={c} />
      </div>
    </div>
  );
}

/** A throwaway chat to try the character while editing. Nothing is saved. */
function Preview({ character }: { character: Character }) {
  const [history, setHistory] = useState<Message[]>([]);
  const [live, setLive] = useState("");
  const [busy, setBusy] = useState(false);
  const [input, setInput] = useState("");
  const [error, setError] = useState("");
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: "end" });
  }, [history, live]);

  const m = (role: Message["role"], text: string): Message => ({
    id: crypto.randomUUID(),
    chatId: "preview",
    role,
    variants: [text],
    active: 0,
    createdAt: new Date().toISOString(),
  });

  async function send() {
    const text = input.trim();
    if (!text || busy) return;
    const next = [...history, m("user", text)];
    setHistory(next);
    setInput("");
    setBusy(true);
    setError("");
    setLive("");
    try {
      const reply = await api.previewReply(character, next, (e) => {
        if (e.kind === "token") setLive((s) => s + e.text);
      });
      setHistory([...next, m("character", reply)]);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLive("");
      setBusy(false);
    }
  }

  return (
    <aside className="preview">
      <div className="preview-head">
        <span>Try it</span>
        <button className="ghost small" onClick={() => setHistory([])}>
          Clear
        </button>
      </div>
      <div className="preview-log">
        {history.length === 0 && !busy && (
          <p className="muted small">Say something to hear how {character.name.split(" ")[0] || "they"} sounds with the current settings.</p>
        )}
        {history.map((h) => (
          <div key={h.id} className={`bubble ${h.role}`}>
            {h.variants[0]}
          </div>
        ))}
        {busy && <div className="bubble character">{live || <span className="typing"><i /><i /><i /></span>}</div>}
        {error && <div className="error small">{error}</div>}
        <div ref={endRef} />
      </div>
      <div className="composer small">
        <input value={input} onChange={(e) => setInput(e.target.value)} onKeyDown={(e) => e.key === "Enter" && send()} placeholder="Say hi…" />
        <button onClick={send} disabled={busy}>
          Send
        </button>
      </div>
    </aside>
  );
}
