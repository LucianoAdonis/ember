import { useEffect, useRef, useState } from "react";
import type { View } from "../App";
import Avatar from "../components/Avatar";
import { Area, Chips, NumberField, Select, Slider, Text } from "../components/Fields";
import { api, errorText } from "../lib/api";
import { CUSTOM_SLIDER_IDEAS, PERSONALITY_SLIDERS, STAGES } from "../lib/defaults";
import type { Character, EngineConfig, Feedback, Message } from "../lib/types";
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
  "Lore",
  "Memory",
  "Training",
  "Model",
] as const;
type Tab = (typeof TABS)[number];

const cap = (s: string) => s[0].toUpperCase() + s.slice(1);

export default function Studio({ id, draft, go }: { id?: string; draft?: Character; go: (v: View) => void }) {
  const [c, setC] = useState<Character | null>(draft ?? null);
  const [tab, setTab] = useState<Tab>("Identity");
  const [error, setError] = useState(draft && draft.age < MIN_AGE ? "This card doesn't say how old the character is. Set an adult age (18 or over) to save it." : "");
  const [saved, setSaved] = useState("");
  const [engines, setEngines] = useState<EngineConfig[]>([]);
  const [models, setModels] = useState<string[]>([]);
  const [refineText, setRefineText] = useState("");
  const [refining, setRefining] = useState(false);
  const [undo, setUndo] = useState<Character | null>(null);

  useEffect(() => {
    if (draft) return;
    if (id) api.getCharacter(id).then(setC).catch((e) => setError(errorText(e)));
    else api.newCharacter().then(setC);
  }, [id, draft]);
  useEffect(() => {
    api.listEngines().then(setEngines);
  }, []);

  if (!c) return <div className="page" />;

  // Shallow-path updater: set("personality", {...}) style.
  const set = <K extends keyof Character>(k: K, v: Character[K]) => setC({ ...c, [k]: v });
  const sub = <K extends "appearance" | "personality" | "speech" | "backstory" | "relationship" | "content" | "model" | "consistency">(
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
    try {
      await api.deleteCharacter(c!.id);
    } catch (e) {
      return setError(errorText(e));
    }
    go({ page: "characters" });
  }

  async function refine() {
    if (!refineText.trim() || refining) return;
    setRefining(true);
    setError("");
    try {
      const next = await api.refineCharacter(c!, refineText.trim());
      setUndo(c);
      setC(next);
      setRefineText("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setRefining(false);
    }
  }

  async function useAsDefaults() {
    await api.saveCharacterDefaults(c!);
    setSaved("New companions will start from these settings");
    setTimeout(() => setSaved(""), 2500);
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
          <button onClick={useAsDefaults} title="New companions start from this character's settings">
            Use as defaults
          </button>
          <button className="danger" onClick={remove}>
            Delete
          </button>
          <button className="primary" onClick={save} disabled={ageBad || !c.name.trim()}>
            Save
          </button>
        </div>
      </header>
      {error && <div className="error">{error}</div>}
      <div className="refine">
        <span className="refine-label">✦ Ask AI to change</span>
        <input
          value={refineText}
          placeholder='e.g. "make her more playful and a little jealous, add a backstory about growing up by the sea"'
          onChange={(e) => setRefineText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && refine()}
          disabled={refining}
        />
        <button className="primary" onClick={refine} disabled={refining || !refineText.trim()}>
          {refining ? "Rewriting…" : "Apply"}
        </button>
        {undo && (
          <button
            className="ghost"
            onClick={() => {
              setC(undo);
              setUndo(null);
            }}
          >
            Undo
          </button>
        )}
      </div>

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
                <Text label="Species" value={c.species} onChange={(v) => set("species", v)} placeholder="human, elf, android, vampire…" />
                <Chips label="Tags" value={c.tags} onChange={(v) => set("tags", v)} />
              </div>
              <Text label="Tagline" value={c.tagline} onChange={(v) => set("tagline", v)} placeholder="One line shown on the character card" />
              <Area
                label="World"
                rows={3}
                value={c.world}
                onChange={(v) => set("world", v)}
                placeholder="Modern-day Valparaíso; or a kingdom where magic is outlawed; or a space station orbiting Titan in 2350"
                hint="The setting the character lives in. Add places and factions under Lore."
              />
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
              <h3 className="section">Your own sliders</h3>
              <p className="muted small">Anything the built-in sliders don't cover. Name it, describe both ends, set the level.</p>
              {c.personality.custom.map((cs, i) => {
                const upd = (patch: Partial<typeof cs>) =>
                  sub("personality", { custom: c.personality.custom.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
                return (
                  <div key={i} className="custom-slider">
                    <div className="three">
                      <Text label="Name" value={cs.name} onChange={(v) => upd({ name: v })} />
                      <Text label="At 0" value={cs.low} onChange={(v) => upd({ low: v })} />
                      <Text label="At 100" value={cs.high} onChange={(v) => upd({ high: v })} />
                    </div>
                    <div className="row">
                      <Slider label={cs.name || "Level"} value={cs.value} onChange={(v) => upd({ value: v })} low={cs.low} high={cs.high} />
                      <button className="ghost x" onClick={() => sub("personality", { custom: c.personality.custom.filter((_, j) => j !== i) })}>
                        ×
                      </button>
                    </div>
                  </div>
                );
              })}
              <div className="row wrap">
                <button
                  className="ghost"
                  onClick={() => sub("personality", { custom: [...c.personality.custom, { name: "", low: "", high: "", value: 50 }] })}
                >
                  + Add slider
                </button>
                {CUSTOM_SLIDER_IDEAS.filter((n) => !c.personality.custom.some((x) => x.name === n)).slice(0, 4).map((n) => (
                  <button
                    key={n}
                    className="chip-button"
                    onClick={() => sub("personality", { custom: [...c.personality.custom, { name: n, low: "", high: "", value: 70 }] })}
                  >
                    + {n}
                  </button>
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

          {tab === "Lore" && (
            <>
              <p className="muted small">
                Places, people, factions, rules of the world, shared history. An entry is added to the prompt only when one of its
                keywords comes up in the chat, so you can write as much as you like without slowing every reply. Mark the essentials
                as "always".
              </p>
              {c.lore.map((e, i) => {
                const upd = (patch: Partial<typeof e>) => set("lore", c.lore.map((x, j) => (j === i ? { ...x, ...patch } : x)));
                return (
                  <div key={i} className="lore-entry">
                    <div className="two">
                      <Text label="Title" value={e.title} onChange={(v) => upd({ title: v })} />
                      <Chips label="Keywords" value={e.keys} onChange={(v) => upd({ keys: v })} placeholder="bakery, Le Petit Four" />
                    </div>
                    <Area label="Entry" rows={3} value={e.text} onChange={(v) => upd({ text: v })} />
                    <div className="row">
                      <label className="check">
                        <input type="checkbox" checked={e.always} onChange={(ev) => upd({ always: ev.target.checked })} />
                        Always include
                      </label>
                      <button className="ghost danger" onClick={() => set("lore", c.lore.filter((_, j) => j !== i))}>
                        Remove
                      </button>
                    </div>
                  </div>
                );
              })}
              <button onClick={() => set("lore", [...c.lore, { title: "", keys: [], text: "", always: false }])}>+ Add entry</button>
            </>
          )}

          {tab === "Memory" && (
            <>
              <p className="muted small">
                How {c.name || "the character"} stays consistent over months. Memories themselves are in the chat's side panel.
              </p>
              <Select
                label="When the context is full, make room for"
                value={String(c.consistency.memoryShare <= 10 ? 8 : c.consistency.memoryShare >= 20 ? 25 : 15)}
                onChange={(v) => sub("consistency", { memoryShare: Number(v) })}
                options={[
                  { value: "8", label: "More of the recent chat" },
                  { value: "15", label: "Both (recommended)" },
                  { value: "25", label: "More memories and past moments" },
                ]}
              />
              <Slider
                label="Most memories per reply (besides pinned)"
                min={0}
                max={40}
                value={c.consistency.memorySlots}
                onChange={(v) => sub("consistency", { memorySlots: v })}
                low="Fewer, faster"
                high="More, remembers more"
              />
              <Slider
                label="Messages scanned for memory and lore keywords"
                min={1}
                max={20}
                value={c.consistency.recallWindow}
                onChange={(v) => sub("consistency", { recallWindow: v })}
              />
              <label className="check">
                <input type="checkbox" checked={c.consistency.summaries} onChange={(e) => sub("consistency", { summaries: e.target.checked })} />
                Summarize old messages that no longer fit, so long chats aren't forgotten
              </label>
              <label className="check">
                <input
                  type="checkbox"
                  checked={c.consistency.autoReminder}
                  onChange={(e) => sub("consistency", { autoReminder: e.target.checked })}
                />
                Remind the model who {c.name || "they"} are right before every reply (keeps small models in character)
              </label>
              <Area
                label="Personal reminder"
                rows={3}
                value={c.consistency.reminder}
                onChange={(v) => sub("consistency", { reminder: v })}
                placeholder="Always calls me 'mi amor'. Never breaks character. Keeps replies short unless I ask for more."
                hint="Repeated right before every reply. The strongest lever for consistency."
              />
            </>
          )}

          {tab === "Training" && <Training character={c} onChange={setC} />}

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
                  hint="Up to what the model is loaded with. Ember uses less by itself if the engine reports less."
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

/** What the character learned from your ratings, and the dataset export for fine-tuning. */
function Training({ character: c, onChange }: { character: Character; onChange: (c: Character) => void }) {
  const [feedback, setFeedback] = useState<Feedback[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [note, setNote] = useState("");

  useEffect(() => {
    if (c.id) api.listFeedback(c.id).then(setFeedback).catch(() => {});
  }, [c.id]);

  if (!c.id) return <p className="muted">Save the character first, then rate replies in chat to train it.</p>;
  const up = feedback.filter((f) => f.rating > 0).length;
  const down = feedback.length - up;

  async function learn() {
    setBusy(true);
    setError("");
    try {
      onChange(await api.learnStyle(c.id));
      setNote("Style notes updated from your ratings. Save to keep any edits.");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function exportData() {
    setError("");
    try {
      const jsonl = await api.exportTrainingData(c.id);
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([jsonl], { type: "application/jsonl" }));
      a.download = "train.jsonl";
      a.click();
    } catch (e) {
      setError(errorText(e));
    }
  }

  const learned = c.learned;
  const setLearned = (patch: Partial<typeof learned>) => onChange({ ...c, learned: { ...learned, ...patch } });
  return (
    <>
      <p className="muted small">
        Rate replies in chat with 👍 or 👎 (add a note like "too formal" or "more teasing"). Ember turns that into style rules and
        keeps your favorite replies as examples of the voice you like.
      </p>
      <div className="stat-row">
        <div className="stat">
          <b>{up}</b> liked
        </div>
        <div className="stat">
          <b>{down}</b> disliked
        </div>
        <div className="stat">
          <b>{learned.likedExamples.length}</b> examples kept
        </div>
        <button className="primary" onClick={learn} disabled={busy}>
          {busy ? "Learning…" : "Learn from ratings"}
        </button>
      </div>
      {note && <div className="ok small">{note}</div>}
      {error && <div className="error small">{error}</div>}
      <Area
        label="Learned style notes"
        rows={6}
        value={learned.styleNotes}
        onChange={(v) => setLearned({ styleNotes: v })}
        hint="Written by 'Learn from ratings'; edit freely. Sent with every reply."
      />
      <label className="check">
        <input type="checkbox" checked={learned.useLikedExamples} onChange={(e) => setLearned({ useLikedExamples: e.target.checked })} />
        Use liked replies as voice examples
      </label>
      {learned.likedExamples.map((ex, i) => (
        <div key={i} className="example">
          <pre>{ex}</pre>
          <button className="ghost x" onClick={() => setLearned({ likedExamples: learned.likedExamples.filter((_, j) => j !== i) })}>
            ×
          </button>
        </div>
      ))}
      <h3 className="section">Fine-tune a model on {c.name.split(" ")[0]}</h3>
      <p className="muted small">
        Export every liked reply with its conversation as a JSONL chat dataset. It works with LoRA training in mlx-lm on a Mac
        (<code>mlx_lm.lora --train --data &lt;folder&gt;</code>), Unsloth or Axolotl. Load the result in your engine and pick it
        under Model. A few hundred liked replies make a noticeable difference. Put <code>train.jsonl</code> in its own folder.
        The file holds your conversations in readable text, even with the vault on, so keep it somewhere private and delete it
        after training.
      </p>
      <button onClick={exportData}>Export training data</button>
    </>
  );
}
