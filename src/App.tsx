import { useEffect, useState } from "react";
import { api, inTauri } from "./lib/api";
import type { AppSettings, Character } from "./lib/types";
import Characters from "./pages/Characters";
import Studio from "./pages/Studio";
import ChatPage from "./pages/Chat";
import Engines from "./pages/Engines";
import Settings from "./pages/Settings";
import AgeGate from "./components/AgeGate";

export type View =
  | { page: "characters" }
  | { page: "studio"; id?: string; draft?: Character }
  | { page: "chat"; characterId: string; chatId?: string }
  | { page: "engines" }
  | { page: "settings" };

export default function App() {
  const [view, setView] = useState<View>({ page: "characters" });
  const [settings, setSettings] = useState<AppSettings | null>(null);

  useEffect(() => {
    api.getSettings().then(setSettings);
  }, []);

  useEffect(() => {
    if (settings) document.documentElement.dataset.theme = settings.theme;
  }, [settings]);

  if (!settings) return null;

  if (!settings.adultConfirmed) {
    return (
      <AgeGate
        onConfirm={async () => {
          const next = { ...settings, adultConfirmed: true };
          await api.saveSettings(next);
          setSettings(next);
        }}
      />
    );
  }

  const nav = (page: "characters" | "engines" | "settings", label: string) => (
    <button
      className={`nav-item ${view.page === page || (page === "characters" && (view.page === "studio" || view.page === "chat")) ? "active" : ""}`}
      onClick={() => setView({ page } as View)}
    >
      {label}
    </button>
  );

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">
          <span className="brand-mark" aria-hidden>
            ◆
          </span>
          Ember
        </div>
        {nav("characters", "Characters")}
        {nav("engines", "Engines")}
        {nav("settings", "Settings")}
        <div className="sidebar-foot">{inTauri ? "Local only · nothing leaves this computer" : "Browser preview (demo data)"}</div>
      </aside>
      <main className="main">
        {view.page === "characters" && <Characters go={setView} />}
        {view.page === "studio" && <Studio key={view.id ?? "new"} id={view.id} draft={view.draft} go={setView} />}
        {view.page === "chat" && (
          <ChatPage
            key={view.characterId}
            characterId={view.characterId}
            chatId={view.chatId}
            settings={settings}
            go={setView}
          />
        )}
        {view.page === "engines" && <Engines settings={settings} onSettings={setSettings} />}
        {view.page === "settings" && <Settings settings={settings} onSettings={setSettings} />}
      </main>
    </div>
  );
}
