import type { QueryClient } from "@tanstack/react-query";
import { FACE } from "../../api/face";
import { link } from "../../api/link";

export type Value = string | number | boolean;
export type Obj = Record<string, unknown>;

/** What `appearance.preview` answers: the overrides the person would have, and what of the text is left out. */
export interface Preview { theme?: string; scheme?: string; overrides: Record<string, Value>; settings: Obj; left_out: { key: string; why: "unknown" | "not_used" | "locked" | "bad_value" | "no_such_theme" | "picture" }[] }

/** The token a key is about: a colour has one key for each scheme. */
export const plain = (key: string) => key.replace(/^(light|dark):/, "");

/** A value as this app draws it: it draws the hairline material as the flat one. */
export const drawn = (key: string, value: Value | undefined) => (key === "material" && value === "hairline" ? "flat" : value);

export const keep = <T>(all: Record<string, T>, wanted: (key: string) => boolean): Record<string, T> => Object.fromEntries(Object.entries(all).filter(([k]) => wanted(k)));

/** The most keys `prefs.set` takes at once. */
const AT_ONCE = 40;

async function setPrefs(qc: QueryClient, all: [string, unknown][]) {
  qc.setQueryData(["prefs.get", {}], await link.call("prefs.set", Object.fromEntries(all) as never));
}

export type SaveProblem = { kind: "locked" } | { kind: "refused" | "undone" | "half"; why: string };

/**
 * Saves the look: the overrides first, then the preferences that differ from the stored ones. When a preference is refused,
 * what was already saved is put back: `undone` when that worked, `half` when it did not. `live` turns false when the session ends,
 * and nothing more is sent.
 */
export async function saveLook(qc: QueryClient, look: { overrides: Obj; previous: Obj; wanted: Obj }, live: () => boolean): Promise<SaveProblem | undefined> {
  const save = (overrides: Obj) => link.call("appearance.save", { overrides, face: FACE } as never);
  try {
    await save(look.overrides);
  } catch (e) {
    const { reason, message } = e as { reason?: string; message: string };
    return reason === "appearance.locked" ? { kind: "locked" } : { kind: "refused", why: message };
  }
  const before = qc.getQueryData<Obj>(["prefs.get", {}]) ?? {};
  const changed = Object.entries(look.wanted).filter(([k, v]) => v !== before[k]);
  for (let at = 0; at < changed.length && live(); at += AT_ONCE) {
    try {
      await setPrefs(qc, changed.slice(at, at + AT_ONCE));
    } catch (e) {
      const why = (e as Error).message;
      if (!live()) return;
      let undone = true;
      const back = changed.slice(0, at).map(([k]): [string, unknown] => [k, before[k]]);
      for (let i = 0; i < back.length && live(); i += AT_ONCE) await setPrefs(qc, back.slice(i, i + AT_ONCE)).catch(() => { undone = false; });
      if (live()) await save(look.previous).catch(() => { undone = false; });
      return { kind: undone ? "undone" : "half", why };
    }
  }
}
