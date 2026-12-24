/**
 * Light or dark for this device only, kept in the browser for each person and never sent: the account stays as it is, and no lock of the
 * owner reaches it. Sign-out keeps it (it holds nothing private), so the person finds the device as they left it.
 */
import { createPersistedState, usePersistedValue } from "./ui-state";

export type DeviceScheme = "account" | "light" | "dark";

const store = (subject: string) => createPersistedState<DeviceScheme>("madar.scheme." + subject, "account", ["account", "light", "dark"]);
const stores = new Map<string, ReturnType<typeof store>>();
const nobody = { get: () => "account" as const, set: () => undefined, subscribe: () => () => undefined, fallback: "account" as const };
const storeOf = (subject: string) => {
  if (!subject) return nobody;
  let s = stores.get(subject);
  if (!s) stores.set(subject, (s = store(subject)));
  return s;
};

/** The choice of the signed-in person (`who.subject` of `describe`); with nobody signed in there is none. */
export function useDeviceScheme(subject: string): [DeviceScheme, (s: DeviceScheme) => void] {
  const s = storeOf(subject);
  return [usePersistedValue(s), s.set];
}

/** The mode in use: the device's choice, or the account's (`auto` follows the device's system setting). */
export const effectiveScheme = (device: DeviceScheme, account?: string): string => (device === "account" ? (account ?? "auto") : device);
