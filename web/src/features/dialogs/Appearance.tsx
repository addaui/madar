import { useQueryClient } from "@tanstack/react-query";
import { apca, resolve, type Preset } from "@nuah/theme-engine";
import { useEffect, useRef, useState } from "react";
import { FACE } from "../../api/face";
import { invalidate, useRead } from "../../api/hooks";
import { themesOf, useDescribe, useOverrides, usePrefs } from "../../api/session";
import { DEFAULT_THEME, showLook, useDeviceDark } from "../../app/appearance";
import { effectiveScheme, useDeviceScheme } from "../../app/deviceScheme";
import { inLang, useI18n, type Key, type Label } from "../../i18n/i18n";
import { cn } from "../../lib/cn";
import { Button, IconButton } from "../../ui/Button";
import { Checkbox } from "../../ui/Check";
import { ColorField } from "../../ui/ColorField";
import { TextArea } from "../../ui/Field";
import { Segmented } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { Slider } from "../../ui/Slider";
import { ToggleChip } from "../../ui/Toggle";
import { toast } from "../../ui/overlays";
import { DeviceSchemeChoice } from "./DeviceSchemeChoice";
import { Window } from "./Dialog";
import { drawn, keep, patched, plain, saveLook, type Obj, type Patch, type Preview, type SaveProblem, type Value } from "./look";
import { PasteLook, type Comparison } from "./PasteLook";
import { saverOf } from "./prefsSaver";
import { SettingControl, type Setting } from "./SettingControl";

interface Item { key: string; group: string; type: "color" | "bool" | "choice" | "number" | "number_or_auto"; label: Label; per_scheme?: boolean; basic?: boolean; choices?: string[]; min?: number; max?: number; locked?: boolean; used?: boolean }
interface Schema { groups: { id: string; label: Label }[]; items: Item[] }

/**
 * The customizer (Nuah ADR 0028): the theme's tokens, changed live and saved as the person's overrides. It shows what this app draws;
 * what the owner locked has no control and is never put into the draft or sent.
 */
