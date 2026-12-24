import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { FACE } from "../../api/face";
import { link } from "../../api/link";
import { useRead } from "../../api/hooks";
import { themesOf, useDescribe, useHasOp, usePrefs } from "../../api/session";
import { inLang, useI18n, type Label } from "../../i18n/i18n";
import { Button } from "../../ui/Button";
import { useUnavailableEmojiSets } from "../../ui/emoji";
import { Checkbox } from "../../ui/Check";
import { ColorField } from "../../ui/ColorField";
import { NumberField, TextField } from "../../ui/Field";
import { Select } from "../../ui/Select";
import { About } from "./About";
import { ApiKeys } from "./ApiKeys";
import { Window } from "./Dialog";

interface Item { key: string; group?: string; type: string; label: Label; default?: unknown; choices?: { value: string; label: Label }[]; min?: number; max?: number; max_length?: number; locked?: boolean; used?: boolean }
/** The groups this page has a heading for; a plugin's other groups are listed under Other. */
const GROUPS = ["appearance", "account", "behaviour", "other"];
const groupOf = (i: Item) => (i.group && GROUPS.includes(i.group) ? i.group : "other");

/** Preferences, built from the schema the plugins declare. Each change is saved at once. */
export function Settings({ onClose, onAppearance, onFeatures }: { onClose: () => void; onAppearance: () => void; onFeatures: () => void }) {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const prefs = usePrefs() as Record<string, unknown>;
  const describe = useDescribe();
  // what this app would do nothing with is not shown; the Features page names it
  const items = (useRead("prefs.schema", { face: FACE }).data as { items: Item[] }).items.filter((i) => i.used !== false);
  const themes = themesOf(describe);
  const noFont = useUnavailableEmojiSets();
  const canManageFeatures = useHasOp("features.list");
  const [failed, setFailed] = useState<{ key: string; message: string } | null>(null);
  // a text or number field holds what was typed: a new one, after a save that failed, shows what is still saved
  const [resets, setResets] = useState<Record<string, number>>({});
  const save = async (key: string, value: unknown) => {
    setFailed(null);
    try {
      const out = await link.call("prefs.set", { [key]: value } as never);
      qc.setQueryData(["prefs.get", {}], out);
    } catch (e) {
      setFailed({ key, message: (e as Error).message });
      setResets((r) => ({ ...r, [key]: (r[key] ?? 0) + 1 }));
    }
  };
  const groups = [...new Set(items.map(groupOf))].sort((a, b) => Number(a === "other") - Number(b === "other"));
  const label = (it: Item) => inLang(it.label, lang);
  return (
    <Window title={t("settings")} onClose={onClose} wide>
      {canManageFeatures && <section className="mb-4 flex items-center justify-between gap-3 rounded-md border border-line p-3"><span>{t("featuresIntro").split(".")[0]}.</span><Button onPress={onFeatures}>{t("featuresBtn")}</Button></section>}
      {groups.map((g) => (
        <section key={g} className="mb-4 rounded-md border border-line p-3">
          <h2 className="m-0 mb-2 text-[13px] font-semibold uppercase tracking-wide text-muted-foreground">{t(("g_" + g) as "g_other")}</h2>
          {items.filter((i) => groupOf(i) === g).map((it) => {
            const v = prefs[it.key] ?? it.default;
            let ctl;
            const opts = (it.choices ?? []).map((c) => ({ value: c.value, label: inLang(c.label, lang) + (it.key === "emoji.set" && noFont.has(c.value) ? " · " + t("notOnDevice") : ""), disabled: it.key === "emoji.set" && noFont.has(c.value) }));
            if (it.locked) ctl = <span className="text-[13px] text-muted-foreground">{t("setByOwner")}</span>;
            else if (it.key === "theme") ctl = <Select label={label(it)} value={String(v)} onChange={(x) => void save(it.key, x)} options={themes.map((th) => { const val = th.id.replace(/^@nuah\/theme-/, ""); return { value: val, label: th.name ?? val }; })} />;
            else if (it.type === "boolean") ctl = <Checkbox aria-label={label(it)} isSelected={!!v} onChange={(x) => void save(it.key, x)} />;
            else if (it.type === "integer") ctl = <NumberField label={label(it)} minValue={it.min} maxValue={it.max} defaultValue={Number(v)} onCommit={(x) => { if (Number.isFinite(x) && x !== v) void save(it.key, x); }} className="w-24" />;
            else if (it.type === "choice") ctl = <Select label={label(it)} value={String(v)} onChange={(x) => void save(it.key, x)} options={opts} />;
            else if (it.type === "color") ctl = <ColorField label={label(it)} value={String(v || "#0b7a70")} onChange={(x) => void save(it.key, x)} />;
            else ctl = <TextField label={label(it)} maxLength={it.max_length} defaultValue={String(v ?? "")} onBlur={(e) => { const typed = (e.target as HTMLInputElement).value; if (typed !== String(v ?? "")) void save(it.key, typed); }} />;
            return (
              <div key={it.key}>
                <div key={resets[it.key] ?? 0} className="flex items-center justify-between gap-3 py-1.5"><span>{label(it)}</span>{ctl}</div>
                {failed?.key === it.key && <p role="alert" className="m-0 text-end text-[13px] text-danger">{failed.message}</p>}
              </div>
            );
          })}
          {g === "appearance" && describe.operations["appearance.schema"] && <div className="flex items-center justify-between gap-3 py-1.5"><label>{t("customize")}</label><Button onPress={onAppearance}>{t("customizeBtn")}</Button></div>}
        </section>
      ))}
      <ApiKeys />
      <About />
    </Window>
  );
}
