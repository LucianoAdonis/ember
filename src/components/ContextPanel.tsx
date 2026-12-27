import { useEffect, useState } from "react";
import { api } from "../lib/api";
import type { ChatContext } from "../lib/types";

const n = (v: number) => v.toLocaleString("en-US");
const plural = (v: number, one: string, many: string) => `${n(v)} ${v === 1 ? one : many}`;

/** What the model could see for the latest reply, and where the context went. */
export default function ContextPanel({
  chatId,
  name,
  refreshKey,
  paused,
  onLoad,
}: {
  chatId?: string;
  name: string;
  refreshKey: string;
  /** True while a reply is being written: the last picture stays until it's done. */
  paused: boolean;
  onLoad: (memoryIds: string[]) => void;
}) {
  const [ctx, setCtx] = useState<ChatContext | null>(null);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (paused) return;
    let stale = false;
    const show = (c: ChatContext | null) => {
      if (stale) return;
      setCtx(c);
      onLoad(c?.memoryIds ?? []);
    };
    if (chatId) api.contextReport(chatId).then(show).catch(() => show(null));
    else show(null);
    return () => {
      stale = true;
    };
  }, [chatId, refreshKey, paused, onLoad]);

  if (!ctx) return null;
  const parts = [
    { key: "sheet", label: "Character", size: ctx.sheet },
    { key: "memory", label: "Memory and mood", size: ctx.pinned + ctx.background },
    { key: "summary", label: "Story so far", size: ctx.summary },
    { key: "recent", label: "Recent messages", size: ctx.recent },
    { key: "reply", label: "Kept for the reply", size: ctx.reply },
  ].filter((p) => p.size > 0);
  const small = ctx.loadedWindow !== null && ctx.loadedWindow < ctx.setWindow;

  return (
    <div className="context-panel">
      <button className="ghost story-head" onClick={() => setOpen(!open)} aria-expanded={open}>
        {open ? "▾" : "▸"} What {name} had in mind
      </button>
      <div className="context-bar" role="img" aria-label={parts.map((p) => `${p.label} ${n(p.size)} tokens`).join(", ")}>
        {parts.map((p) => (
          <i key={p.key} className={p.key} style={{ width: `${(p.size / ctx.window) * 100}%` }} title={`${p.label}: about ${n(p.size)} tokens`} />
        ))}
      </div>
      {small && (
        <p className="context-warn small">
          {ctx.engineName} loaded this model with {n(ctx.loadedWindow!)} tokens of context, not the {n(ctx.setWindow)} set in the studio.
          Ember is using {n(ctx.loadedWindow!)}. Reload the model with more to let {name} see more of the chat.
        </p>
      )}
      {open && (
        <>
          <ul className="context-legend">
            {parts.map((p) => (
              <li key={p.key}>
                <i className={p.key} />
                <span>{p.label}</span>
                <span className="muted">{n(p.size)}</span>
              </li>
            ))}
            <li className="muted">
              <i />
              <span>Context size</span>
              <span>{n(ctx.window)}</span>
            </li>
          </ul>
          <p className="muted small">
            {plural(ctx.recentMessages, "recent message", "recent messages")} word for word
            {ctx.olderMessages > 0 ? `; ${plural(ctx.olderMessages, "older one", "older ones")} through the story and what is brought back.` : "."}
          </p>
          {ctx.sheetTrimmed && (
            <p className="muted small">The character sheet is long for this context size, so some example dialogue was left out.</p>
          )}
          {ctx.moments.length > 0 && (
            <>
              <div className="small context-sub">Brought back from earlier</div>
              {ctx.moments.map((m) => (
                <div key={m.messageId} className="moment">
                  {m.date && <span className="muted">{m.date}</span>}
                  {m.text}
                </div>
              ))}
            </>
          )}
        </>
      )}
    </div>
  );
}
