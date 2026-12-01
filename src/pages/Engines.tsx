import { useEffect, useState } from "react";
import { Select, Text } from "../components/Fields";
import { api, errorText } from "../lib/api";
import type { AppSettings, EngineConfig } from "../lib/types";

type Status = { state: "idle" | "checking" | "ok" | "fail"; detail?: string; models?: string[] };

const HELP: Record<string, string> = {
  lmStudio: "Start the server in LM Studio (Developer tab), default port 1234.",
  ollama: "Ollama serves on port 11434 as soon as it is running.",
  llamaCpp: "Run llama-server -m model.gguf --port 8080.",
  koboldCpp: "KoboldCpp serves an OpenAI-compatible API on port 5001.",
  mlx: "On a Mac: pip install mlx-lm, then mlx_lm.server --model <repo> --port 8081.",
  custom: "Any server with an OpenAI-compatible /v1/chat/completions endpoint.",
};

export default function Engines({ settings, onSettings }: { settings: AppSettings; onSettings: (s: AppSettings) => void }) {
  const [list, setList] = useState<EngineConfig[]>([]);
  const [status, setStatus] = useState<Record<string, Status>>({});
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    api.listEngines().then(setList);
  }, []);

  const update = (i: number, patch: Partial<EngineConfig>) => {
    setList(list.map((e, j) => (i === j ? { ...e, ...patch } : e)));
    setDirty(true);
  };

  async function check(e: EngineConfig) {
    setStatus((s) => ({ ...s, [e.id]: { state: "checking" } }));
    try {
      const models = await api.engineModels(e);
      setStatus((s) => ({ ...s, [e.id]: { state: "ok", models } }));
    } catch (err) {
      setStatus((s) => ({ ...s, [e.id]: { state: "fail", detail: errorText(err) } }));
    }
  }

  async function save() {
    setError("");
    try {
      await api.saveEngines(list);
      setDirty(false);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function makeDefault(id: string) {
    const next = { ...settings, defaultEngineId: id };
    await api.saveSettings(next);
    onSettings(next);
  }

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Engines</h1>
          <p className="muted">Ember talks to models running on this computer. Start one of these and check the connection.</p>
        </div>
        <div className="row">
          <button
            onClick={() => {
              setList([
                ...list,
                { id: `custom-${Date.now()}`, name: "Custom server", kind: "custom", baseUrl: "http://127.0.0.1:8000/v1", apiKey: "", defaultModel: "" },
              ]);
              setDirty(true);
            }}
          >
            Add server
          </button>
          <button className="primary" onClick={save} disabled={!dirty}>
            Save
          </button>
        </div>
      </header>
      {error && <div className="error">{error}</div>}
      <div className="engine-list">
        {list.map((e, i) => {
          const st = status[e.id] ?? { state: "idle" };
          return (
            <article key={e.id} className="engine">
              <div className="engine-head">
                <h3>{e.name}</h3>
                {settings.defaultEngineId === e.id ? (
                  <span className="badge">Default</span>
                ) : (
                  <button className="ghost small" onClick={() => makeDefault(e.id)}>
                    Make default
                  </button>
                )}
                <span className={`dot ${st.state}`} />
                <button onClick={() => check(e)} disabled={st.state === "checking"}>
                  {st.state === "checking" ? "Checking…" : "Check"}
                </button>
              </div>
              <p className="muted small">{HELP[e.kind]}</p>
              <div className="three">
                <Text label="Name" value={e.name} onChange={(v) => update(i, { name: v })} />
                <Text label="URL" value={e.baseUrl} onChange={(v) => update(i, { baseUrl: v })} />
                <Text label="Default model" value={e.defaultModel} onChange={(v) => update(i, { defaultModel: v })} placeholder="Whatever is loaded" />
              </div>
              {e.kind === "custom" && (
                <div className="two">
                  <Select
                    label="Kind"
                    value={e.kind}
                    onChange={(v) => update(i, { kind: v })}
                    options={[
                      { value: "custom", label: "OpenAI-compatible" },
                      { value: "mlx", label: "MLX" },
                    ]}
                  />
                  <Text label="API key (optional)" value={e.apiKey} onChange={(v) => update(i, { apiKey: v })} />
                </div>
              )}
              {st.state === "ok" && (
                <div className="ok small">
                  Connected. {st.models?.length ? `${st.models.length} model(s): ${st.models.slice(0, 6).join(", ")}${st.models.length > 6 ? "…" : ""}` : "No models listed."}
                </div>
              )}
              {st.state === "fail" && <div className="error small">Not reachable: {st.detail}</div>}
            </article>
          );
        })}
      </div>
    </div>
  );
}
