import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useSyncExternalStore } from "react";
import { link } from "../../api/link";

/** What is not yet answered for, by key: the value a control shows meanwhile, and why the last save of it was refused. */
interface State { drafts: Record<string, unknown>; refused: Record<string, string> }

const without = <T>(all: Record<string, T>, key: string) => Object.fromEntries(Object.entries(all).filter(([k]) => k !== key));

/** Saves go one after another, so answers come back in order; of one key only the newest value waits. */
function saver(qc: QueryClient) {
  let state: State = { drafts: {}, refused: {} };
  const waiting = new Map<string, unknown>();
  const listeners = new Set<() => void>();
  let sending = false;
  const set = (next: State) => { state = next; listeners.forEach((l) => l()); };
  const send = async () => {
    sending = true;
    // a map also visits what is added while it is walked
    for (const [key, value] of waiting) {
      waiting.delete(key);
      try {
        qc.setQueryData(["prefs.get", {}], await link.call("prefs.set", { [key]: value } as never));
        if (!waiting.has(key)) set({ ...state, drafts: without(state.drafts, key) });
      } catch (e) {
        // a newer value still waits: it is what counts
        if (!waiting.has(key)) set({ drafts: without(state.drafts, key), refused: { ...state.refused, [key]: (e as Error).message } });
      }
    }
    sending = false;
  };
  return {
    state: () => state,
    subscribe: (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; },
    forgetRefusals: () => set({ ...state, refused: {} }),
    save: (key: string, value: unknown) => {
      set({ drafts: { ...state.drafts, [key]: value }, refused: without(state.refused, key) });
      waiting.set(key, value);
      if (!sending) void send();
    },
  };
}

/** One per client, not per window: a window closed and opened again keeps the order. */
const savers = new WeakMap<QueryClient, ReturnType<typeof saver>>();

export function usePrefsSaver() {
  const qc = useQueryClient();
  let mine = savers.get(qc);
  if (!mine) savers.set(qc, (mine = saver(qc)));
  const { subscribe, state, save, forgetRefusals } = mine;
  useEffect(() => forgetRefusals, [forgetRefusals]);
  return { ...useSyncExternalStore(subscribe, state), save };
}
