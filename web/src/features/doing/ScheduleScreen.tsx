import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { invalidate, useRead } from "../../api/hooks";
import { link } from "../../api/link";
import type { Ops } from "../../api/contract";
import { useI18n } from "../../i18n/i18n";
import { useDateFormat } from "../../lib/format";
import { TextField } from "../../ui/Field";
import { Select } from "../../ui/Select";
import { ToggleChip } from "../../ui/Toggle";
import { asked, called, Card, complete, DoThis, Form, goesOn, iconOf, Screen, Step, useActions, useLater, useOffered, type Words } from "./parts";
import { dayName, inDays, nextHere, say, type When } from "./when";

type Job = Ops["schedule.list"]["output"]["jobs"][number];
const zoneHere = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
/** What a schedule is saved from. */
const saved = (j: Job) => ({ id: j.id, name: j.name, action: j.action, input: j.input, when: j.when, zone: j.zone });

/** Things done for you at a time you set. */
export function ScheduleScreen() {
  const { t, lang } = useI18n();
  const f = useDateFormat();
  const name = useOffered();
  const later = useLater();
  const actions = useActions();
  const { jobs } = useRead("schedule.list").data;
  const [open, setOpen] = useState<Job | "new" | null>(null);
  return (
    <>
      <Screen title={t("schedule")} intro={t("scheduleIntro")} addLabel={t("addSchedule")} onAdd={() => setOpen("new")} count={jobs.length} empty={{ icon: "calendar", title: t("noSchedules"), hint: t("noSchedulesHint") }}>
        {jobs.map((j) => {
          const a = actions.find((x) => x.id === j.action);
          return (
            <Card key={j.id} id={j.id} name={j.name} later={later(j.state === "on" || !a ? j.later ?? [] : goesOn(a), a)} icon={iconOf(actions, j.action)} state={j.state}
              line={`${say(j.when as When, t, lang)}${j.zone === zoneHere() ? "" : ` (${city(j.zone)})`}. ${a ? name(a.id, a.title) : t("actionGone")}`}
              note={j.next ? t("nextTime", { at: f.time(j.next) }) : undefined}
              onSwitch={(on) => link.call("schedule.save", { ...saved(j), enabled: on } as never)} onEdit={() => setOpen(j)}
              onDelete={() => link.call("schedule.delete", { id: j.id })} onRun={() => link.call("schedule.run", { id: j.id })} />
          );
        })}
      </Screen>
      {open && <ScheduleForm job={open === "new" ? null : open} onClose={() => setOpen(null)} />}
    </>
  );
}

const city = (zone: string) => zone.split("/").pop()!.replace(/_/g, " ");

function ScheduleForm({ job, onClose }: { job: Job | null; onClose: () => void }) {
  const { t, lang } = useI18n();
  const f = useDateFormat();
  const qc = useQueryClient();
  const name = useOffered();
  const later = useLater();
  const actions = useActions();
  const [action, setAction] = useState(job?.action ?? actions[0]?.id ?? "");
  const [words, setWords] = useState<Words>((job?.input ?? {}) as Words);
  const old = job?.when as Partial<Record<"kind" | "at", string>> & { days?: number[]; day?: number; minutes?: number } | undefined;
  const [kind, setKind] = useState<When["kind"]>((old?.kind as When["kind"]) ?? "week");
  const [at, setAt] = useState(old?.at ?? "09:00");
  const [days, setDays] = useState<number[]>(old?.days ?? [1]);
  const [day, setDay] = useState(old?.day ?? 1);
  const [minutes, setMinutes] = useState(old?.minutes ?? 60);
  const when: When = kind === "minutes" ? { kind, minutes } : kind === "day" ? { kind, at } : kind === "week" ? { kind, at, days } : { kind, at, day };
  const picked = actions.find((a) => a.id === action);
  // the city it was written for stays, wherever it is changed from
  const zone = job?.zone ?? zoneHere();
  const next = nextHere(when);
  const save = async () => {
    const input = asked(picked, words);
    await link.call("schedule.save", { ...(job ? { id: job.id } : {}), name: called(picked!, input, name(picked!.id, picked!.title)), action, input, when, zone, enabled: job?.state !== "off" } as never);
    await invalidate(qc, ["schedule."]);
  };
  const kinds: [When["kind"], string][] = [["day", t("everyDay")], ["week", t("everyWeek")], ["month", t("everyMonth")], ["minutes", t("throughTheDay")]];
  return (
    <Form title={t(job ? "changeSchedule" : "addSchedule")} saveLabel={t("saveSchedule")} later={later(goesOn(picked), picked)} ready={complete(picked, words) && !!next} onSave={save} onClose={onClose}>
      <DoThis actions={actions} action={action} words={words} onAction={setAction} onWords={setWords} />
      <Step title={t("whenIsIt")}>
        <div className="flex gap-2">
          <Select label={t("howOften")} className="grow" value={kind} onChange={(k) => setKind(k as When["kind"])} options={kinds.map(([value, label]) => ({ value, label }))} />
          {kind === "minutes"
            ? <Select label={t("everyMinutesLabel")} className="grow" value={String(minutes)} onChange={(v) => setMinutes(Number(v))} options={[...new Set([15, 30, 60, 120, 240, 480, 720, 1440, 4320, 10080, minutes])].sort((a, b) => a - b).map((n) => ({ value: String(n), label: inDays(n, t, lang) ?? (n % 60 ? t("everyMinutes", { n }) : t("everyHours", { n: n / 60 })) }))} />
            : <TextField type="time" isRequired label={t("atTime")} className="w-[8.5rem]" value={at} onChange={setAt} />}
        </div>
        {kind === "week" && (
          <div role="group" aria-label={t("onDays")} className="flex flex-wrap gap-1.5">
            {[1, 2, 3, 4, 5, 6, 7].map((n) => <ToggleChip key={n} aria-label={dayName(n, lang)} isSelected={days.includes(n)} onChange={(on) => setDays(on ? [...days, n].sort() : days.filter((d) => d !== n))}>{dayName(n, lang, "short")}</ToggleChip>)}
          </div>
        )}
        {kind === "month" && <Select label={t("dayOfMonth")} value={String(day)} onChange={(v) => setDay(Number(v))} options={Array.from({ length: 31 }, (_, i) => ({ value: String(i + 1), label: t("dayN", { day: i + 1 }) }))} />}
        <p aria-live="polite" className="m-0 text-[13px] text-muted-foreground">{zone !== zoneHere() ? t("byClockOf", { city: city(zone) }) : next ? t("nextTime", { at: f.time(next.getTime()) }) : t("noTimeYet")}</p>
      </Step>
    </Form>
  );
}
