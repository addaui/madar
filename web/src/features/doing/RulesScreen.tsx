import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { invalidate, useRead } from "../../api/hooks";
import { link } from "../../api/link";
import type { Ops } from "../../api/contract";
import { useI18n, type Key } from "../../i18n/i18n";
import { Button, IconButton } from "../../ui/Button";
import { TextField } from "../../ui/Field";
import { Select } from "../../ui/Select";
import { useDateFormat } from "../../lib/format";
import { asked, called, Card, complete, DoThis, Form, iconOf, Screen, Step, useActions, useOffered, type Words } from "./parts";

type Rule = Ops["triggers.list"]["output"]["rules"][number];
type Condition = Rule["only"][number];
const saved = (r: Rule) => ({ id: r.id, name: r.name, event: r.event, only: r.only, action: r.action, input: r.input });
const HOW = ["contains", "is", "is_not"] as const;

/** Things done for you when something happens. */
export function RulesScreen() {
  const { t } = useI18n();
  const f = useDateFormat();
  const name = useOffered();
  const actions = useActions();
  const { events } = useRead("triggers.events").data;
  const { rules } = useRead("triggers.list").data;
  const [open, setOpen] = useState<Rule | "new" | null>(null);
  return (
    <>
      <Screen title={t("rules")} intro={t("rulesIntro")} addLabel={t("addRule")} onAdd={() => setOpen("new")} count={rules.length} empty={{ icon: "repeat", title: t("noRules"), hint: t("noRulesHint") }}>
        {rules.map((r) => {
          const e = events.find((x) => x.id === r.event), a = actions.find((x) => x.id === r.action);
          const only = r.only.map((c) => `${name("field_" + c.field, e?.fields?.find((x) => x.name === c.field)?.title ?? c.field)} ${t(("cond_" + c.is) as Key)} “${c.value}”`);
          return (
            <Card key={r.id} id={r.id} name={r.name.replace(/\{(\w+)\}/g, (all, w: string) => { const x = e?.fields?.find((y) => y.name === w); return x ? `[${name("field_" + w, x.title)}]` : all; })} icon={iconOf(actions, r.action)} state={r.state}
              line={[e ? name(e.id, e.title) : t("eventGone"), ...only, a ? name(a.id, a.title) : t("actionGone")].join(". ")}
              note={r.last ? t("lastTime", { at: f.time(r.last) }) : undefined}
              onSwitch={(on) => link.call("triggers.save", { ...saved(r), enabled: on } as never)} onEdit={() => setOpen(r)} onDelete={() => link.call("triggers.delete", { id: r.id })} />
          );
        })}
      </Screen>
      {open && <RuleForm rule={open === "new" ? null : open} onClose={() => setOpen(null)} />}
    </>
  );
}

function RuleForm({ rule, onClose }: { rule: Rule | null; onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const name = useOffered();
  const actions = useActions();
  const { events } = useRead("triggers.events").data;
  const [event, setEvent] = useState(rule?.event ?? events[0]?.id ?? "");
  const [only, setOnly] = useState<Condition[]>(rule?.only ?? []);
  const [action, setAction] = useState(rule?.action ?? actions[0]?.id ?? "");
  const [words, setWords] = useState<Words>((rule?.input ?? {}) as Words);
  const picked = actions.find((a) => a.id === action);
  const fields = events.find((e) => e.id === event)?.fields ?? [];
  const change = (n: number, c: Partial<Condition>) => setOnly(only.map((x, i) => (i === n ? { ...x, ...c } : x)));
  const pickEvent = (id: string) => {
    setEvent(id);
    // a word the other event does not bring cannot be asked about
    const has = events.find((e) => e.id === id)?.fields ?? [];
    setOnly(only.filter((c) => has.some((f) => f.name === c.field)));
  };
  const save = async () => {
    const input = asked(picked, words);
    await link.call("triggers.save", { ...(rule ? { id: rule.id } : {}), name: called(picked!, input, name(picked!.id, picked!.title)), event, only: only.map((c) => ({ ...c, value: c.value.trim() })), action, input, enabled: rule?.state !== "off" } as never);
    await invalidate(qc, ["triggers."]);
  };
  return (
    <Form title={t(rule ? "changeRule" : "addRule")} saveLabel={t("saveRule")} ready={fields.length > 0 && complete(picked, words) && only.every((c) => c.value.trim())} onSave={save} onClose={onClose}>
      <Step title={t("whenThis")}>
        <Select label={t("whenThis")} value={event} onChange={pickEvent} options={events.map((e) => ({ value: e.id, label: name(e.id, e.title) }))} />
      </Step>
      <Step title={t("onlyIf")} hint={t("canSkip")}>
        {only.map((c, n) => (
          <div key={n} className="flex items-start gap-2">
            <Select label={t("onlyIfWhat")} className="min-w-0 flex-1" value={c.field} onChange={(field) => change(n, { field })} options={fields.map((f) => ({ value: f.name, label: name("field_" + f.name, f.title) }))} />
            <Select label={t("onlyIfHow")} className="min-w-0 flex-1" value={c.is} onChange={(is) => change(n, { is: is as Condition["is"] })} options={HOW.map((h) => ({ value: h, label: t(`cond_${h}`) }))} />
            <TextField label={t("onlyIfWord")} className="min-w-0 flex-1" value={c.value} onChange={(value) => change(n, { value })} maxLength={200} placeholder={t("onlyIfExample")} />
            <IconButton icon="close" label={t("remove")} onPress={() => setOnly(only.filter((_, i) => i !== n))} />
          </div>
        ))}
        {only.length < 5 && fields[0] && <span><Button size="sm" icon="plus" onPress={() => setOnly([...only, { field: fields[0]!.name, is: "contains", value: "" }])}>{t("addCondition")}</Button></span>}
      </Step>
      <DoThis actions={actions} action={action} words={words} onAction={setAction} onWords={setWords} insert={fields} />
    </Form>
  );
}
