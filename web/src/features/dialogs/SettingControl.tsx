import { useState } from "react";
import { inLang, useI18n, type Label } from "../../i18n/i18n";
import { Checkbox } from "../../ui/Check";
import { ColorField } from "../../ui/ColorField";
import { NumberField, TextField } from "../../ui/Field";
import { Select } from "../../ui/Select";

/** One item of `prefs.schema`. */
export interface Setting { key: string; plugin?: string; about?: string; group?: string; type: string; label: Label; default?: unknown; choices?: { value: string; label: Label; disabled?: boolean }[]; min?: number; max?: number; max_length?: number; locked?: boolean; used?: boolean }

/** The control of a setting, drawn by its type. `onChange` gets a finished value; what the owner set has no control. */
export function SettingControl({ item, value, onChange }: { item: Setting; value: unknown; onChange: (value: unknown) => void }) {
  const { t, lang } = useI18n();
  // what is being typed in a field, until the field is left
  const [typed, setTyped] = useState<string | number>();
  const label = inLang(item.label, lang);
  const finish = (next: string | number | undefined) => { setTyped(undefined); if (next !== undefined && next !== value) onChange(next); };
  if (item.locked) return <span className="text-[13px] text-muted-foreground">{t("setByOwner")}</span>;
  if (item.type === "boolean") return <Checkbox aria-label={label} isSelected={!!value} onChange={onChange} />;
  if (item.type === "integer") {
    const n = typed ?? value;
    return <NumberField label={label} minValue={item.min} maxValue={item.max} value={Number.isNaN(n) ? null : Number(n)} onChange={setTyped} onCommit={(x) => finish(Number.isFinite(x) ? x : undefined)} className="w-24" />;
  }
  if (item.type === "choice") return <Select label={label} value={String(value)} onChange={onChange} options={(item.choices ?? []).map((c) => ({ value: c.value, label: inLang(c.label, lang), disabled: c.disabled }))} />;
  if (item.type === "color") return <ColorField label={label} value={String(value || "#0b7a70")} onChange={onChange} />;
  return <TextField label={label} maxLength={item.max_length} value={String(typed ?? value ?? "")} onChange={setTyped} onBlur={() => { if (typed !== undefined) finish(typed); }} />;
}
