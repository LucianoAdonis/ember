import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import type { View } from "../App";
import Avatar from "../components/Avatar";
import ScenarioPicker from "../components/ScenarioPicker";
import DeleteChat from "../components/DeleteChat";
import DestinationLabel from "../components/DestinationLabel";
import ContextPanel from "../components/ContextPanel";
import MemoryPanel from "../components/MemoryPanel";
import { api, errorText, onCharacterUpdated } from "../lib/api";
import type { AppSettings, Character, Chat, Destination, Message, RatedInChat, Role, Scenario } from "../lib/types";

type Mode = "user" | "direction" | "narrator";
const MODE_LABEL: Record<Mode, string> = { user: "Say", direction: "Direct", narrator: "Narrate" };
const MODE_HINT: Record<Mode, string> = {
  user: "Message",
  direction: "Stage direction, hidden from the character's view of the chat (e.g. she's still upset about yesterday)",
  narrator: "Describe what happens in the scene",
};

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** How many messages render at first; older ones load on demand. */
const PAGE = 120;
const STOPPED = "Stopped.";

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
  const [usedMemories, setUsedMemories] = useState<string[]>([]);
  const [ratings, setRatings] = useState<Record<string, number>>({});
  const [noting, setNoting] = useState<{ id: string; text: string } | null>(null);
  const [mode, setMode] = useState<Mode>("user");
  const [cutOff, setCutOff] = useState<string | null>(null);
  const [limit, setLimit] = useState(PAGE);
  const [atBottom, setAtBottom] = useState(true);
  const [unseen, setUnseen] = useState(false);
  const [sideOpen, setSideOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [typing, setTyping] = useState(false);
  const [live, setLive] = useState("");
  const [reveal, setReveal] = useState<{ id: string; count: number } | null>(null);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [picking, setPicking] = useState(false);
  const [deleting, setDeleting] = useState<{ id: string; rated: RatedInChat | null } | null>(null);
  const [destination, setDestination] = useState<Destination | null>(null);
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const endRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const atBottomRef = useRef(true);
  const focusComposer = useRef<() => void>(() => {});

  const chat = chats.find((c) => c.id === chatId);

  const loadCharacter = useCallback(() => {
    api.getCharacter(characterId).then(setCharacter);
    api.characterDestination(characterId).then(setDestination).catch(() => setDestination(null));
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
    setCutOff(null);
    setLimit(PAGE);
    atBottomRef.current = true;
    setAtBottom(true);
    if (chatId) api.listMessages(chatId).then(setMessages);
    else setMessages([]);
  }, [chatId]);

  // Follow new text only while the user is at the bottom; reading history is never interrupted.
  useLayoutEffect(() => {
    if (atBottomRef.current) {
      endRef.current?.scrollIntoView({ block: "end" });
      setUnseen(false);
    } else {
      setUnseen(true);
    }
  }, [messages.length, live, typing, reveal, suggestions]);

  function onScroll() {
    const el = listRef.current;
    if (!el) return;
    const near = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
    atBottomRef.current = near;
    setAtBottom(near);
    if (near) setUnseen(false);
  }

  function jumpToEnd() {
    atBottomRef.current = true;
    setAtBottom(true);
    setUnseen(false);
    endRef.current?.scrollIntoView({ block: "end", behavior: "smooth" });
  }

  // Esc stops a reply that is being written.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && busy) api.stopGeneration();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy]);

  const showError = (e: unknown) => {
    const t = errorText(e);
    if (t !== STOPPED) setError(t);
  };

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

  async function send(textArg: string, roleArg?: Role) {
    if (!chatId || busy) return;
    const text = textArg.trim();
    const role = roleArg ?? mode;
    atBottomRef.current = true;
    setCutOff(null);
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
      let truncated = false;
      const reply = await api.sendMessage(chatId, text, role, (e) => {
        if (e.kind === "token" && !delayed) setLive((s) => s + e.text);
        if (e.kind === "done") truncated = !!e.truncated;
      });
      if (truncated) setCutOff(reply.id);
      setLive("");
      const all = await api.listMessages(chatId);
      if (delayed) setReveal({ id: reply.id, count: 0 });
      setMessages(all);
      setTyping(false);
      await deliver(reply, startedAt);
      refreshSuggestions(chatId);
    } catch (e) {
      showError(e);
      setMessages(await api.listMessages(chatId));
    } finally {
      setTyping(false);
      setLive("");
      setBusy(false);
      setMode("user");
      focusComposer.current();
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
      let truncated = false;
      const out = await api.regenerate(m.id, (e) => {
        if (e.kind === "token" && !delayed) setLive((s) => s + e.text);
        if (e.kind === "done") truncated = !!e.truncated;
      });
      setCutOff(truncated ? out.id : null);
      setLive("");
      setMessages((list) => list.map((x) => (x.id === out.id ? out : x)));
      setTyping(false);
      await deliver(out, startedAt);
    } catch (e) {
      showError(e);
      setReveal(null);
    } finally {
      setTyping(false);
      setLive("");
      setBusy(false);
    }
  }

  async function continueReply(m: Message) {
    if (busy) return;
    setBusy(true);
    setError("");
    setCutOff(null);
    atBottomRef.current = true;
    try {
      let truncated = false;
      let added = "";
      const out = await api.continueReply(m.id, (e) => {
        if (e.kind === "token") {
          added += e.text;
          const base = m.variants[m.active];
          setMessages((list) => list.map((x) => (x.id === m.id ? { ...x, variants: x.variants.map((v, i) => (i === x.active ? `${base} ${added}` : v)) } : x)));
        }
        if (e.kind === "done") truncated = !!e.truncated;
      });
      setMessages((list) => list.map((x) => (x.id === out.id ? out : x)));
      if (truncated) setCutOff(out.id);
    } catch (e) {
      showError(e);
      setMessages(await api.listMessages(m.chatId));
    } finally {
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
    if (!window.confirm("Delete this message and everything after it? What was learned from those messages is forgotten too.")) return;
    try {
      await api.rewindTo(m.id);
    } catch (e) {
      return showError(e);
    }
    setMessages(await api.listMessages(chatId!));
    setMemoryTick((t) => t + 1);
  }

  async function branch(m: Message) {
    const c = await api.branchChat(m.id);
    setChats([c, ...chats]);
    setChatId(c.id);
  }

  async function askRemoveChat(id: string) {
    setDeleting({ id, rated: await api.ratedInChat(id).catch(() => null) });
  }

  async function removeChat(id: string, ratings: boolean) {
    setDeleting(null);
    try {
      await api.deleteChat(id, ratings);
    } catch (e) {
      return showError(e);
    }
    if (ratings) loadCharacter();
    const rest = chats.filter((c) => c.id !== id);
    setChats(rest);
    setChatId(rest[0]?.id);
    if (!rest.length) setPicking(true);
  }

  async function rate(m: Message, rating: number, note = "") {
    const next = ratings[m.id] === rating && !note ? 0 : rating;
    try {
      setCharacter(await api.rateMessage(m.id, next, note));
      setRatings((r) => ({ ...r, [m.id]: next }));
      setNoting(null);
    } catch (e) {
      showError(e);
    }
  }

  // Row callbacks go through a ref so memoized rows don't re-render on every keystroke or token.
  const actions = useRef<RowActions>(null as unknown as RowActions);
  actions.current = { swipe, regenerate, continueReply, rate, setNoting, setEditing, saveEdit, branch, rewind };
  const stableActions = useRef<RowActions>({
    swipe: (...a) => actions.current.swipe(...a),
    regenerate: (...a) => actions.current.regenerate(...a),
    continueReply: (...a) => actions.current.continueReply(...a),
    rate: (...a) => actions.current.rate(...a),
    setNoting: (...a) => actions.current.setNoting(...a),
    setEditing: (...a) => actions.current.setEditing(...a),
    saveEdit: () => actions.current.saveEdit(),
    branch: (...a) => actions.current.branch(...a),
    rewind: (...a) => actions.current.rewind(...a),
  }).current;

  if (!character) return <div className="page" />;
  const lastCharIdx = messages.map((m) => m.role).lastIndexOf("character");

  return (
    <div className={`chat-layout ${sideOpen ? "side-open" : ""}`}>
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
              <button className="ghost x" onClick={(e) => (e.stopPropagation(), askRemoveChat(c.id))} aria-label="Delete chat">
                ×
              </button>
            </div>
          ))}
        </div>
      </aside>

      <section className="chat-main">
        <button className="ghost small panel-toggle" onClick={() => setSideOpen(!sideOpen)} aria-expanded={sideOpen}>
          {sideOpen ? "Close" : "Memories & mood"}
        </button>
        {chat && (chat.scenario.title || chat.scenario.setup) && (
          <div className="scene-bar">
            <strong>{chat.scenario.title || "Scene"}</strong>
            {[chat.scenario.location, chat.scenario.timeOfDay, chat.scenario.weather].filter(Boolean).join(" · ")}
          </div>
        )}
        <div className="messages" ref={listRef} onScroll={onScroll}>
          {messages.length > limit && (
            <button className="ghost small show-earlier" onClick={() => setLimit((l) => l + PAGE)}>
              Show earlier messages ({messages.length - limit} more)
            </button>
          )}
          {messages.slice(Math.max(0, messages.length - limit)).map((m) => {
            const idx = messages.indexOf(m);
            return (
              <MessageRow
                key={m.id}
                m={m}
                avatar={character.avatar}
                name={character.name}
                isLastChar={idx === lastCharIdx}
                canContinue={cutOff === m.id}
                busy={busy}
                rating={ratings[m.id] ?? 0}
                revealCount={reveal && reveal.id === m.id ? reveal.count : null}
                editing={editing?.id === m.id ? editing.text : null}
                noting={noting?.id === m.id ? noting.text : null}
                actions={stableActions}
              />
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
          {error && (
            <div className="error">
              {error}{" "}
              {chatId && (
                <button className="small" onClick={() => send("", "user")} disabled={busy}>
                  Try again
                </button>
              )}
            </div>
          )}
          <div ref={endRef} />
        </div>
        {!atBottom && unseen && (
          <button className="new-pill" onClick={jumpToEnd}>
            New message ↓
          </button>
        )}

        {suggestions.length > 0 && !busy && (
          <div className="suggestions">
            {suggestions.map((s) => (
              <button key={s} onClick={() => send(s, "user")}>
                {s}
              </button>
            ))}
          </div>
        )}

        <DestinationLabel d={destination} />
        <Composer
          chatId={chatId}
          mode={mode}
          setMode={setMode}
          busy={busy}
          onSend={(t) => send(t)}
          onContinue={() => send("", "user")}
          focusRef={focusComposer}
        />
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
        <ContextPanel
          chatId={chatId}
          name={character.name.split(" ")[0]}
          refreshKey={`${messages.length}-${memoryTick}`}
          paused={busy}
          onLoad={setUsedMemories}
        />
        <MemoryPanel characterId={characterId} name={character.name.split(" ")[0]} refreshKey={memoryTick} used={usedMemories} />
      </aside>

      {deleting && (
        <DeleteChat
          name={character.name.split(" ")[0]}
          rated={deleting.rated}
          onDelete={(ratings) => removeChat(deleting.id, ratings)}
          onCancel={() => setDeleting(null)}
        />
      )}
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

type RowActions = {
  swipe: (m: Message, dir: -1 | 1) => void;
  regenerate: (m: Message) => void;
  continueReply: (m: Message) => void;
  rate: (m: Message, rating: number, note?: string) => void;
  setNoting: (n: { id: string; text: string } | null) => void;
  setEditing: (e: { id: string; text: string } | null) => void;
  saveEdit: () => void;
  branch: (m: Message) => void;
  rewind: (m: Message) => void;
};

/** One message. Memoized: typing in the composer or a streaming reply doesn't re-render history. */
const MessageRow = memo(function MessageRow({
  m,
  avatar,
  name,
  isLastChar,
  canContinue,
  busy,
  rating,
  revealCount,
  editing,
  noting,
  actions,
}: {
  m: Message;
  avatar: string | null | undefined;
  name: string;
  isLastChar: boolean;
  canContinue: boolean;
  busy: boolean;
  rating: number;
  revealCount: number | null;
  editing: string | null;
  noting: string | null;
  actions: RowActions;
}) {
  const isChar = m.role === "character";
  const text = m.variants[m.active] ?? "";
  const parts = isChar ? bubbles(text) : [text];
  const shown = revealCount !== null ? parts.slice(0, revealCount) : parts;
  if (revealCount !== null && shown.length === 0) return null;
  return (
    <div className={`msg ${m.role}`}>
      {isChar && <Avatar src={avatar ?? null} name={name} size={34} />}
      <div className="msg-body">
        {editing !== null ? (
          <div className="edit">
            <textarea
              value={editing}
              rows={4}
              onChange={(e) => actions.setEditing({ id: m.id, text: e.target.value })}
              onKeyDown={(e) => e.key === "Escape" && actions.setEditing(null)}
            />
            <div className="row">
              <button className="primary" onClick={actions.saveEdit}>
                Save
              </button>
              <button className="ghost" onClick={() => actions.setEditing(null)}>
                Cancel
              </button>
            </div>
          </div>
        ) : (
          shown.map((p, i) => (
            <div key={i} className={`bubble ${m.role}`}>
              {m.role === "direction" && <span className="tag">Direction</span>}
              {m.role === "narrator" && <span className="tag">Narration</span>}
              <ReactMarkdown components={{ a: ({ children }) => <span className="link-text">{children}</span> }}>{p}</ReactMarkdown>
            </div>
          ))
        )}
        {!m.id.startsWith("pending") && editing === null && (
          <div className="msg-tools">
            {isChar && m.variants.length > 1 && (
              <span className="swipe">
                <button onClick={() => actions.swipe(m, -1)} disabled={m.active === 0} aria-label="Previous version">
                  ‹
                </button>
                {m.active + 1}/{m.variants.length}
                <button onClick={() => actions.swipe(m, 1)} aria-label="Next version">
                  ›
                </button>
              </span>
            )}
            {isChar && canContinue && (
              <button className="primary small" onClick={() => actions.continueReply(m)} disabled={busy}>
                Continue reply
              </button>
            )}
            {isChar && isLastChar && (
              <button onClick={() => actions.regenerate(m)} disabled={busy}>
                Regenerate
              </button>
            )}
            {isChar && (
              <>
                <button className={rating === 1 ? "rated" : ""} title="More like this" aria-label="More like this" onClick={() => actions.rate(m, 1)}>
                  👍
                </button>
                <button
                  className={rating === -1 ? "rated" : ""}
                  title="Less like this (add a note)"
                  aria-label="Less like this"
                  onClick={() => (rating === -1 ? actions.rate(m, -1) : actions.setNoting({ id: m.id, text: "" }))}
                >
                  👎
                </button>
              </>
            )}
            <button onClick={() => actions.setEditing({ id: m.id, text })}>Edit</button>
            <button onClick={() => actions.branch(m)}>Branch</button>
            <button onClick={() => actions.rewind(m)}>Rewind</button>
          </div>
        )}
        {noting !== null && (
          <div className="note-row">
            <input
              autoFocus
              placeholder="What was off? e.g. too formal, too long, out of character (optional)"
              value={noting}
              onChange={(e) => actions.setNoting({ id: m.id, text: e.target.value })}
              onKeyDown={(e) => {
                if (e.key === "Enter") actions.rate(m, -1, noting);
                if (e.key === "Escape") actions.setNoting(null);
              }}
            />
            <button className="small" onClick={() => actions.rate(m, -1, noting)}>
              Save
            </button>
            <button className="ghost small" onClick={() => actions.setNoting(null)}>
              Cancel
            </button>
          </div>
        )}
      </div>
    </div>
  );
});

/** The message box. Keeps its own text so typing never re-renders the chat. */
function Composer({
  chatId,
  mode,
  setMode,
  busy,
  onSend,
  onContinue,
  focusRef,
}: {
  chatId?: string;
  mode: Mode;
  setMode: (m: Mode) => void;
  busy: boolean;
  onSend: (text: string) => void;
  onContinue: () => void;
  focusRef: React.MutableRefObject<() => void>;
}) {
  const [input, setInput] = useState("");
  const ref = useRef<HTMLTextAreaElement>(null);
  focusRef.current = () => ref.current?.focus();
  const submit = () => {
    if (busy) return;
    const t = input;
    setInput("");
    onSend(t);
  };
  return (
    <div className="composer">
      <div className="modes">
        {(Object.keys(MODE_LABEL) as Mode[]).map((k) => (
          <button key={k} className={mode === k ? "active" : ""} onClick={() => setMode(k)} title={MODE_HINT[k]}>
            {MODE_LABEL[k]}
          </button>
        ))}
      </div>
      <textarea
        ref={ref}
        rows={2}
        value={input}
        disabled={!chatId}
        aria-label={MODE_HINT[mode]}
        placeholder={chatId ? MODE_HINT[mode] : "Start a chat first"}
        onChange={(e) => setInput(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            submit();
          }
        }}
      />
      {busy ? (
        <button onClick={() => api.stopGeneration()} title="Stop (Esc)">
          Stop
        </button>
      ) : (
        <div className="col">
          <button className="primary" onClick={submit} disabled={!chatId}>
            Send
          </button>
          <button className="ghost small" onClick={onContinue} disabled={!chatId} title="Let the character keep going">
            Continue
          </button>
        </div>
      )}
    </div>
  );
}
