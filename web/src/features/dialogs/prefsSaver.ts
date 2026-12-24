import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useSyncExternalStore } from "react";
import { link } from "../../api/link";

/** What is not yet answered for, by key: the value a control shows meanwhile, and why the last save of it was refused. */
interface State { drafts: Record<string, unknown>; refused: Record<string, string> }

const without = <T>(all: Record<string, T>, key: string) => Object.fromEntries(Object.entries(all).filter(([k]) => k !== key));

/** Saves go one after another, so answers come back in order; of one key only the newest value waits. */
function saver(qc: QueryClient) {
  let state: State = { drafts: {}, refused: {} };
  /** Counts the sessions that ended: what was queued in an earlier one is dropped. */
  let session = 0;
  let tail: Promise<unknown> = Promise.resolve();
  const waiting = new Map<string, unknown>();
  const windows = new Set<() => void>();
  const set = (next: State) => { state = next; windows.forEach((l) => l()); };
  /** Runs `job` after everything queued before it. `live` turns false when the session ends; a job not begun by then never runs. */
  const after = <T>(job: (live: () => boolean) => Promise<T>): Promise<T | undefined> => {
    const mine = session;
    const live = () => mine === session;
    const next = tail.then(() => (live() ? job(live) : undefined));
    tail = next.catch(() => undefined);
    return next;
  };
  const send = (key: string) => after(async (live) => {
    const value = waiting.get(key);
    waiting.delete(key);
    try {
      const out = await link.call("prefs.set", { [key]: value } as never);
      if (!live()) return;
      qc.setQueryData(["prefs.get", {}], out);
      if (!waiting.has(key)) set({ ...state, drafts: without(state.drafts, key) });
    } catch (e) {
      // a newer value still waits: it is what counts. A refusal no window can show is forgotten
      if (live() && !waiting.has(key)) set({ drafts: without(state.drafts, key), refused: windows.size ? { ...state.refused, [key]: (e as Error).message } : state.refused });
    }
  });
  return {
    state: () => state,
    subscribe: (l: () => void) => { windows.add(l); return () => { windows.delete(l); }; },
    after,
    forgetRefusals: () => set({ ...state, refused: {} }),
    forgetSession: () => { session++; tail = Promise.resolve(); waiting.clear(); set({ drafts: {}, refused: {} }); },
    save: (key: string, value: unknown) => {
      set({ drafts: { ...state.drafts, [key]: value }, refused: without(state.refused, key) });
      const queued = waiting.has(key);
      waiting.set(key, value);
      if (!queued) void send(key);
    },
  };
}

/** One per client, not per window: a window closed and opened again keeps the order. */
const savers = new WeakMap<QueryClient, ReturnType<typeof saver>>();

export function saverOf(qc: QueryClient) {
  let mine = savers.get(qc);
  if (!mine) savers.set(qc, (mine = saver(qc)));
  return mine;
}

export function usePrefsSaver() {
  const { subscribe, state, save, forgetRefusals } = saverOf(useQueryClient());
  useEffect(() => forgetRefusals, [forgetRefusals]);
  return { ...useSyncExternalStore(subscribe, state), save };
}
