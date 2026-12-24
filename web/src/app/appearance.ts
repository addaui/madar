import { apply, type Preset } from "@nuah/theme-engine";
import { useEffect, useRef, useSyncExternalStore } from "react";
import { themesOf, useDescribe, useOverrides, usePrefs } from "../api/session";
import { applyUiFont, useFontLibrary } from "../api/fonts";
import type { Lang } from "../i18n/i18n";
import { effectiveScheme, useDeviceScheme } from "./deviceScheme";

export const DEFAULT_THEME = "shadcn";

const prefersDark = {
  subscribe(cb: () => void) { const m = matchMedia("(prefers-color-scheme: dark)"); m.addEventListener("change", cb); return () => m.removeEventListener("change", cb); },
  get: () => matchMedia("(prefers-color-scheme: dark)").matches,
};

/** The device's own light or dark, for what follows it (Auto). */
export const useDeviceDark = (): boolean => useSyncExternalStore(prefersDark.subscribe, prefersDark.get, () => false);

/** A look shown instead of the stored one: the draft of the Appearance window while it is open. */
export interface LiveLook { preset: Preset; overrides: Record<string, string | number | boolean>; scheme: string }
let live: LiveLook | null = null;
const liveListeners = new Set<() => void>();
const liveStore = {
  get: () => live,
  subscribe: (l: () => void) => { liveListeners.add(l); return () => { liveListeners.delete(l); }; },
};
/** Shows a look on the page without saving it; `null` brings the stored one back. */
export function showLook(look: LiveLook | null): void {
  live = look;
  liveListeners.forEach((l) => l());
}

/** The language the person chose (English unless they chose Arabic). */
export function useLang(): Lang {
  return usePrefs().language === "ar" ? "ar" : "en";
}

/**
 * Writes the theme, language and direction onto <html>. It keeps something outside React (the document) in step with the person's
 * choices. It alone applies the theme, so nothing read again or switched on the device writes over a look shown live.
 */
export function useApplyAppearance(): void {
  const describe = useDescribe();
  const prefs = usePrefs();
  const overrides = useOverrides();
  const lang = useLang();
  const dark = useDeviceDark();
  const shown = useSyncExternalStore(liveStore.subscribe, liveStore.get, () => null);
  const fonts = useFontLibrary();
  const themes = themesOf(describe);
  const name = prefs.theme ?? DEFAULT_THEME;
  const preset = (themes.find((t) => t.id === "@nuah/theme-" + name || t.id === name) ?? themes.find((t) => t.id === "@nuah/theme-" + DEFAULT_THEME) ?? themes[0])?.tokens;

  // while a look is shown live, a change of the stored one applies nothing
  const look = shown?.preset ?? preset, own = shown ? shown.overrides : overrides;
  // this device may say light or dark for itself, over the account's mode
  const [device] = useDeviceScheme(describe.who?.subject ?? "");
  const scheme = effectiveScheme(device, shown ? shown.scheme : prefs.scheme);
  useEffect(() => {
    if (look) apply(look, own, scheme, lang === "ar");
  }, [look, own, scheme, lang, dark]);

  // when this goes (the session ends) while a draft is shown, the stored look is left on the page, not the draft
  const stored = useRef<() => void>(undefined);
  useEffect(() => { stored.current = preset && (() => apply(preset, overrides, effectiveScheme(device, prefs.scheme), lang === "ar")); });
  useEffect(() => () => stored.current?.(), []);

  // the interface font of this language (ADR 0090): a family made of one face per script, which the theme's `font: ui` names
  useEffect(() => { void applyUiFont(fonts, lang); }, [fonts, lang]);

  useEffect(() => {
    const root = document.documentElement;
    root.lang = lang;
    root.dir = lang === "ar" ? "rtl" : "ltr";
    if (prefs.avatar_color) root.style.setProperty("--avatar", prefs.avatar_color); else root.style.removeProperty("--avatar");
  }, [lang, prefs.avatar_color]);
}
