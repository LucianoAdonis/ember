import { useCallback, useEffect, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import type { View } from "../App";
import Avatar from "../components/Avatar";
import ScenarioPicker from "../components/ScenarioPicker";
import MemoryPanel from "../components/MemoryPanel";
import { api, errorText, onCharacterUpdated } from "../lib/api";
import type { AppSettings, Character, Chat, Message, Role, Scenario } from "../lib/types";

type Mode = "user" | "direction" | "narrator";
const MODE_LABEL: Record<Mode, string> = { user: "Say", direction: "Direct", narrator: "Narrate" };
const MODE_HINT: Record<Mode, string> = {
  user: "Message",
  direction: "Stage direction, hidden from the character's view of the chat (e.g. she's still upset about yesterday)",
  narrator: "Describe what happens in the scene",
};

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function bubbles(text: string): string[] {
  const parts = text.split(/\n{2,}/).map((p) => p.trim()).filter(Boolean);
  return parts.length ? parts : [text];
}

export default function ChatPage({
  characterId,
  chatId: initialChat,
  settings,
  go,
}: {
  characterId: string;
  chatId?: string;
  settings: AppSettings;
  go: (v: View) => void;
}) {
  const [character, setCharacter] = useState<Character | null>(null);
  const [chats, setChats] = useState<Chat[]>([]);
  const [chatId, setChatId] = useState<string | undefined>(initialChat);
  const [messages, setMessages] = useState<Message[]>([]);
  const [memoryTick, setMemoryTick] = useState(0);
  const [ratings, setRatings] = useState<Record<string, number>>({});
  const [noting, setNoting] = useState<{ id: string; text: string } | null>(null);
  const [input, setInput] = useState("");
  const [mode, setMode] = useState<Mode>("user");
  const [busy, setBusy] = useState(false);
  const [typing, setTyping] = useState(false);
  const [live, setLive] = useState("");
  const [reveal, setReveal] = useState<{ id: string; count: number } | null>(null);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [picking, setPicking] = useState(false);
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const endRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  const chat = chats.find((c) => c.id === chatId);

  const loadCharacter = useCallback(() => {
    api.getCharacter(characterId).then(setCharacter);
    setMemoryTick((t) => t + 1);
    api
      .listFeedback(characterId)
      .then((f) => setRatings(Object.fromEntries(f.map((x) => [x.messageId, x.rating]))))
      .catch(() => {});
  }, [characterId]);

  useEffect(() => {
    loadCharacter();
    api.listChats(characterId).then((list) => {
      setChats(list);
      if (!initialChat && list[0]) setChatId(list[0].id);
      if (!list.length) setPicking(true);
    });
    const un = onCharacterUpdated((id) => id === characterId && loadCharacter());
    return () => {
      un.then((f) => f());
    };
  }, [characterId, initialChat, loadCharacter]);

  useEffect(() => {
    setSuggestions([]);
    setError("");
    if (chatId) api.listMessages(chatId).then(setMessages);
    else setMessages([]);
  }, [chatId]);

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: "end" });
  }, [messages, live, typing, reveal, suggestions]);

  async function startChat(title: string, scenario: Scenario, greeting: number | null) {
    const c = await api.createChat(characterId, title, scenario, greeting);
    setChats([c, ...chats]);
    setChatId(c.id);
    setPicking(false);
  }

  /** Shows a finished reply the way the user chose: all at once, or text by text with typing pauses. */
  async function deliver(msg: Message, startedAt: number) {
    const parts = bubbles(msg.variants[msg.active]);
    if (settings.delivery !== "delayed") {
      setReveal(null);
      return;
    }
    const cps = Math.max(5, settings.typingCps);
    setReveal({ id: msg.id, count: 0 });
    for (let i = 0; i < parts.length; i++) {
      const want = Math.min(6000, (parts[i].length / cps) * 1000);
      const elapsed = i === 0 ? Date.now() - startedAt : 0;
      setTyping(true);
      await sleep(Math.max(i === 0 ? 300 : 600, want - elapsed));
      setTyping(false);
      setReveal({ id: msg.id, count: i + 1 });
      if (i < parts.length - 1) await sleep(250);
    }
    setReveal(null);
  }

  async function refreshSuggestions(id: string) {
    if (!settings.autoSuggest) return;
    try {
      setSuggestions(await api.suggestReplies(id));
    } catch {
      setSuggestions([]);
    }
  }

  async function send(textArg?: string, roleArg?: Role) {
    if (!chatId || busy) return;
    const text = (textArg ?? input).trim();
    const role = roleArg ?? mode;
    setInput("");
    setSuggestions([]);
    setError("");
    setBusy(true);
    setLive("");
    const startedAt = Date.now();
    const delayed = settings.delivery === "delayed";
    if (text) {
      const optimistic: Message = {
        id: `pending-${startedAt}`,
        chatId,
        role,
        variants: [text],
        active: 0,
        createdAt: new Date().toISOString(),
      };
      setMessages((m) => [...m, optimistic]);
    }
    setTyping(delayed);
    try {
      const reply = await api.sendMessage(chatId, text, role, (e) => {
        if (e.kind === "token" && !delayed) setLive((s) => s + e.text);
      });
      setLive("");
      const all = await api.listMessages(chatId);
      if (delayed) setReveal({ id: reply.id, count: 0 });
      setMessages(all);
      setTyping(false);
      await deliver(reply, startedAt);
      refreshSuggestions(chatId);
    } catch (e) {
      setError(errorText(e));
      setMessages(await api.listMessages(chatId));
    } finally {
      setTyping(false);
      setLive("");
      setBusy(false);
      setMode("user");
      inputRef.current?.focus();
    }
  }

  async function regenerate(m: Message) {
    if (busy) return;
    setBusy(true);
    setError("");
    setSuggestions([]);
    const startedAt = Date.now();
    const delayed = settings.delivery === "delayed";
    setReveal({ id: m.id, count: 0 });
    setTyping(delayed);
    try {
      const out = await api.regenerate(m.id, (e) => {
        if (e.kind === "token" && !delayed) setLive((s) => s + e.text);
      });
      setLive("");
      setMessages((list) => list.map((x) => (x.id === out.id ? out : x)));
      setTyping(false);
      await deliver(out, startedAt);
    } catch (e) {
      setError(errorText(e));
      setReveal(null);
    } finally {
      setTyping(false);
      setLive("");
      setBusy(false);
    }
  }

  async function swipe(m: Message, dir: -1 | 1) {
    const next = m.active + dir;
    if (next < 0) return;
    if (next >= m.variants.length) return regenerate(m);
    const out = await api.setActiveVariant(m.id, next);
    setMessages((list) => list.map((x) => (x.id === out.id ? out : x)));
  }

  async function saveEdit() {
    if (!editing) return;
    const out = await api.editMessage(editing.id, editing.text);
    setMessages((list) => list.map((x) => (x.id === out.id ? out : x)));
    setEditing(null);
  }

  async function rewind(m: Message) {
    if (!window.confirm("Delete this message and everything after it?")) return;
    await api.rewindTo(m.id);
    setMessages(await api.listMessages(chatId!));
  }

  async function branch(m: Message) {
    const c = await api.branchChat(m.id);
    setChats([c, ...chats]);
    setChatId(c.id);
  }

  async function removeChat(id: string) {
    if (!window.confirm("Delete this chat?")) return;
    await api.deleteChat(id);
    const rest = chats.filter((c) => c.id !== id);
    setChats(rest);
    setChatId(rest[0]?.id);
    if (!rest.length) setPicking(true);
  }

  async function rate(m: Message, rating: number, note = "") {
    const next = ratings[m.id] === rating && !note ? 0 : rating;
    try {
      setCharacter(await api.rateMessage(m.id, next, note));
      setRatings({ ...ratings, [m.id]: next });
      setNoting(null);
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!character) return <div className="page" />;
  const lastCharIdx = messages.map((m) => m.role).lastIndexOf("character");

  return (
    <div className="chat-layout">
      <aside className="chat-list">
        <button className="ghost" onClick={() => go({ page: "characters" })}>
          ← Characters
        </button>
        <div className="chat-who" onClick={() => go({ page: "studio", id: character.id })} title="Edit character">
          <Avatar src={character.avatar} name={character.name} size={56} />
          <div>
            <div className="who-name">{character.name}</div>
            <div className="muted small">Edit character</div>
          </div>
        </div>
        <button className="primary" onClick={() => setPicking(true)}>
          New chat
        </button>
        <div className="chat-items">
          {chats.map((c) => (
            <div key={c.id} className={`chat-item ${c.id === chatId ? "active" : ""}`} onClick={() => setChatId(c.id)}>
              <span>{c.title || "Untitled"}</span>
              <button className="ghost x" onClick={(e) => (e.stopPropagation(), removeChat(c.id))} aria-label="Delete chat">
                ×
              </button>
            </div>
          ))}
        </div>
      </aside>

      <section className="chat-main">
        {chat && (chat.scenario.title || chat.scenario.setup) && (
          <div className="scene-bar">
            <strong>{chat.scenario.title || "Scene"}</strong>
            {[chat.scenario.location, chat.scenario.timeOfDay, chat.scenario.weather].filter(Boolean).join(" · ")}
          </div>
        )}
        <div className="messages">
          {messages.map((m, idx) => {
            const isChar = m.role === "character";
            const text = m.variants[m.active] ?? "";
            const parts = isChar ? bubbles(text) : [text];
            const shown = reveal && reveal.id === m.id ? parts.slice(0, reveal.count) : parts;
            if (reveal && reveal.id === m.id && shown.length === 0) return null;
            return (
              <div key={m.id} className={`msg ${m.role}`}>
                {isChar && <Avatar src={character.avatar} name={character.name} size={34} />}
                <div className="msg-body">
                  {editing?.id === m.id ? (
                    <div className="edit">
                      <textarea value={editing.text} rows={4} onChange={(e) => setEditing({ ...editing, text: e.target.value })} />
                      <div className="row">
                        <button className="primary" onClick={saveEdit}>
                          Save
                        </button>
                        <button className="ghost" onClick={() => setEditing(null)}>
                          Cancel
                        </button>
                      </div>
                    </div>
                  ) : (
                    shown.map((p, i) => (
                      <div key={i} className={`bubble ${m.role}`}>
                        {m.role === "direction" && <span className="tag">Direction</span>}
                        {m.role === "narrator" && <span className="tag">Narration</span>}
                        <ReactMarkdown>{p}</ReactMarkdown>
                      </div>
                    ))
                  )}
                  {!m.id.startsWith("pending") && editing?.id !== m.id && (
                    <div className="msg-tools">
                      {isChar && m.variants.length > 1 && (
                        <span className="swipe">
                          <button onClick={() => swipe(m, -1)} disabled={m.active === 0}>
                            ‹
                          </button>
                          {m.active + 1}/{m.variants.length}
                          <button onClick={() => swipe(m, 1)}>›</button>
                        </span>
                      )}
                      {isChar && idx === lastCharIdx && (
                        <button onClick={() => regenerate(m)} disabled={busy}>
                          Regenerate
                        </button>
                      )}
                      {isChar && (
                        <>
                          <button
                            className={ratings[m.id] === 1 ? "rated" : ""}
                            title="More like this"
                            onClick={() => rate(m, 1)}
                          >
                            👍
                          </button>
                          <button
                            className={ratings[m.id] === -1 ? "rated" : ""}
                            title="Less like this (add a note)"
                            onClick={() => (ratings[m.id] === -1 ? rate(m, -1) : setNoting({ id: m.id, text: "" }))}
                          >
                            👎
                          </button>
                        </>
                      )}
                      <button onClick={() => setEditing({ id: m.id, text })}>Edit</button>
                      <button onClick={() => branch(m)}>Branch</button>
                      <button onClick={() => rewind(m)}>Rewind</button>
                    </div>
                  )}
                  {noting?.id === m.id && (
                    <div className="note-row">
                      <input
                        autoFocus
                        placeholder="What was off? e.g. too formal, too long, out of character (optional)"
                        value={noting.text}
                        onChange={(e) => setNoting({ ...noting, text: e.target.value })}
                        onKeyDown={(e) => e.key === "Enter" && rate(m, -1, noting.text)}
                      />
                      <button className="small" onClick={() => rate(m, -1, noting.text)}>
                        Save
                      </button>
                      <button className="ghost small" onClick={() => setNoting(null)}>
                        Cancel
                      </button>
                    </div>
                  )}
                </div>
              </div>
            );
          })}
          {busy && live && (
            <div className="msg character">
              <Avatar src={character.avatar} name={character.name} size={34} />
              <div className="msg-body">
                <div className="bubble character">
                  <ReactMarkdown>{live}</ReactMarkdown>
                </div>
              </div>
            </div>
          )}
          {typing && (
            <div className="msg character">
              <Avatar src={character.avatar} name={character.name} size={34} />
              <div className="bubble character typing-bubble">
                <span className="typing">
                  <i />
                  <i />
                  <i />
                </span>
              </div>
            </div>
          )}
          {error && <div className="error">{error}</div>}
          <div ref={endRef} />
        </div>

        {suggestions.length > 0 && !busy && (
          <div className="suggestions">
            {suggestions.map((s) => (
              <button key={s} onClick={() => send(s, "user")}>
                {s}
              </button>
            ))}
          </div>
        )}

        <div className="composer">
          <div className="modes">
            {(Object.keys(MODE_LABEL) as Mode[]).map((k) => (
              <button key={k} className={mode === k ? "active" : ""} onClick={() => setMode(k)} title={MODE_HINT[k]}>
                {MODE_LABEL[k]}
              </button>
            ))}
          </div>
          <textarea
            ref={inputRef}
            rows={2}
            value={input}
            disabled={!chatId}
            placeholder={chatId ? MODE_HINT[mode] : "Start a chat first"}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                send();
              }
            }}
          />
          {busy ? (
            <button onClick={() => api.stopGeneration()}>Stop</button>
          ) : (
            <div className="col">
              <button className="primary" onClick={() => send()} disabled={!chatId}>
                Send
              </button>
              <button className="ghost small" onClick={() => send("", "user")} disabled={!chatId} title="Let the character keep going">
                Continue
              </button>
            </div>
          )}
        </div>
      </section>

      <aside className="side-panel">
        <h3>Right now</h3>
        <Meter label="Affection" value={character.relationship.affection} />
        <Meter label="Trust" value={character.relationship.trust} />
        <div className="mood-line">
          Mood <span className="mood">{character.relationship.mood}</span>
        </div>
        <div className="muted small">{cap(character.relationship.stage)}</div>

        <StoryPanel chatId={chatId} refreshKey={messages.length} />
        <MemoryPanel characterId={characterId} name={character.name.split(" ")[0]} refreshKey={memoryTick} />
      </aside>

      {picking && (
        <ScenarioPicker
          character={character}
          onCancel={chats.length ? () => setPicking(false) : undefined}
          onStart={startChat}
        />
      )}
    </div>
  );
}

const cap = (s: string) => s[0].toUpperCase() + s.slice(1);

function Meter({ label, value }: { label: string; value: number }) {
  return (
    <div className="meter">
      <div className="meter-head">
        <span>{label}</span>
        <span>{value}</span>
      </div>
      <div className="meter-track">
        <div className="meter-fill" style={{ width: `${value}%` }} />
      </div>
    </div>
  );
}

/** The rolling summary of a long chat, readable and editable. */
function StoryPanel({ chatId, refreshKey }: { chatId?: string; refreshKey: number }) {
  const [text, setText] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState("");
  useEffect(() => {
    if (chatId) api.getSummary(chatId).then(setText).catch(() => setText(null));
  }, [chatId, refreshKey]);
  if (!chatId || !text) return null;
  return (
    <div className="story">
      <button className="ghost story-head" onClick={() => (setOpen(!open), setDraft(text))}>
        {open ? "▾" : "▸"} Story so far
      </button>
      {open && (
        <>
          <textarea rows={8} value={draft} onChange={(e) => setDraft(e.target.value)} />
          <button
            className="small"
            onClick={async () => {
              await api.setSummary(chatId, draft);
              setText(draft);
            }}
          >
            Save summary
          </button>
        </>
      )}
    </div>
  );
}