export function Appearance({ onClose }: { onClose: () => void }) {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const describe = useDescribe();
  const prefs = usePrefs() as Obj & { theme?: string; scheme?: "auto" | "light" | "dark" };
  const saved = useOverrides();
  const schema = useRead("appearance.schema", { face: FACE }).data as Schema;
  const declared = (useRead("prefs.schema", { face: FACE }).data as { items: Setting[] }).items;
  const themes = themesOf(describe);
  const items = schema.items.filter((i) => i.used !== false);
  const locked = new Set(schema.items.filter((i) => i.locked).map((i) => i.key));
  const shown = new Set(items.filter((i) => !i.locked).map((i) => i.key));
  const themeLocked = !!declared.find((i) => i.key === "theme")?.locked;
  /** The declared settings about looks. */
  const settings = declared.filter((i) => i.plugin && i.about === "looks" && i.used !== false);
  const unlocked = (all: Record<string, Value>) => keep(all, (k) => !locked.has(plain(k)));

  // only what the person chose here; the rest follows what is stored
  const [pickedTheme, setTheme] = useState<string>();
  const [pickedScheme, setScheme] = useState<"auto" | "light" | "dark">();
  const [picked, setPicked] = useState<Obj>({});
  const theme = (!themeLocked && pickedTheme) || (prefs.theme ?? DEFAULT_THEME);
  const scheme = pickedScheme ?? prefs.scheme ?? "auto";
  const current = (i: Setting) => picked[i.key] ?? prefs[i.key] ?? i.default;
  // another publisher's theme is kept by its whole id
  const themeOf = (name: string) => themes.find((x) => x.id === "@nuah/theme-" + name || x.id === name) ?? themes[0]!;
  const preset: Preset = themeOf(theme).tokens;
  // only the changes are kept here, so the rest of the draft is the stored look as it is read
  const [patch, setPatch] = useState<Patch>({});
  const draft = patched(saved, patch);
  const [advanced, setAdvanced] = useState(false);
  const [pasting, setPasting] = useState(false);
  const [byHand, setByHand] = useState<string | null>(null);   // the copy to take by hand, when the clipboard is refused
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<SaveProblem | null>(null);
  const pasteButton = useRef<HTMLButtonElement>(null);
  const rtl = lang === "ar";
  const look = unlocked(draft);
  // the mode on screen, whose colours are edited here
  const [device] = useDeviceScheme(describe.who?.subject ?? "");
  const deviceDark = useDeviceDark();
  const effective = effectiveScheme(device, scheme);
  const onScreen = effective === "auto" ? (deviceDark ? "dark" : "light") : effective;
  const T = resolve(preset, look, onScreen, rtl);
  const sc = T.sc;

  // the draft is shown live, handed over again only when what it says changes; closing brings the stored look back, which after saving is the new one
  const lookText = JSON.stringify(look);
  useEffect(() => { showLook({ preset, overrides: JSON.parse(lookText) as Record<string, Value>, scheme }); }, [preset, lookText, scheme]);
  const open = useRef(true);
  useEffect(() => { open.current = true; return () => { open.current = false; showLook(null); }; }, []);

  // the owner may have locked or freed a part since these were last read
  useEffect(() => { void invalidate(qc, ["appearance.schema", "appearance.get", "prefs.schema"]); }, [qc]);

  const baseOf = (k: string): Value => {
    const [s, n] = k.includes(":") ? (k.split(":") as [string, string]) : [null, k];
    if (s) return (preset[s as "light" | "dark"] as unknown as Record<string, string>)[n]!;
    if (k.startsWith("sig.")) return !!preset.sig?.[k.slice(4)];
    if (k === "dpct") return 100;
    // a theme may leave an option out: it then has the first choice
    return (preset.tokens[k] ?? schema.items.find((i) => i.key === k)?.choices?.[0]) as Value;
  };
  const val = (k: string) => draft[k] ?? baseOf(k);
  const set = (k: string, v: Value) => setPatch((all) => ({ ...all, [k]: v === drawn(k, baseOf(k)) ? null : v }));
  const clear = (k: string) => setPatch((all) => ({ ...all, [k]: null }));
  /** The keys of what is shown here and unlocked: a colour has one for each scheme. */
  const shownKeys = () => items.filter((i) => !i.locked).flatMap((i) => (i.per_scheme ? ["light:" + i.key, "dark:" + i.key] : [i.key]));
  // Reset and another theme clear what is shown here; what is hidden or locked stays as stored
  const reset = () => setPatch((all) => ({ ...all, ...Object.fromEntries(shownKeys().map((k) => [k, null])) }));

  const choiceName = (c: string) => (t(("tok_" + c) as Key) === "tok_" + c ? c : t(("tok_" + c) as Key));
  const themeName = (name: string) => themeOf(name).name ?? name;
  const schemeName = (s: string) => (s === "light" ? t("modeLight") : s === "dark" ? t("modeDark") : t("modeAuto"));
  const tokenLabel = (key: string) => {
    const it = schema.items.find((i) => i.key === plain(key));
    if (!it) return key;
    const scheme = key === plain(key) ? "" : ` (${schemeName(key.slice(0, key.indexOf(":")))})`;
    return inLang(it.label, lang) + scheme;
  };
  const tokenValue = (key: string, v: Value | undefined) => {
    const k = plain(key), x = drawn(k, v);
    if (x === undefined) return t("fromTheme");
    if (typeof x === "boolean") return x ? t("yes") : t("no");
    if (x === "auto") return t("auto");
    if ((k === "rbtn" || k === "rchip") && Number(x) >= 40) return t("pill");
    return schema.items.find((i) => i.key === k)?.type === "choice" ? choiceName(String(x)) : String(x);
  };
  const settingValue = (it: Setting, v: unknown) => {
    if (typeof v === "boolean") return v ? t("yes") : t("no");
    const choice = it.choices?.find((c) => c.value === v);
    return choice ? inLang(choice.label, lang) : String(v);
  };

  /** The changes and choices a pasted look gives: it replaces what is shown here; what it left out stays as on screen. */
  const taken = (p: Preview) => {
    const left = new Set(p.left_out.map((o) => o.key));
    const changes: Patch = Object.fromEntries(shownKeys().filter((k) => !left.has(k)).map((k) => [k, p.overrides[k] ?? null]));
    // the server does not know which settings the owner holds
    const mine = settings.filter((i) => p.settings[i.key] !== undefined);
    return {
      patch: changes,
      theme: themeLocked ? undefined : p.theme,
      scheme: p.scheme as "auto" | "light" | "dark" | undefined,
      settings: Object.fromEntries(mine.filter((i) => !i.locked).map((i) => [i.key, p.settings[i.key]])),
      held: mine.filter((i) => i.locked).map((i) => i.key),
    };
  };
  const compare = (p: Preview): Comparison => {
    const next = taken(p);
    const after = patched(draft, next.patch);
    const changes: Comparison["changes"] = [];
    const change = (key: string, label: string, from: string, to: string) => changes.push({ key, label, from, to });
    if (next.theme && next.theme !== theme) change("theme", t("preset"), themeName(theme), themeName(next.theme));
    if (next.scheme && next.scheme !== scheme) change("scheme", t("mode"), schemeName(scheme), schemeName(next.scheme));
    // in the order of the page
    const place = (k: string) => schema.items.findIndex((i) => i.key === plain(k));
    for (const k of [...new Set([...Object.keys(draft), ...Object.keys(after)])].sort((a, b) => place(a) - place(b) || a.localeCompare(b))) {
      if (drawn(plain(k), draft[k]) !== drawn(plain(k), after[k])) change(k, tokenLabel(k), tokenValue(k, draft[k]), tokenValue(k, after[k]));
    }
    for (const i of settings) {
      const to = next.settings[i.key];
      if (to !== undefined && to !== current(i)) change(i.key, inLang(i.label, lang), settingValue(i, current(i)), settingValue(i, to));
    }
    const label = (key: string) => {
      if (key === "theme") return t("preset");
      if (key === "scheme") return t("mode");
      const i = declared.find((d) => d.key === key);
      return i ? inLang(i.label, lang) : tokenLabel(key);
    };
    const leftOut = [...p.left_out, ...next.held.map((key) => ({ key, why: "locked" as const }))];
    return { changes, leftOut: leftOut.map((o) => ({ key: o.key, label: label(o.key), why: t(("why_" + o.why) as Key) })) };
  };
  const closePaste = () => { pasteButton.current?.focus(); setPasting(false); };
  const use = (p: Preview) => {
    const next = taken(p);
    setPatch((all) => ({ ...all, ...next.patch }));
    if (next.theme) setTheme(next.theme);
    if (next.scheme) setScheme(next.scheme);
    setPicked((all) => ({ ...all, ...next.settings }));
    closePaste();
  };

  const why = (x: SaveProblem) => {
    const locked = x.reason === "appearance.locked" || x.reason === "prefs.locked";
    if (locked && x.kind !== "half") return t("lookLocked");
    // inside a longer sentence the offline words lose their full stop
    const offline = x.kind === "refused" ? t("recordsNeedConnection") : t("recordsNeedConnection").replace(/\.$/, "");
    return t(x.kind === "half" ? "lookHalf" : x.kind === "undone" ? "lookUndone" : "lookRefused", { why: locked ? t("lockedPart") : x.offline ? offline : x.why });
  };
  const save = async () => {
    setSaving(true);
    setProblem(null);
    const wanted: Obj = keep(picked, (k) => settings.some((i) => i.key === k && !i.locked));
    if (pickedTheme && !themeLocked) wanted.theme = pickedTheme;
    if (pickedScheme) wanted.scheme = pickedScheme;
    // in the queue of the Settings saves, so the two never cross
    const done = await saverOf(qc).after((live) => saveLook(qc, { patch, wanted }, live));
    if (!done) return;
    const { held, problem } = done;
    await qc.invalidateQueries({ queryKey: ["appearance.get"] });
    const locked = held || problem?.reason === "appearance.locked" || problem?.reason === "prefs.locked";
    if (locked) await Promise.all([qc.invalidateQueries({ queryKey: ["appearance.schema"] }), qc.invalidateQueries({ queryKey: ["prefs.schema"] })]);
    if (problem) {
      // said here, or in a notice when the window was closed meanwhile
      if (!open.current) return void toast(why(problem));
      setProblem(problem);
      return setSaving(false);
    }
    if (held) toast(t("lookHeld"));
    if (open.current) onClose();
  };
  const exportLook = async () => {
    const overrides = Object.fromEntries(Object.entries(draft).filter(([k]) => shown.has(plain(k))).map(([k, v]) => [k, drawn(k, v)]));
    const text = JSON.stringify({ format: "look/2", theme, scheme, overrides, settings: Object.fromEntries(settings.filter((i) => !i.locked).map((i) => [i.key, current(i)])) }, null, 2);
    try { await navigator.clipboard.writeText(text); toast(t("lookCopied")); setByHand(null); } catch { setByHand(text); }
  };

  const p = T.pal;
  const rows: [string, string, string, number][] = [[t("cBody"), p.text, p.surface, 75], [t("cMuted"), p.muted, p.surface, 60], [t("cButton"), T.on(p.primary), p.primary, 60], [t("cAccent"), p.accent, p.surface, 45]];
  const byOwner = <span className="text-[13px] font-normal normal-case tracking-normal text-muted-foreground">{t("setByOwner")}</span>;

  const control = (it: Item) => {
    const k = it.per_scheme ? sc + ":" + it.key : it.key, v = val(k);
    const name = inLang(it.label, lang);
    if (it.type === "color") return <span className="inline-flex items-center gap-1.5"><ColorField live label={name} value={String(v)} onChange={(x) => set(k, x)} />{draft[k] !== undefined && <IconButton icon="close" size="sm" label={t("clear")} onPress={() => clear(k)} />}</span>;
    if (it.type === "bool") return <Checkbox aria-label={name} isSelected={!!v} onChange={(x) => set(k, x)} />;
    if (it.type === "choice") return <Select label={name} value={String(drawn(k, v))} onChange={(x) => set(k, x)} options={(it.choices ?? []).map((c) => ({ value: c, label: choiceName(c) }))} />;
    const auto = it.type === "number_or_auto" && v === "auto";
    return (
      <span className="inline-flex items-center gap-2">
        {it.type === "number_or_auto" && <Checkbox className="text-xs text-muted-foreground" isSelected={auto} onChange={(x) => set(k, x ? "auto" : Number(it.min ?? 0))}>auto</Checkbox>}
        <Slider label={name} className="w-36" minValue={Number(it.min ?? 0)} maxValue={Number(it.max ?? 100)} step={k === "bw" ? 0.5 : 1} value={auto ? Number(it.min ?? 0) : Number(v)} isDisabled={auto} onChange={(x) => set(k, x)}
          format={(x) => (auto ? t("auto") : (k === "rbtn" || k === "rchip") && x >= 40 ? t("pill") : String(x))} />
      </span>
    );
  };

  return (
    <Window title={t("customize")} onClose={onClose} wide>
      {/* held still while a save is on its way: a change made then would be lost when the window closes */}
      <div inert={saving} className={cn(saving && "opacity-60")}>
        <div className="mb-3 rounded-md border border-line p-2.5 text-[13px]" aria-live="polite">
          <div className="mb-1 text-muted-foreground">{t("contrast")}</div>
          {rows.map(([n, a, b, goal]) => { const lc = Math.round(apca(a, b)); return <div key={n} className="flex justify-between"><span>{n}</span><span dir="ltr" className={lc >= goal ? "text-ok" : "text-danger"}>Lc {lc} / {t("target")} {goal}</span></div>; })}
        </div>
        {themeLocked
          ? <div className="mb-3 flex items-center justify-between gap-3"><b className="text-[13px]">{t("preset")}</b>{byOwner}</div>
          : <div className="mb-3 grid gap-1.5"><b className="text-[13px]">{t("preset")}</b>
              <div className="flex flex-wrap gap-1.5">{themes.map((th) => { const name = th.id.replace(/^@nuah\/theme-/, ""); return <span key={th.id}><ToggleChip isSelected={theme === name} onChange={() => { setTheme(name); reset(); }}>{th.name ?? name}</ToggleChip></span>; })}</div></div>}
        <div className="mb-3 grid gap-1.5"><b className="text-[13px]">{t("mode")}</b>
          <Segmented label={t("mode")} value={scheme} onChange={(x) => setScheme(x as "auto" | "light" | "dark")} options={[{ value: "auto", label: t("modeAuto") }, { value: "light", label: t("modeLight") }, { value: "dark", label: t("modeDark") }]} className="justify-self-start" /></div>
        <div className="mb-3 text-[13px]"><DeviceSchemeChoice /></div>
        <Checkbox className="mb-3 text-[13px]" isSelected={advanced} onChange={setAdvanced}>{t("advanced")}</Checkbox>
        <div className="max-h-[52vh] overflow-auto">
          {schema.groups.map((g) => {
            const group = items.filter((i) => i.group === g.id && (advanced || i.basic));
            if (!group.length) return null;
            return (
              <section key={g.id} className="mb-3">
                <div className="mb-1 flex items-center justify-between gap-3"><h3 className="m-0 text-[13px] font-semibold uppercase tracking-wide text-muted-foreground">{inLang(g.label, lang)}</h3>{group.some((i) => i.locked) && byOwner}</div>
                {group.filter((i) => !i.locked).map((it) => { const k = it.per_scheme ? sc + ":" + it.key : it.key; return <div key={it.key} className={cn("flex items-center justify-between gap-3 py-1.5", draft[k] !== undefined && "font-semibold")}><span>{inLang(it.label, lang)}</span>{control(it)}</div>; })}
              </section>
            );
          })}
          {settings.length > 0 && (
            <section className="mb-3">
              <h3 className="m-0 mb-1 text-[13px] font-semibold uppercase tracking-wide text-muted-foreground">{t("lookSettings")}</h3>
              {settings.map((it) => <div key={it.key} className="flex items-center justify-between gap-3 py-1.5"><span>{inLang(it.label, lang)}</span><SettingControl item={it} value={current(it)} onChange={(x) => setPicked((all) => ({ ...all, [it.key]: x }))} /></div>)}
            </section>
          )}
        </div>
        {byHand !== null && <TextArea className="mt-3" rows={6} dir="ltr" isReadOnly showLabel value={byHand} label={t("lookByHand")} />}
        {pasting && <PasteLook onUse={use} onCancel={closePaste} compare={compare} />}
      </div>
      {problem && <p role="alert" className="m-0 mt-3 text-[13px] text-danger">{why(problem)}</p>}
      <div className="mt-4 flex flex-wrap justify-end gap-2"><Button kind="ghost" isDisabled={saving} onPress={reset}>{t("resetLook")}</Button><Button kind="ghost" onPress={() => void exportLook()}>{t("exportLook")}</Button><Button ref={pasteButton} kind="ghost" isDisabled={saving} aria-expanded={pasting} onPress={() => setPasting(!pasting)}>{t("importLook")}</Button><span className="grow" /><Button onPress={onClose}>{t("cancel")}</Button><Button kind="primary" isPending={saving} onPress={() => void save()}>{t("saveLook")}</Button></div>
    </Window>
  );
}
