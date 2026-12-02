import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { inTauri, errorText } from "../lib/api";

type State =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "latest" }
  | { kind: "available"; version: string; notes: string }
  | { kind: "installing"; percent: number | null }
  | { kind: "error"; message: string };

/** Settings section: shows the version and installs new releases from GitHub. */
export default function Updates() {
  const [state, setState] = useState<State>({ kind: "idle" });
  const [version, setVersion] = useState<string>("");

  useEffect(() => {
    if (inTauri) getVersion().then(setVersion).catch(() => {});
  }, []);

  async function check() {
    if (!inTauri) {
      setState({ kind: "error", message: "Updates work in the installed app, not the browser preview." });
      return;
    }
    setState({ kind: "checking" });
    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      const update = await check();
      if (!update) return setState({ kind: "latest" });
      setState({ kind: "available", version: update.version, notes: update.body ?? "" });
    } catch (e) {
      setState({ kind: "error", message: `Couldn't check for updates: ${errorText(e)}` });
    }
  }

  async function install() {
    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      const { relaunch } = await import("@tauri-apps/plugin-process");
      const update = await check();
      if (!update) return setState({ kind: "latest" });
      let total = 0;
      let done = 0;
      setState({ kind: "installing", percent: null });
      await update.downloadAndInstall((ev) => {
        if (ev.event === "Started") total = ev.data.contentLength ?? 0;
        if (ev.event === "Progress") {
          done += ev.data.chunkLength;
          setState({ kind: "installing", percent: total ? Math.round((done / total) * 100) : null });
        }
      });
      await relaunch();
    } catch (e) {
      setState({ kind: "error", message: `The update didn't install: ${errorText(e)}` });
    }
  }

  return (
    <>
      <h3 className="section">Updates</h3>
      <p className="muted small">
        {version ? `Ember ${version}. ` : ""}New versions come from Ember's GitHub releases, signed so only genuine builds install. Your
        characters, chats and vault stay as they are.
      </p>
      <div className="row">
        <button onClick={check} disabled={state.kind === "checking" || state.kind === "installing"}>
          {state.kind === "checking" ? "Checking…" : "Check for updates"}
        </button>
        {state.kind === "available" && (
          <button className="primary" onClick={install}>
            Install {state.version} and restart
          </button>
        )}
      </div>
      {state.kind === "latest" && <div className="ok small">You have the latest version.</div>}
      {state.kind === "available" && state.notes && <pre className="release-notes small">{state.notes}</pre>}
      {state.kind === "installing" && (
        <div className="muted small">Downloading{state.percent !== null ? ` ${state.percent}%` : "…"} Ember restarts when it's done.</div>
      )}
      {state.kind === "error" && <div className="error small">{state.message}</div>}
    </>
  );
}
