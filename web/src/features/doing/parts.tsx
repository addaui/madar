import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { invalidate, useRead } from "../../api/hooks";
import { link } from "../../api/link";
import type { Ops } from "../../api/contract";
import { translate, useI18n } from "../../i18n/i18n";
import { cn } from "../../lib/cn";
import { useDateFormat } from "../../lib/format";
import { Button } from "../../ui/Button";
import { Switch } from "../../ui/Check";
import { Disclosure } from "../../ui/Disclosure";
import { TextArea, TextField } from "../../ui/Field";
import { Icon } from "../../ui/Icon";
import { MenuButton, type MenuEntries } from "../../ui/Menu";
import { ModalFrame, ModalTitle } from "../../ui/Modal";
import { askConfirm, toast } from "../../ui/overlays";
import { Select } from "../../ui/Select";

export type Action = Ops["actions.list"]["output"]["actions"][number];
export type Words = Record<string, string>;
type Done = Ops["actions.history"]["output"]["done"][number];

const MONTHS = 6;
/** Work is done while nobody looks, and announced to nobody: an open screen looks again this often. */
const LOOK_MS = 10_000;

/** A name a plugin offers: Madar's own are in both languages, any other keeps the plugin's words. */
export function useOffered() {
  const { lang } = useI18n();
  return (id: string, title: string) => { const key = "do_" + id; const own = translate(lang, key); return own === key ? title : own; };
}

/** What an action's work goes on to do after it has started, in plain words: ours where we have them, else its owner's. */
export function useLater() {
  const { lang } = useI18n();
  return (operations: string[], action: Action | undefined) => operations.map((op) => {
    const own = translate(lang, "later_" + op);
    return own !== "later_" + op ? own : action?.later?.find((l) => l.operation === op)?.description || op;
  });
}
/** What a new yes to this action would cover. */
export const goesOn = (a: Action | undefined) => (a?.later ?? []).map((l) => l.operation);

