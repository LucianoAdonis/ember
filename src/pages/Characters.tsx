import { useEffect, useRef, useState } from "react";
import type { View } from "../App";
import Avatar from "../components/Avatar";
import CreateWithAI from "../components/CreateWithAI";
import { api, errorText } from "../lib/api";
import type { Character } from "../lib/types";

function readFile(file: File): Promise<{ bytes: number[]; dataUrl: string | null }> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onerror = () => reject(r.error);
    r.onload = () => {
      const bytes = Array.from(new Uint8Array(r.result as ArrayBuffer));
      if (!file.type.startsWith("image/")) return resolve({ bytes, dataUrl: null });
      const r2 = new FileReader();
      r2.onload = () => resolve({ bytes, dataUrl: r2.result as string });
      r2.readAsDataURL(file);
    };
    r.readAsArrayBuffer(file);
  });
}

export default function Characters({ go }: { go: (v: View) => void }) {
  const [list, setList] = useState<Character[] | null>(null);
  const [error, setError] = useState("");
  const [creating, setCreating] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);

  const load = () => api.listCharacters().then(setList).catch((e) => setError(errorText(e)));
  useEffect(() => {
    load();
  }, []);

  async function importFile(file: File) {
    setError("");
    try {
      const { bytes, dataUrl } = await readFile(file);
      const res = await api.importCard(bytes, dataUrl);
      if (res.needsAge) go({ page: "studio", draft: res.character });
      else load();
    } catch (e) {
      setError(errorText(e));
    }
  }

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Characters</h1>
          <p className="muted">Pick someone to talk to, or create a new character.</p>
        </div>
        <div className="row">
          <button onClick={() => fileRef.current?.click()}>Import card</button>
          <button onClick={() => go({ page: "studio" })}>New from scratch</button>
          <button className="primary" onClick={() => setCreating(true)}>
            ✦ Create with AI
          </button>
          <input
            ref={fileRef}
            type="file"
            accept=".png,.json,image/png,application/json"
            hidden
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) importFile(f);
              e.target.value = "";
            }}
          />
        </div>
      </header>
      {error && <div className="error">{error}</div>}
      {creating && (
        <CreateWithAI
          onCancel={() => setCreating(false)}
          onDone={(c) => {
            setCreating(false);
            go({ page: "studio", draft: c });
          }}
        />
      )}
      {list && list.length === 0 && (
        <div className="empty">
          <p>No characters yet.</p>
          <p className="muted">
            Describe someone and let AI write the whole character, build one from scratch, or import a Character Card (PNG or JSON)
            from SillyTavern, chub and similar sites.
          </p>
        </div>
      )}
      <div className="grid">
        {list?.map((c) => (
          <article key={c.id} className="char-card" onClick={() => go({ page: "chat", characterId: c.id })}>
            <Avatar src={c.avatar} name={c.name} size={72} />
            <div className="char-card-body">
              <h3>{c.name}</h3>
              <div className="muted small">
                {c.age} · {c.occupation || c.pronouns}
              </div>
              {c.tagline && <p className="tagline">{c.tagline}</p>}
              <div className="meters">
                <span title="Affection">♥ {c.relationship.affection}</span>
                <span title="Trust">◎ {c.relationship.trust}</span>
                <span className="mood">{c.relationship.mood}</span>
              </div>
            </div>
            <div className="char-card-actions" onClick={(e) => e.stopPropagation()}>
              <button onClick={() => go({ page: "chat", characterId: c.id })}>Chat</button>
              <button onClick={() => go({ page: "studio", id: c.id })}>Edit</button>
            </div>
          </article>
        ))}
      </div>
    </div>
  );
}
