import { useEffect, useMemo, useState } from "react";
import { api, errorText } from "../lib/api";
import type { Memory } from "../lib/types";
import { MEMORY_CATEGORIES } from "../lib/types";

/** Everything a character remembers: search, filter by category, edit, pin, forget. */
export default function MemoryPanel({
  characterId,
  name,
  refreshKey,
  used,
}: {
  characterId: string;
  name: string;
  refreshKey: number;
  /** Ids of the memories that went into the latest reply. */
  used: string[];
}) {
  const [memories, setMemories] = useState<Memory[]>([]);
  const [past, setPast] = useState<Memory[]>([]);
  const [showPast, setShowPast] = useState(false);
  const [query, setQuery] = useState("");
  const [cat, setCat] = useState<string>("");
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState({ text: "", category: "" });
  const [newText, setNewText] = useState("");
  const [newCat, setNewCat] = useState("about you");
  const [error, setError] = useState("");

  const load = () =>
    Promise.all([api.listMemories(characterId), api.listPastMemories(characterId)])
      .then(([now, before]) => {
        setMemories(now);
        setPast(before);
      })
      .catch((e) => setError(errorText(e)));
  useEffect(() => {
    load();
  }, [characterId, refreshKey]);

  const categories = useMemo(
    () => Array.from(new Set([...MEMORY_CATEGORIES, ...memories.map((m) => m.category).filter(Boolean)])),
    [memories],
  );
  const shown = memories.filter(
    (m) => (!cat || m.category === cat) && (!query || m.text.toLowerCase().includes(query.toLowerCase())),
  );

  async function add() {
    if (!newText.trim()) return;
    await api.addMemory(characterId, newText.trim(), newCat, false);
    setNewText("");
    load();
  }

  async function saveEdit(m: Memory) {
    await api.updateMemory(m.id, draft.text, draft.category, m.pinned);
    setEditing(null);
    load();
  }

  return (
    <div className="memory-panel">
      <h3>
        Memories <span className="muted small">{memories.length}</span>
      </h3>
      <p className="muted small">What {name} remembers. Added as you talk. Pinned ones are in every reply; the others when they fit what you're saying.</p>
      <input className="search" placeholder="Search memories" value={query} onChange={(e) => setQuery(e.target.value)} />
      <div className="cat-chips">
        <button className={!cat ? "active" : ""} onClick={() => setCat("")}>
          All
        </button>
        {categories.map((c) => (
          <button key={c} className={cat === c ? "active" : ""} onClick={() => setCat(cat === c ? "" : c)}>
            {c}
          </button>
        ))}
      </div>
      {error && <div className="error small">{error}</div>}
      <div className="memories">
        {shown.map((m) =>
          editing === m.id ? (
            <div key={m.id} className="memory-edit">
              <textarea rows={3} value={draft.text} onChange={(e) => setDraft({ ...draft, text: e.target.value })} />
              <select value={draft.category} onChange={(e) => setDraft({ ...draft, category: e.target.value })}>
                <option value="">no category</option>
                {categories.map((c) => (
                  <option key={c}>{c}</option>
                ))}
              </select>
              <div className="row">
                <button className="primary small" onClick={() => saveEdit(m)}>
                  Save
                </button>
                <button className="ghost small" onClick={() => setEditing(null)}>
                  Cancel
                </button>
              </div>
            </div>
          ) : (
            <div key={m.id} className="memory">
              <button
                className={`pin ${m.pinned ? "on" : ""}`}
                title={m.pinned ? "Pinned: in every reply. Click to unpin." : "Pin: include in every reply"}
                onClick={async () => {
                  await api.updateMemory(m.id, m.text, m.category, !m.pinned);
                  load();
                }}
              >
                ●
              </button>
              <span
                className="memory-text"
                title="Click to edit"
                onClick={() => {
                  setEditing(m.id);
                  setDraft({ text: m.text, category: m.category });
                }}
              >
                {m.text}
                {m.category && <em className="memory-cat">{m.category}</em>}
                {!m.pinned && used.includes(m.id) && <em className="memory-used">In the latest reply</em>}
              </span>
              <button
                className="ghost x"
                aria-label="Forget"
                title="Forget"
                onClick={async () => {
                  await api.deleteMemory(m.id).catch((e) => setError(errorText(e)));
                  load();
                }}
              >
                ×
              </button>
            </div>
          ),
        )}
        {shown.length === 0 && <p className="muted small">{memories.length ? "Nothing matches." : "Nothing yet."}</p>}
      </div>
      {past.length > 0 && (
        <>
          <button className="ghost story-head small" onClick={() => setShowPast(!showPast)} aria-expanded={showPast}>
            {showPast ? "▾" : "▸"} No longer true ({past.length})
          </button>
          {showPast &&
            past.map((m) => (
              <div key={m.id} className="memory past">
                <span className="memory-text">{m.text}</span>
                <button
                  className="ghost small"
                  title="This is still true"
                  onClick={async () => {
                    await api.restoreMemory(m.id);
                    load();
                  }}
                >
                  Restore
                </button>
                <button
                  className="ghost x"
                  aria-label="Delete for good"
                  title="Delete for good"
                  onClick={async () => {
                    await api.deleteMemory(m.id);
                    load();
                  }}
                >
                  ×
                </button>
              </div>
            ))}
        </>
      )}
      <div className="memory-add">
        <input value={newText} placeholder="Add a memory" onChange={(e) => setNewText(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
        <select value={newCat} onChange={(e) => setNewCat(e.target.value)}>
          {categories.map((c) => (
            <option key={c}>{c}</option>
          ))}
        </select>
      </div>
    </div>
  );
}
