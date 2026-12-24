import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { FACE } from "../../api/face";
import { useMaybeRead } from "../../api/hooks";
import { link } from "../../api/link";
import { useDescribe, useHasOp } from "../../api/session";
import type { FeaturesListOutput } from "../../api/contract";
import { inLang, useI18n, type Label } from "../../i18n/i18n";
import { Button } from "../../ui/Button";
import { Checkbox, Switch } from "../../ui/Check";
import { Disclosure } from "../../ui/Disclosure";
import { NumberField, TextField } from "../../ui/Field";
import { Select } from "../../ui/Select";
import { notify } from "../../ui/Toast";
import { startAgain } from "./startAgain";
import { Window } from "./Dialog";

type Feature = FeaturesListOutput["features"][number];
/** Readable names for the values a setting may take (`x-choices`). */
type Names = Record<string, Label>;
interface Prop { type?: string | string[]; enum?: string[]; items?: { enum?: string[]; "x-choices"?: Names }; "x-choices"?: Names; title?: string; description?: string; minimum?: number; maximum?: number; default?: unknown; "x-secret"?: boolean }
interface Schema { properties?: Record<string, Prop> }
const isMarker = (v: unknown) => !!v && typeof v === "object" && (v as { $secret?: boolean }).$secret === true;
interface PersonSetting { plugin: string; unused_by: string[]; schema: { "x-label": Label } }
interface Looks { items: { group?: string; label: Label; used?: boolean; lockable?: boolean }[] }
interface Asked { id: string; needs: string[]; may: string[] }
const errorOf = (e: unknown) => e as { reason?: string | null; message?: string; params?: { plugins?: Asked[] } | null };

/** One permission in a person's words. `call:@madar/tasks:tasks.list` is what the Core checks; the name of the plugin is what people know. */
function Permission({ grant, names }: { grant: string; names: Map<string, string> }) {
  const { t } = useI18n();
  const parts = /^(call|event|hook:\w+):(@[^:]+):([^:]+)/.exec(grant);
  if (!parts) return <>{t("featuresAskOther", { what: grant })}</>;
  const [, kind, plugin, what] = parts;
  const words = { plugin: names.get(plugin!) ?? plugin!, what: what! };
  return <>{kind === "call" ? t("featuresAskCall", words) : kind === "event" ? t("featuresAskEvent", words) : t("featuresAskHook", words)}</>;
}

/** A question about a switch, at the top of a list that is longer than the screen: it takes the focus, which also brings it into view, and gives it back. */
function Question({ label, children }: { label: string; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const from = document.activeElement;
    box.current?.focus();
    return () => { if (from instanceof HTMLElement && from.isConnected) from.focus(); };
  }, []);
  return <div ref={box} tabIndex={-1} role="alert" aria-label={label} className="mb-3 rounded-md border border-line p-3">{children}</div>;
}

/** The look options as this app has them; nothing while they are being read, or with the plugin off. */
const useLooks = () => useMaybeRead("appearance.schema", { face: FACE }, useHasOp("appearance.schema")).data as Looks | undefined;

/** The parts of the look that hold something here: an option this app draws and a lock can hold. The theme is no group of options. */
function useLockable(): Set<string> | undefined {
  const looks = useLooks();
  return looks && new Set(["theme", ...looks.items.filter((i) => i.used !== false && i.lockable !== false).flatMap((i) => i.group ?? [])]);
}

/** By plugin, the names of the options it offers that this app does nothing with: each person's settings, and the parts of the look. */
function useUnused(): Map<string, string[]> {
  const { lang } = useI18n();
  const settings = (useDescribe() as { person_settings?: PersonSetting[] }).person_settings ?? [];
  const looks = useLooks();
  const by = new Map<string, string[]>();
  const add = (plugin: string, label: Label) => by.set(plugin, [...(by.get(plugin) ?? []), inLang(label, lang)]);
  for (const s of settings) if (s.unused_by.includes(FACE)) add(s.plugin, s.schema["x-label"]);
  for (const i of looks?.items ?? []) if (i.used === false) add("@nuah/appearance", i.label);
  return by;
}