export const why = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** One labelled part of a form: the question, then what answers it. */
export const Step = ({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) => (
  <fieldset className="m-0 grid min-w-0 gap-2 border-0 p-0">
    <legend className="mb-1.5 p-0 text-[13px] font-semibold">{title}{hint && <span className="ms-1.5 font-normal text-muted-foreground">{hint}</span>}</legend>
    {children}
  </fieldset>
);

/** "Do this": the one shared list, and the words the picked thing asks for. `insert` are words of what happened that may be put in. */
export function DoThis({ actions, action, words, onAction, onWords, insert = [] }: {
  actions: Action[]; action: string; words: Words; onAction: (id: string) => void; onWords: (w: Words) => void; insert?: { name: string; title: string }[];
}) {
  const { t } = useI18n();
  const name = useOffered();
  const picked = actions.find((a) => a.id === action);
  return (
    <Step title={t("doThis")}>
      <Select label={t("doThis")} value={action} onChange={onAction} options={actions.map((a) => ({ value: a.id, label: name(a.id, a.title) }))} />
      {picked?.fields?.map((f) => {
        const set = (v: string) => onWords({ ...words, [f.name]: v });
        const title = name("field_" + f.name, f.title);
        if (f.type === "choice" && f.choices) return <Choice key={f.name} title={title} from={f.choices} value={words[f.name] ?? ""} onChange={set} />;
        return <WordsField key={f.name} title={title} long={f.type === "long"} value={words[f.name] ?? ""} onChange={set} insert={insert} />;
      })}
    </Step>
  );
}

function Choice({ title, from, value, onChange }: { title: string; from: { operation: string; at: string; value: string; title: string }; value: string; onChange: (v: string) => void }) {
  const { t } = useI18n();
  const q = useQuery({ queryKey: [from.operation, {}], queryFn: () => link.call(from.operation as never, {} as never) as Promise<Record<string, Record<string, unknown>[]>> });
  const list = q.data?.[from.at] ?? [];
  const options = list.map((x) => ({ value: String(x[from.value]), label: String(x[from.title]) }));
  // one that is gone, or no longer theirs, is not shown as picked
  const known = options.some((o) => o.value === value) ? value : "";
  return (
    <div className="grid gap-1">
      <span className="text-[13px] text-muted-foreground" aria-hidden>{title}</span>
      <Select label={title} value={known} onChange={onChange} options={[{ value: "", label: t("pickOne"), disabled: true }, ...options]} />
    </div>
  );
}

function WordsField({ title, long, value, onChange, insert }: { title: string; long: boolean; value: string; onChange: (v: string) => void; insert: { name: string; title: string }[] }) {
  const { t } = useI18n();
  const name = useOffered();
  const box = useRef<HTMLDivElement>(null);
  const put = (word: string) => {
    const el = box.current?.querySelector<HTMLInputElement | HTMLTextAreaElement>("input, textarea");
    const [a, b] = [el?.selectionStart ?? value.length, el?.selectionEnd ?? value.length];
    onChange(value.slice(0, a) + `{${word}}` + value.slice(b));
    el?.focus();
  };
  const Field = long ? TextArea : TextField;
  return (
    <div ref={box} className="grid gap-1.5">
      <Field label={title} showLabel value={value} onChange={onChange} maxLength={500} />
      {insert.length > 0 && (
        <span className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">{t("putIn")}
          {insert.map((w) => <Button key={w.name} size="sm" onPress={() => put(w.name)}>{name("field_" + w.name, w.title)}</Button>)}
        </span>
      )}
    </div>
  );
}

/** Whether every word the action needs is there. */
export const complete = (a: Action | undefined, w: Words) => !!a && (a.fields ?? []).every((f) => !f.required || !!w[f.name]?.trim());
/** Only the words the picked action asks for. */
export const asked = (a: Action | undefined, w: Words): Words => Object.fromEntries((a?.fields ?? []).map((f) => [f.name, (w[f.name] ?? "").trim()] as const).filter(([, v]) => v));
/** What a schedule or rule is called: its own first words, or else what it does. */
export const called = (a: Action, w: Words, title: string) => ((a.fields ?? []).filter((f) => f.type !== "choice").map((f) => w[f.name]?.trim()).find(Boolean) ?? title).slice(0, 100);

export function Form({ title, ready, later, saveLabel, onSave, onClose, children }: { title: string; ready: boolean; /** What the work also does: read before the yes. */ later: string[]; saveLabel: string; onSave: () => Promise<unknown>; onClose: () => void; children: ReactNode }) {
  const { t, lang } = useI18n();
  const id = useId();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [until] = useState(() => { const d = new Date(); d.setMonth(d.getMonth() + MONTHS); return new Intl.DateTimeFormat(lang, { month: "long", year: "numeric" }).format(d); });
  const save = async () => {
    setBusy(true); setError("");
    try { await onSave(); toast(t("saved")); onClose(); } catch (e) { setError(why(e)); } finally { setBusy(false); }
  };
  return (
    <ModalFrame title={title} onClose={onClose} size="md">
      <form className="grid gap-5" onSubmit={(e) => { e.preventDefault(); if (ready && !busy) void save(); }}>
        <ModalTitle>{title}</ModalTitle>
        {children}
        {later.length > 0 && (
          <div className="grid gap-1 text-[13px]">
            <b id={`${id}-title`} className="font-semibold">{t("laterList")}</b>
            <ul id={id} aria-labelledby={`${id}-title`} className="m-0 ps-5 [overflow-wrap:anywhere]">{later.map((l, n) => <li key={n} dir="auto">{l}</li>)}</ul>
          </div>
        )}
        <p className="m-0 flex gap-2 rounded-md bg-soft p-2.5 text-[13px] text-muted-foreground"><Icon name="lock" className="mt-0.5 size-4 shrink-0" /><span>{t("actsAsYou", { until })}</span></p>
        {error && <p role="alert" className="m-0 text-[13px] text-danger">{error}</p>}
        <div className="flex justify-end gap-2"><Button onPress={onClose}>{t("cancel")}</Button><Button kind="primary" type="submit" aria-describedby={later.length ? id : undefined} isDisabled={!ready} isPending={busy}>{saveLabel}</Button></div>
      </form>
    </ModalFrame>
  );
}

/** The screen both share: what it is for, a button to make one, and the list, or how to begin. */
export function Screen({ title, intro, addLabel, onAdd, empty, count, children }: { title: string; intro: string; addLabel: string; onAdd: () => void; empty: { icon: string; title: string; hint: string }; count: number; children: ReactNode }) {
  const qc = useQueryClient();
  useEffect(() => { const look = setInterval(() => void invalidate(qc, ["schedule.list", "triggers.list"]), LOOK_MS); return () => clearInterval(look); }, [qc]);
  return (
    <div className="mx-auto max-w-[760px] px-1">
      <div className="mb-4 flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="min-w-0 grow"><h1 className="m-0 text-[28px] font-bold">{title}</h1><p className="m-0 mt-1 text-muted-foreground">{intro}</p></div>
        {count > 0 && <Button kind="primary" icon="plus" onPress={onAdd}>{addLabel}</Button>}
      </div>
      {count === 0
        ? <div className="grid place-items-center gap-1 py-14 text-center text-muted-foreground"><Icon name={empty.icon} className="mb-1 size-8" /><b className="text-text">{empty.title}</b><span className="mb-3 max-w-sm">{empty.hint}</span><Button kind="primary" icon="plus" onPress={onAdd}>{addLabel}</Button></div>
        : <ul className="m-0 grid list-none gap-3 p-0">{children}</ul>}
    </div>
  );
}

/** One schedule or rule: its words, when, whether it is on, and what it did. */
export function Card({ id, name, line, later, note, state, icon, onSwitch, onEdit, onDelete, onRun }: {
  id: string; name: string; line: string; later: string[]; note?: string; state: "on" | "off" | "ended"; icon: string; onSwitch: (on: boolean) => Promise<unknown>; onEdit: () => void; onDelete: () => Promise<unknown>; onRun?: () => Promise<unknown>;
}) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const [busy, setBusy] = useState(false);
  const said = useId();
  const described = later.length ? said : undefined;
  const run = async (what: () => Promise<unknown>) => {
    setBusy(true);
    try { await what(); } catch (e) { toast(why(e)); } finally { setBusy(false); await invalidate(qc, ["schedule.", "triggers.", "actions.history", "inbox."]); }
  };
  const entries: MenuEntries = [
    onRun ? { label: t("doItNow"), icon: "check", onclick: () => run(onRun) } : null,
    { label: t("change"), icon: "edit", onclick: onEdit },
    "-",
    { label: t("delete"), icon: "trash", onclick: async () => { if (await askConfirm(t("sure"), { action: t("delete") })) await run(onDelete); } },
  ];
  return (
    <li className="panel grid gap-2 p-3">
      <div className="flex items-start gap-3">
        <Icon name={icon} className="mt-0.5 size-5 shrink-0 text-muted-foreground" />
        <div className={cn("grid min-w-0 grow gap-0.5", state === "off" && "text-muted-foreground")}>
          <b className="font-semibold [overflow-wrap:anywhere]" dir="auto">{name}</b>
          <span className="text-[13px] text-muted-foreground [overflow-wrap:anywhere]">{line}</span>
          {later.length > 0 && <span id={said} className="text-[13px] [overflow-wrap:anywhere]" dir="auto">{t("laterCard", { list: later.join("; ") })}</span>}
          {note && <span className="text-[13px]">{note}</span>}
        </div>
        {state !== "ended" && <Switch aria-label={t("onOff", { name })} aria-describedby={described} isSelected={state === "on"} isDisabled={busy} onChange={(on) => void run(() => onSwitch(on))} />}
        <MenuButton label={t("moreFor", { name })} entries={entries} placement="bottom end" buttonProps={{ className: "inline-grid size-[var(--hit)] shrink-0 -my-1.5 place-items-center rounded-sm text-muted-foreground hoverable" }}><Icon name="more" /></MenuButton>
      </div>
      {state === "ended" && <div className="flex flex-wrap items-center gap-2 rounded-md bg-soft p-2.5 text-[13px]"><span className="grow">{t("yesEnded")}</span><Button size="sm" aria-describedby={described} isPending={busy} onPress={() => void run(() => onSwitch(true))}>{t("sayYesAgain")}</Button></div>}
      <Disclosure title={<span className="text-[13px] font-medium text-muted-foreground">{t("whatHappened")}</span>}><History id={id} /></Disclosure>
    </li>
  );
}

