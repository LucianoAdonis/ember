import { api } from "./api";
import type { AppSettings } from "./types";
import { CLOUD_KINDS } from "./types";

/**
 * First run: makes the local engine that is already running the default, so someone with
 * only Ollama doesn't start on LM Studio. Returns the new settings, or null if nothing changed.
 */
export async function adoptRunningEngine(): Promise<AppSettings | null> {
  try {
    const before = (await api.getSettings()).defaultEngineId;
    const local = (await api.listEngines()).filter((e) => !CLOUD_KINDS.includes(e.kind));
    // All at once: a port nobody listens on can take seconds to fail on Windows.
    const models = await Promise.all(local.map((e) => api.engineModels(e).catch(() => [])));
    const running = local.filter((_, i) => models[i].length > 0);
    if (!running.length || running.some((e) => e.id === before)) return null;
    const now = await api.getSettings();
    if (now.defaultEngineId !== before) return null; // Picked by hand meanwhile.
    const next = { ...now, defaultEngineId: running[0].id };
    await api.saveSettings(next);
    return next;
  } catch {
    return null;
  }
}
