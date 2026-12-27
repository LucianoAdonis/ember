import { useEffect, useState } from "react";
import { Text } from "../components/Fields";
import { api, errorText } from "../lib/api";
import { destinationText } from "../components/DestinationLabel";
import type { AppSettings, Destination, EngineConfig } from "../lib/types";
import { CLOUD_KINDS } from "../lib/types";

type Status = { state: "idle" | "checking" | "ok" | "fail"; detail?: string; models?: string[] };

const HELP: Record<string, string> = {
  lmStudio: "Start the server in LM Studio (Developer tab), default port 1234.",
  ollama: "Ollama serves on port 11434 as soon as it is running. Leave the model empty to use the first one you have.",
  llamaCpp: "Run llama-server -m model.gguf --port 8080.",
  koboldCpp: "KoboldCpp serves an OpenAI-compatible API on port 5001.",
  mlx: "On a Mac: pip install mlx-lm, then mlx_lm.server --model <repo> --port 8081.",
  custom: "Any server on your network with an OpenAI-compatible /v1/chat/completions endpoint.",
  anthropic: "Claude through Anthropic's API. Needs an API key from console.anthropic.com. Default model: Claude Opus 5.5.",
  bedrock: "Claude through Amazon Bedrock with a Bedrock API key. Set the AWS region your models are enabled in.",
  openAiCloud: "Any hosted OpenAI-compatible API: OpenRouter, OpenAI, Together, Groq, DeepInfra and others.",
};

export default function Engines({ settings, onSettings }: { settings: AppSettings; onSettings: (s: AppSettings) => void }) {
  const [list, setList] = useState<EngineConfig[]>([]);
  const [cloud, setCloud] = useState<EngineConfig[]>([]);
  const [status, setStatus] = useState<Record<string, Status>>({});
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState("");

  useEffect(() => {
    api.listEngines().then(setList).catch((e) => setError(errorText(e)));
    api.cloudPresets().then(setCloud);
  }, []);

  // The badge follows the address and model as typed, not the kind of engine.
  const [goes, setGoes] = useState<Record<string, Destination>>({});
  useEffect(() => {
    let current = true;
    Promise.all(list.map(async (e) => [e.id, await api.engineDestination(e)] as const))
      .then((d) => current && setGoes(Object.fromEntries(d)))
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [list]);

  const update = (i: number, patch: Partial<EngineConfig>) => {
    setList(list.map((e, j) => (i === j ? { ...e, ...patch } : e)));
    setDirty(true);
  };

  const add = (e: EngineConfig) => {
    let id = e.id;
    for (let n = 2; list.some((x) => x.id === id); n++) id = `${e.id}-${n}`;
    setList([...list, { ...e, id }]);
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
      setSaved("Saved");
      setTimeout(() => setSaved(""), 1500);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function makeDefault(id: string) {
    const next = { ...settings, defaultEngineId: id };
    await api.saveSettings(next);
    onSettings(next);
  }

  const local = list.map((e, i) => ({ e, i })).filter(({ e }) => !CLOUD_KINDS.includes(e.kind));
  const remote = list.map((e, i) => ({ e, i })).filter(({ e }) => CLOUD_KINDS.includes(e.kind));

  const card = ({ e, i }: { e: EngineConfig; i: number }) => {
    const st = status[e.id] ?? { state: "idle" };
    const isCloud = CLOUD_KINDS.includes(e.kind);
    return (
      <article key={e.id} className="engine">
        <div className="engine-head">
          <h3>{e.name}</h3>
          {goes[e.id] && goes[e.id].place !== "thisComputer" && (
            <span className="badge cloud" title={destinationText(goes[e.id])}>
              {goes[e.id].place === "network" ? "Your network" : isCloud ? "Cloud" : "Internet"}
            </span>
          )}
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
          <button className="ghost x" title="Remove" onClick={() => (setList(list.filter((_, j) => j !== i)), setDirty(true))}>
            ×
          </button>
        </div>
        <p className="muted small">{HELP[e.kind]}</p>
        <div className="three">
          <Text label="Name" value={e.name} onChange={(v) => update(i, { name: v })} />
          {e.kind === "bedrock" ? (
            <Text label="AWS region" value={e.region} onChange={(v) => update(i, { region: v })} placeholder="us-east-1" />
          ) : (
            <Text label="URL" value={e.baseUrl} onChange={(v) => update(i, { baseUrl: v })} />
          )}
          <Text label="Default model" value={e.defaultModel} onChange={(v) => update(i, { defaultModel: v })} placeholder="Whatever is loaded" />
        </div>
        {(isCloud || e.kind === "custom") && (
          <label className="field">
            <span className="field-label">API key{isCloud ? "" : " (optional)"}</span>
            <input type="password" value={e.apiKey} onChange={(ev) => update(i, { apiKey: ev.target.value })} placeholder="Kept in Ember's database, encrypted when the vault is on" />
          </label>
        )}
        {st.state === "ok" && (
          <div className="ok small">
            Connected.{" "}
            {st.models?.length
              ? `${st.models.length} model(s): ${st.models.slice(0, 6).join(", ")}${st.models.length > 6 ? "…" : ""}`
              : "No models listed."}
          </div>
        )}
        {st.state === "fail" && <div className="error small">Not reachable: {st.detail}</div>}
      </article>
    );
  };

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Engines</h1>
          <p className="muted">Where replies come from. Each character can use a different engine and model (Studio → Model).</p>
        </div>
        <div className="row">
          {saved && <span className="saved">{saved}</span>}
          <button className="primary" onClick={save} disabled={!dirty}>
            Save
          </button>
        </div>
      </header>
      {error && <div className="error">{error}</div>}

      <h3 className="section">Your own engines</h3>
      <div className="engine-list">{local.map(card)}</div>
      <button
        className="ghost"
        onClick={() => add({ id: "custom", name: "Custom server", kind: "custom", baseUrl: "http://127.0.0.1:8000/v1", apiKey: "", defaultModel: "", region: "" })}
      >
        + Add a local server
      </button>

      <h3 className="section">Cloud</h3>
      <p className="muted small">
        Bigger models without a big GPU, paid per use with your own key. Conversations with characters on a cloud engine are sent to that
        provider and follow its usage rules, which are stricter than a local model's for explicit content.
      </p>
      <div className="engine-list">{remote.map(card)}</div>
      <div className="row wrap">
        {cloud.map((c) => (
          <button key={c.id} className="chip-button" onClick={() => add(c)}>
            + {c.name}
          </button>
        ))}
      </div>
    </div>
  );
}