const MARK: Record<Done["status"], [icon: string, look: string]> = { done: ["check", "text-success"], failed: ["close", "text-danger"], skipped: ["chevron", "text-muted-foreground"], running: ["repeat", "text-muted-foreground"], unknown: ["help", "text-muted-foreground"] };

function History({ id }: { id: string }) {
  const { t } = useI18n();
  const f = useDateFormat();
  const q = useQuery({ queryKey: ["actions.history", { from_id: id, limit: 20 }], queryFn: () => link.call("actions.history", { from_id: id, limit: 20 }), refetchInterval: LOOK_MS });
  const done = q.data?.done ?? [];
  if (q.isPending) return <p className="m-0 px-6 py-2 text-[13px] text-muted-foreground">…</p>;
  if (q.isError) return <p role="alert" className="m-0 px-6 py-2 text-[13px] text-danger">{why(q.error)}</p>;
  if (done.length === 0) return <p className="m-0 px-6 py-2 text-[13px] text-muted-foreground">{t("nothingYet")}</p>;
  return (
    <ul className="m-0 grid list-none gap-1.5 px-6 py-2 text-[13px]">
      {done.map((d) => (
        <li key={d.id} className="grid grid-cols-[auto_1fr_auto] items-start gap-x-2">
          <Icon name={MARK[d.status][0]} className={cn("mt-0.5 size-3.5", MARK[d.status][1])} />
          <span className="[overflow-wrap:anywhere]"><b className="font-medium">{t(`did_${d.status}`)}</b>{d.why && <span className="block text-muted-foreground" dir="auto">{d.why}</span>}</span>
          <time dateTime={new Date(d.at).toISOString()} className="text-muted-foreground">{f.time(d.at)}</time>
        </li>
      ))}
    </ul>
  );
}

export const useActions = () => useRead("actions.list").data.actions;
export const iconOf = (actions: Action[], id: string) => actions.find((a) => a.id === id)?.icon ?? "repeat";
