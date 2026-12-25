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
import { asked, called, Card, complete, DoThis, Form, goesOn, iconOf, Screen, Step, useActions, useLater, useOffered, type Words } from "./parts";

type Rule = Ops["triggers.list"]["output"]["rules"][number];
type Condition = Rule["only"][number];
const saved = (r: Rule) => ({ id: r.id, name: r.name, event: r.event, only: r.only, action: r.action, input: r.input });
const HOW: Condition["is"][] = ["contains", "is", "is_not"];
const NUMERIC: Condition["is"][] = ["at_least", "at_most"];
/** A condition of a newer server is shown and kept as it is. */
const known = (is: Condition["is"]) => HOW.includes(is) || NUMERIC.includes(is);
/** The words of an event that are numbers. The server does not say which, so they are named here. */
const NUMBERS = new Set(["budgets.reached.percent", "budgets.reached.amount"]);
/** A number as the server reads it, also when typed in Arabic digits. */
const latin = (s: string) => s.trim().replace(/[٠-٩۰-۹]/g, (d) => String(d.charCodeAt(0) & 0xf)).replace("٫", ".");
const isNumber = (s: string) => /^[+-]?(\d+(\.\d*)?|\.\d+)(e[+-]?\d+)?$/i.test(latin(s));
const filled = (c: Condition) => !known(c.is) || (NUMERIC.includes(c.is) ? isNumber(c.value) : !!c.value.trim());
const sentAs = (c: Condition) => (known(c.is) ? { ...c, value: NUMERIC.includes(c.is) ? latin(c.value) : c.value.trim() } : c);

/** Things done for you when something happens. */
export function RulesScreen() {
  const { t } = useI18n();
  const f = useDateFormat();
  const name = useOffered();
  const later = useLater();
  const actions = useActions();
  const { events } = useRead("triggers.events").data;
  const { rules } = useRead("triggers.list").data;
  const [open, setOpen] = useState<Rule | "new" | null>(null);
  return (
    <>
      <Screen title={t("rules")} intro={t("rulesIntro")} addLabel={t("addRule")} onAdd={() => setOpen("new")} count={rules.length} empty={{ icon: "repeat", title: t("noRules"), hint: t("noRulesHint") }}>
        {rules.map((r) => {
          const e = events.find((x) => x.id === r.event), a = actions.find((x) => x.id === r.action);
          const only = r.only.map((c) => `${name("field_" + c.field, e?.fields?.find((x) => x.name === c.field)?.title ?? c.field)} ${known(c.is) ? t(("cond_" + c.is) as Key) : c.is} “${c.value}”`);
          return (
            <Card key={r.id} id={r.id} later={later(r.state === "on" || !a ? r.later ?? [] : goesOn(a), a)} name={r.name.replace(/\{(\w+)\}/g, (all, w: string) => { const x = e?.fields?.find((y) => y.name === w); return x ? `[${name("field_" + w, x.title)}]` : all; })} icon={iconOf(actions, r.action)} state={r.state}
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
  const later = useLater();
  const actions = useActions();
  const { events } = useRead("triggers.events").data;
  const [event, setEvent] = useState(rule?.event ?? events[0]?.id ?? "");
  const [only, setOnly] = useState<Condition[]>(rule?.only ?? []);
  const [action, setAction] = useState(rule?.action ?? actions[0]?.id ?? "");
  const [words, setWords] = useState<Words>((rule?.input ?? {}) as Words);
  const picked = actions.find((a) => a.id === action);
  const fields = events.find((e) => e.id === event)?.fields ?? [];
  const change = (n: number, c: Partial<Condition>) => setOnly(only.map((x, i) => (i === n ? { ...x, ...c } : x)));
  const isCount = (field: string, of = event) => NUMBERS.has(`${of}.${field}`);
  // "at least" is not asked of words
  const fitted = (c: Condition, of = event): Condition => (NUMERIC.includes(c.is) && !isCount(c.field, of) ? { ...c, is: "contains" } : c);
  const pickEvent = (id: string) => {
    setEvent(id);
    // a word the other event does not bring cannot be asked about
    const has = events.find((e) => e.id === id)?.fields ?? [];
    setOnly(only.filter((c) => has.some((f) => f.name === c.field)).map((c) => fitted(c, id)));
  };
  const save = async () => {
    const input = asked(picked, words);
    await link.call("triggers.save", { ...(rule ? { id: rule.id } : {}), name: called(picked!, input, name(picked!.id, picked!.title)), event, only: only.map(sentAs), action, input, enabled: rule?.state !== "off" } as never);
    await invalidate(qc, ["triggers."]);
  };
  return (
    <Form title={t(rule ? "changeRule" : "addRule")} saveLabel={t("saveRule")} later={later(goesOn(picked), picked)} ready={fields.length > 0 && complete(picked, words) && only.every(filled)} onSave={save} onClose={onClose}>
      <Step title={t("whenThis")}>
        <Select label={t("whenThis")} value={event} onChange={pickEvent} options={events.map((e) => ({ value: e.id, label: name(e.id, e.title) }))} />
      </Step>
      <Step title={t("onlyIf")} hint={t("canSkip")}>
        {only.map((c, n) => {
          const title = (f: string) => name("field_" + f, fields.find((x) => x.name === f)?.title ?? f);
          const count = NUMERIC.includes(c.is);
          // what the condition says already stays among the choices
          const how = isCount(c.field) || count ? [...HOW, ...NUMERIC] : HOW;
          return (
            <div key={n} className="flex items-start gap-2">
              {known(c.is) ? (
                <>
                  <Select label={t("onlyIfWhat")} className="min-w-0 flex-1" value={c.field} onChange={(field) => setOnly(only.map((x, i) => (i === n ? fitted({ ...x, field }) : x)))} options={fields.map((f) => ({ value: f.name, label: title(f.name) }))} />
                  <Select label={t("onlyIfHow")} className="min-w-0 flex-1" value={c.is} onChange={(is) => change(n, { is: is as Condition["is"] })} options={how.map((h) => ({ value: h, label: t(`cond_${h}`) }))} />
                  <TextField label={t(count ? "onlyIfNumber" : "onlyIfWord")} className="min-w-0 flex-1" value={c.value} onChange={(value) => change(n, { value })} maxLength={200} placeholder={count ? "100" : t("onlyIfExample")}
                    errorMessage={count && c.value.trim() && !isNumber(c.value) ? t("notNumber") : undefined} />
                </>
              ) : <span className="min-w-0 flex-1 self-center text-[13px] [overflow-wrap:anywhere]" dir="auto">{`${title(c.field)} ${c.is} “${c.value}”`}</span>}
              <IconButton icon="close" label={t("remove")} onPress={() => setOnly(only.filter((_, i) => i !== n))} />
            </div>
          );
        })}
        {only.length < 5 && fields[0] && <span><Button size="sm" icon="plus" onPress={() => setOnly([...only, { field: fields[0]!.name, is: "contains", value: "" }])}>{t("addCondition")}</Button></span>}
      </Step>
      <DoThis actions={actions} action={action} words={words} onAction={setAction} onWords={setWords} insert={fields} />
    </Form>
  );
}
