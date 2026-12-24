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

/** What was changed here, over the stored overrides: a value, or null for a key taken away. */
export type Patch = Record<string, Value | null>;

export function patched(stored: Record<string, Value>, patch: Patch): Record<string, Value> {
  const out = { ...stored };
  for (const [k, v] of Object.entries(patch)) if (v === null) delete out[k]; else out[k] = v;
  return out;
}

/** The most keys `prefs.set` takes at once. */
const AT_ONCE = 40;

/** Writes the answer into the cache only while the session that asked lasts. */
async function setPrefs(qc: QueryClient, all: [string, unknown][], live: () => boolean) {
  const out = await link.call("prefs.set", Object.fromEntries(all) as never);
  if (live()) qc.setQueryData(["prefs.get", {}], out);
}

/** Why a save failed: the server's words, its reason, and whether it could not be reached at all. */
export interface Failure { why: string; reason?: string | null; offline: boolean }
/** `refused`: nothing was saved. `undone`: what was saved is put back. `half`: it could not be. */
export type SaveProblem = Failure & { kind: "refused" | "undone" | "half" };

const failure = (e: unknown): Failure => {
  const { message, reason, category, status } = e as { message: string; reason?: string; category?: string; status?: number };
  return { why: message, reason, offline: category === "unavailable" && !status };
};

/**
 * Saves the look: the overrides first, then the preferences that differ from the stored ones. The changes go over the overrides and
 * the lock as they are now, read here, so nothing changed or freed elsewhere is written over; `held` says a change was to a part
 * that is locked by now, and was not sent. When a preference is refused, what was already saved is put back. `live` turns false when
 * the session ends: nothing more is sent or kept, and the answer is nothing.
 */
export async function saveLook(qc: QueryClient, look: { patch: Patch; wanted: Obj }, live: () => boolean): Promise<{ held: boolean; problem?: SaveProblem } | undefined> {
  const save = (overrides: Obj) => link.call("appearance.save", { overrides, face: FACE } as never);
  let held = false, previous: Record<string, Value>;
  try {
    const [stored, schema] = await Promise.all([link.call("appearance.get", {}), link.call("appearance.schema", { face: FACE })]) as unknown as [{ overrides: Record<string, Value> }, { items: { key: string; locked?: boolean }[] }];
    if (!live()) return;
    const locked = new Set(schema.items.filter((i) => i.locked).map((i) => i.key));
    const free = (k: string) => !locked.has(plain(k));
    held = !Object.keys(look.patch).every(free);
    previous = keep(stored.overrides, free);
    await save(patched(previous, keep(look.patch, free)));
  } catch (e) {
    return live() ? { held, problem: { kind: "refused", ...failure(e) } } : undefined;
  }
  const before = qc.getQueryData<Obj>(["prefs.get", {}]) ?? {};
  const changed = Object.entries(look.wanted).filter(([k, v]) => v !== before[k]);
  for (let at = 0; at < changed.length && live(); at += AT_ONCE) {
    try {
      await setPrefs(qc, changed.slice(at, at + AT_ONCE), live);
    } catch (e) {
      let undone = true;
      const back = changed.slice(0, at).map(([k]): [string, unknown] => [k, before[k]]);
      for (let i = 0; i < back.length && live(); i += AT_ONCE) await setPrefs(qc, back.slice(i, i + AT_ONCE), live).catch(() => { undone = false; });
      if (live()) await save(previous).catch(() => { undone = false; });
      return live() ? { held, problem: { kind: undone ? "undone" : "half", ...failure(e) } } : undefined;
    }
  }
  return live() ? { held } : undefined;
}