function Unused({ names }: { names?: string[] }) {
  const { t, lang } = useI18n();
  if (!names) return null;
  return <p className="m-0 mt-2 text-[12px] text-muted-foreground">{t("notUsedHere")}: {names.join(lang === "ar" ? "، " : ", ")}</p>;
}

/** What the Owner may switch (ADR 0080). The Core says which plugins are features; this page only shows what it was told. */
export function Features({ onClose }: { onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const unused = useUnused();
  const lockable = useLockable();
  const list = useQuery({ queryKey: ["features.list"], queryFn: () => link.call("features.list", {}), staleTime: 0 });
  const [pending, setPending] = useState(false);
  const [restart, setRestart] = useState(false);
  const [confirm, setConfirm] = useState<{ id: string; message: string } | null>(null);
  const [asks, setAsks] = useState<{ id: string; plugins: Asked[] } | null>(null);
  const [extra, setExtra] = useState<string[]>([]);
  const [error, setError] = useState("");

  const run = async (act: () => Promise<unknown>, id = "") => {
    setError("");
    setPending(true);
    try {
      await act();
      setRestart(true);
      await qc.invalidateQueries({ queryKey: ["features.list"] });
      return true;
    } catch (e) {
      const x = errorOf(e);
      // others need it: the Core named them and saved nothing; the Owner decides whether to switch those off too
      if (x.reason === "features.needed_by") setConfirm({ id, message: x.message ?? "" });
      // it asks for permissions it does not have: nothing was saved, and only what the Owner agrees to here is given
      else if (x.reason === "features.asks" && x.params?.plugins) { setExtra([]); setAsks({ id, plugins: x.params.plugins }); }
      else setError(x.message ?? String(e));
      return false;
    } finally {
      setPending(false);
    }
  };
  const toggle = (f: Feature, on: boolean) => void run(() => (on ? link.call("features.enable", { id: f.id }) : link.call("features.disable", { id: f.id })), f.id);
  const apply = async () => {
    setPending(true);
    try {
      if (await startAgain()) return;
    } catch (e) {
      setPending(false);
      return setError(errorOf(e).message ?? String(e));
    }
    setPending(false);
    setError(t("featuresNotBack"));
  };

  const data = list.data;
  const shown = (data?.features ?? []).filter((f) => f.kind !== "theme");
  // what came with a newer version of the product and was never switched either way (features the Owner may turn on now; platform plugins wait for the operator)
  const fresh = shown.filter((f) => f.new && !f.enabled);
  const freshPlatform = (data?.platform ?? []).filter((p) => p.new && !p.enabled);
  const turnOnNew = () => void (async () => { for (const f of fresh) if (!(await run(() => link.call("features.enable", { id: f.id }), f.id))) return; })();
  const names = new Map([...(data?.features ?? []), ...(data?.platform ?? [])].map((p) => [p.id, p.name || p.id]));
  const agree = () => {
    const a = asks!;
    setAsks(null);
    const accept = Object.fromEntries(a.plugins.map((p) => [p.id, [...p.needs, ...p.may.filter((g) => extra.includes(`${p.id} ${g}`))]]));
    void run(() => link.call("features.enable", { id: a.id, accept }), a.id);
  };
  return (
    <Window title={t("features")} onClose={onClose} wide>
      <p className="m-0 mb-3 text-muted-foreground">{t("featuresIntro")}</p>
      {list.error && <p role="alert" className="text-danger">{errorOf(list.error).message}</p>}
      {error && <p role="alert" className="text-danger">{error}</p>}
      {confirm && (
        <Question label={t("featuresNeededBy")}>
          <p className="m-0 mb-2">{confirm.message}</p>
          <div className="flex gap-2">
            <Button kind="primary" onPress={() => { const c = confirm; setConfirm(null); void run(() => link.call("features.disable", { id: c.id, cascade: true })); }}>{t("featuresSwitchAllOff")}</Button>
            <Button onPress={() => setConfirm(null)}>{t("cancel")}</Button>
          </div>
        </Question>
      )}
      {asks && (
        <Question label={t("featuresAsks")}>
          {asks.plugins.map((p) => (
            <div key={p.id} className="mb-3">
              <p className="m-0 mb-1 font-medium">{t("featuresAsksFor", { name: names.get(p.id) ?? p.id })}</p>
              <ul className="m-0 ps-5">{p.needs.map((g) => <li key={g} title={g}><Permission grant={g} names={names} /></li>)}</ul>
              {p.may.length > 0 && (
                <fieldset className="m-0 mt-2 grid gap-1 border-0 p-0">
                  <legend className="mb-1 text-muted-foreground">{t("featuresAsksMay")}</legend>
                  {p.may.map((g) => {
                    const key = `${p.id} ${g}`;
                    return <Checkbox key={g} isSelected={extra.includes(key)} onChange={(on) => setExtra((x) => (on ? [...x, key] : x.filter((k) => k !== key)))}><Permission grant={g} names={names} /></Checkbox>;
                  })}
                </fieldset>
              )}
            </div>
          ))}
          <div className="flex gap-2">
            <Button kind="primary" onPress={agree}>{t("featuresAllow")}</Button>
            <Button onPress={() => setAsks(null)}>{t("cancel")}</Button>
          </div>
        </Question>
      )}
      {restart && (
        <div role="status" className="mb-3 flex items-center justify-between gap-3 rounded-md border border-line bg-soft p-3">
          <span>{t("featuresSaved")}</span>
          <Button kind="primary" onPress={() => void apply()} isPending={pending}>{t("featuresApply")}</Button>
        </div>
      )}
      {(fresh.length > 0 || freshPlatform.length > 0) && (
        <div role="status" className="mb-3 grid gap-2 rounded-md border border-line bg-soft p-3">
          <b>{t("featuresNewTitle")}</b>
          {fresh.length > 0 && <>
            <span className="text-muted-foreground">{fresh.map((f) => f.name || f.id).join(" · ")}</span>
            <div><Button kind="primary" size="sm" onPress={turnOnNew} isPending={pending}>{t("featuresTurnOnNew")}</Button></div>
          </>}
          {freshPlatform.length > 0 && <span className="text-[12px] text-muted-foreground">{t("featuresNewPlatform", { names: freshPlatform.map((p) => p.name || p.id).join(", ") })}</span>}
        </div>
      )}
      {shown.map((f) => <FeatureCard key={f.id} f={f} unused={unused.get(f.id)} lockable={f.id === "@nuah/appearance" ? lockable : undefined} busy={pending} onToggle={(on) => toggle(f, on)} onSave={(settings) => void run(async () => { await link.call("features.configure", { id: f.id, settings }); notify(t("saved")); })} />)}
      {data && data.platform.length > 0 && (
        <Disclosure title={t("featuresPlatform")} className="mt-4">
          <p className="m-0 mb-2 text-muted-foreground">{t("featuresPlatformNote")}</p>
          <ul className="m-0 list-none p-0">
            {data.platform.map((p) => (
              <li key={p.id} className="flex flex-wrap items-baseline justify-between gap-2 border-t border-line py-1.5">
                <span><b>{p.name || p.id}</b> <span className="text-muted-foreground">{p.enabled ? t("featuresOn") : t("featuresOff")}</span></span>
                <span className="text-[12px] text-muted-foreground">{p.reasons.join("; ")}</span>
                <div className="w-full"><Unused names={unused.get(p.id)} /></div>
              </li>
            ))}
          </ul>
        </Disclosure>
      )}
    </Window>
  );
}

function FeatureCard({ f, unused, lockable, busy, onToggle, onSave }: { f: Feature; unused?: string[]; lockable?: Set<string>; busy: boolean; onToggle: (on: boolean) => void; onSave: (settings: Record<string, unknown>) => void }) {
  const { t, lang } = useI18n();
  const named = (names: Names | undefined, value: string) => (names?.[value] ? inLang(names[value], lang) : value);
  const props = Object.entries(((f.settings_schema ?? {}) as Schema).properties ?? {});
  const stored = (f.settings ?? {}) as Record<string, unknown>;
  const [values, setValues] = useState<Record<string, unknown>>(() => ({ ...stored }));
  const [dirty, setDirty] = useState(false);
  const set = (k: string, v: unknown) => { setValues((x) => ({ ...x, [k]: v })); setDirty(true); };
  return (
    <section className="mb-3 rounded-md border border-line p-3">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <h2 className="m-0 text-[15px] font-semibold">{f.name || f.id}{f.new && !f.enabled && <span className="ms-2 rounded-chip bg-brand px-1.5 text-[11px] font-medium text-brand-foreground">{t("featuresNewBadge")}</span>}</h2>
          {f.description && <p className="m-0 mt-0.5 text-muted-foreground">{f.description}</p>}
          {f.needs.length > 0 && <p className="m-0 mt-0.5 text-[12px] text-muted-foreground">{t("featuresNeeds")}: {f.needs.join(", ")}</p>}
        </div>
        <Switch aria-label={f.name || f.id} isSelected={f.enabled} isDisabled={busy} onChange={onToggle} />
      </div>
      {f.enabled && props.length > 0 && (
        <div className="mt-3 grid gap-2">
          {props.map(([k, p]) => {
            const label = p.title ?? k;
            const v = values[k];
            const types = Array.isArray(p.type) ? p.type : p.type ? [p.type] : [];
            if (types.includes("array") && p.items?.enum) {
              const chosen = Array.isArray(v) ? (v as string[]) : [];
              // a box that would lock nothing here is left out, but one that is ticked can still be unticked
              const saved = (stored[k] ?? []) as string[];
              const offered = k === "locked" && lockable ? p.items.enum.filter((e) => lockable.has(e) || chosen.includes(e) || saved.includes(e)) : p.items.enum;
              return (
                <fieldset key={k} className="m-0 grid gap-1 border-0 p-0">
                  <legend className="mb-1 font-medium">{label}</legend>
                  {p.description && <span className="text-[12px] text-muted-foreground">{p.description}</span>}
                  {offered.map((e) => <Checkbox key={e} isSelected={chosen.includes(e)} onChange={(on) => set(k, on ? [...chosen, e] : chosen.filter((x) => x !== e))}>{named(p.items?.["x-choices"] ?? p["x-choices"], e)}</Checkbox>)}
                </fieldset>
              );
            }
            if (p.enum) return <Select key={k} label={label} value={String(v ?? p.default ?? p.enum[0])} onChange={(x) => set(k, x)} options={p.enum.map((e) => ({ value: e, label: named(p["x-choices"], e) }))} />;
            if (types.includes("boolean")) return <Checkbox key={k} isSelected={!!(v ?? p.default)} onChange={(x) => set(k, x)}>{label}</Checkbox>;
            if (types.includes("integer") || types.includes("number")) return <NumberField key={k} showLabel label={label} minValue={p.minimum} maxValue={p.maximum} defaultValue={Number(v ?? p.default ?? 0)} onChange={(x) => { if (Number.isFinite(x)) set(k, x); }} className="w-32" />;
            if (p["x-secret"]) return <TextField key={k} showLabel label={label} description={isMarker(v) ? t("featuresSecretSet") : p.description} type="password" defaultValue="" onChange={(x) => set(k, x === "" && isMarker(stored[k]) ? stored[k] : x)} />;
            return <TextField key={k} showLabel label={label} description={p.description} defaultValue={String(v ?? "")} onChange={(x) => set(k, x)} />;
          })}
          <div><Button isDisabled={!dirty || busy} onPress={() => { setDirty(false); onSave(values); }}>{t("save")}</Button></div>
        </div>
      )}
      <Unused names={unused} />
    </section>
  );
}
