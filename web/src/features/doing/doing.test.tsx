import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Suspense, type ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider, type Lang } from "../../i18n/i18n";

const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
const actions = [
  { id: "notify.me", plugin: "@madar/notify", title: "Send me a message", fields: [{ name: "text", title: "Words", type: "text", required: true }] },
  { id: "tasks.create", plugin: "@madar/tasks", title: "Add a task", fields: [{ name: "title", title: "Title", type: "text", required: true }, { name: "project", title: "Project", type: "choice", required: true, choices: { operation: "projects.list", at: "projects", value: "id", title: "name" } }] },
  { id: "x.wave", plugin: "@x/wave", title: "Wave", fields: [] },
  { id: "x.work", plugin: "@x/work", title: "Work", fields: [], later: [{ operation: "work.do", plugin: "@x/work", description: "Read your pages" }, { operation: "runs.finish", plugin: "@nuah/runs", description: "End a run" }] },
];
const events = [
  { id: "tasks.completed", title: "A task is finished", plugin: "@madar/tasks", fields: [{ name: "title", title: "Title" }] },
  { id: "budgets.reached", title: "A spending limit is used", plugin: "@nuah/usage", fields: [{ name: "percent", title: "Percent" }, { name: "source", title: "Source" }] },
  { id: "comments.added", title: "A comment is added", plugin: "@madar/discussion", fields: [{ name: "comment", title: "Comment" }, { name: "by", title: "Written by" }] },
];
let jobs: object[] = [], rules: object[] = [], done: object[] = [], refuse = "";
const calls: [string, Record<string, unknown>][] = [];
vi.mock("../../api/link", () => ({ link: { call: async (op: string, input: Record<string, unknown>) => {
  calls.push([op, input]);
  if (op.endsWith(".save") && refuse) throw new Error(refuse);
  return { "actions.list": { actions }, "triggers.events": { events }, "schedule.list": { jobs }, "triggers.list": { rules }, "actions.history": { done }, "projects.list": { projects: [{ id: "p1", name: "Home" }] } }[op] ?? {};
} } }));
vi.mock("../../api/session", () => ({ usePrefs: () => ({}) }));
const toasts: string[] = [];
vi.mock("../../ui/overlays", () => ({ askConfirm: async () => true, toast: (s: string) => toasts.push(s) }));
const { ScheduleScreen } = await import("./ScheduleScreen");
const { RulesScreen } = await import("./RulesScreen");

const show = (what: ReactNode, lang: Lang = "en") => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><I18nProvider lang={lang}><Suspense fallback={null}>{what}</Suspense></I18nProvider></QueryClientProvider>);
const pick = async (label: string, option: string) => { await userEvent.click(screen.getByRole("combobox", { name: label })); await userEvent.click(await screen.findByRole("option", { name: option })); };
const sent = (op: string) => calls.filter((c) => c[0] === op).map((c) => c[1]);
beforeEach(() => { jobs = []; rules = []; done = []; refuse = ""; calls.length = 0; toasts.length = 0; });

describe("a schedule", () => {
  it("is made with a thing to do, its words and a time in this city", async () => {
    show(<ScheduleScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a schedule" }));
    const save = screen.getByRole("button", { name: "Save schedule" });
    expect(save).toBeDisabled();
    await userEvent.type(screen.getByRole("textbox", { name: "Words" }), "Plan the week");
    await userEvent.click(screen.getByRole("button", { name: "Friday" }));
    expect(screen.getByText(/^Next time: /)).toBeTruthy();
    await userEvent.click(save);
    await waitFor(() => expect(sent("schedule.save")).toEqual([{ name: "Plan the week", action: "notify.me", input: { text: "Plan the week" }, when: { kind: "week", at: "09:00", days: [1, 5] }, zone, enabled: true }]));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("asks what the picked thing needs, and sends only that", async () => {
    show(<ScheduleScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a schedule" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Words" }), "left behind");
    await pick("Do this", "Add a task");
    await userEvent.type(screen.getByRole("textbox", { name: "Title" }), "Water the plants");
    expect(screen.getByRole("button", { name: "Save schedule" })).toBeDisabled();
    await pick("Project", "Home");
    await pick("How often", "Every month");
    await userEvent.click(screen.getByRole("button", { name: "Save schedule" }));
    await waitFor(() => expect(sent("schedule.save")[0]).toMatchObject({ name: "Water the plants", action: "tasks.create", input: { title: "Water the plants", project: "p1" }, when: { kind: "month", at: "09:00", day: 1 } }));
    expect(sent("schedule.save")[0]!.input).not.toHaveProperty("text");
  });

  it("keeps the window and says why when it is refused", async () => {
    refuse = "You have as many schedules as one person may have";
    show(<ScheduleScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a schedule" }));
    await pick("Do this", "Wave");
    await userEvent.click(screen.getByRole("button", { name: "Save schedule" }));
    expect((await screen.findByRole("alert")).textContent).toBe(refuse);
    expect(sent("schedule.save")[0]!.name).toBe("Wave");
  });

  const job = { id: "j1", name: "Plan", action: "notify.me", input: { text: "Plan" }, when: { kind: "day", at: "09:00" }, zone: "Pacific/Apia", state: "on", next: 1_900_000_000_000, last: null, until: 1_950_000_000_000 };
  it("says when, by whose clock, what it does and what it did; it turns off with everything else kept", async () => {
    jobs = [job];
    done = [{ id: "d1", status: "failed", why: "This project is not yours", at: 1_800_000_000_000 }, { id: "d2", status: "done", at: 1_700_000_000_000 }];
    show(<ScheduleScreen />);
    expect(await screen.findByText(/Every day at .* \(Apia\)\. Send me a message/)).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "What happened" }));
    const list = await screen.findByText("This project is not yours");
    expect(within(list.closest("li")!).getByText("Failed")).toBeTruthy();
    await userEvent.click(screen.getByRole("switch", { name: "Plan: on or off" }));
    await waitFor(() => expect(sent("schedule.save")).toEqual([{ id: "j1", name: "Plan", action: "notify.me", input: { text: "Plan" }, when: { kind: "day", at: "09:00" }, zone: "Pacific/Apia", enabled: false }]));
  });

  it("whose yes has ended says so and asks again", async () => {
    jobs = [{ ...job, state: "ended", next: null }];
    show(<ScheduleScreen />);
    expect(await screen.findByText("Your yes has ended, so this has stopped.")).toBeTruthy();
    expect(screen.queryByRole("switch")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Say yes again" }));
    await waitFor(() => expect(sent("schedule.save")[0]).toMatchObject({ id: "j1", enabled: true }));
  });
});

describe("a rule", () => {
  it("is made with what happens, a condition, and words taken from what happened", async () => {
    show(<RulesScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a rule" }));
    await userEvent.click(screen.getByRole("button", { name: "Add a condition" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Words" }), "Paid: ");
    await userEvent.click(screen.getByRole("button", { name: "Title" }));
    expect(screen.getByRole("textbox", { name: "Words" })).toHaveValue("Paid: {title}");
    // an empty condition would hold for everything
    expect(screen.getByRole("button", { name: "Save rule" })).toBeDisabled();
    await userEvent.type(screen.getByRole("textbox", { name: "Words to look for" }), "invoice");
    await userEvent.click(screen.getByRole("button", { name: "Save rule" }));
    await waitFor(() => expect(sent("triggers.save")).toEqual([{ name: "Paid: {title}", event: "tasks.completed", only: [{ field: "title", is: "contains", value: "invoice" }], action: "notify.me", input: { text: "Paid: {title}" }, enabled: true }]));
  });

  it("drops a condition the other event cannot answer", async () => {
    show(<RulesScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a rule" }));
    await userEvent.click(screen.getByRole("button", { name: "Add a condition" }));
    await pick("When this happens", "A comment is added");
    expect(screen.queryByRole("textbox", { name: "Words to look for" })).toBeNull();
  });

  it("is read out in Arabic, and another plugin's words stay its own", async () => {
    rules = [{ id: "r1", name: "x", event: "tasks.completed", only: [{ field: "title", is: "contains", value: "فاتورة" }], action: "x.wave", input: {}, state: "on", last: null, until: 1 }];
    show(<RulesScreen />, "ar");
    expect(await screen.findByText("انتهت مهمة. العنوان يحتوي على “فاتورة”. Wave")).toBeTruthy();
  });
});

/** The choices a select offers, then closed again. */
const offered = async (label: string) => {
  await userEvent.click(screen.getByRole("combobox", { name: label }));
  const all = (await screen.findAllByRole("option")).map((o) => o.textContent);
  await userEvent.keyboard("{Escape}");
  return all;
};
const rule = { id: "r1", name: "Watch", event: "budgets.reached", action: "x.wave", input: {}, state: "on", last: null, until: 1, later: [] };
const job = { id: "j1", name: "Work", action: "x.work", input: {}, when: { kind: "day", at: "09:00" }, zone, state: "on", next: null, last: null, until: 1, later: ["work.do"] };

describe("what the work goes on to do", () => {
  it("is said before a schedule is saved, and is tied to the button", async () => {
    show(<ScheduleScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a schedule" }));
    expect(screen.queryByText("After it starts, it also goes on to:")).toBeNull();
    await pick("Do this", "Work");
    const list = screen.getByRole("list", { name: "After it starts, it also goes on to:" });
    expect(within(list).getAllByRole("listitem").map((l) => l.textContent)).toEqual(["Read your pages", "Finish its run"]);
    expect(screen.getByRole("button", { name: "Save schedule" })).toHaveAccessibleDescription(/Read your pages.*Finish its run/);
  });

  it("is said before a rule is saved", async () => {
    show(<RulesScreen />, "ar");
    await userEvent.click(await screen.findByRole("button", { name: "أضف قاعدة" }));
    await userEvent.click(screen.getByRole("combobox", { name: "افعل هذا" }));
    await userEvent.click(await screen.findByRole("option", { name: "Work" }));
    expect(within(screen.getByRole("list", { name: "بعد أن يبدأ، يتابع أيضاً بـ:" })).getByText("إنهاء تشغيله")).toBeTruthy();
  });

  it("is on the card: what was approved while on, and what a new yes would cover", async () => {
    jobs = [job];
    const view = show(<ScheduleScreen />);
    expect(await screen.findByText("After it starts, it also goes on to: Read your pages")).toBeTruthy();
    expect(screen.getByRole("switch")).toHaveAccessibleDescription(/Read your pages/);
    view.unmount();
    jobs = [{ ...job, state: "ended", later: [] }];
    show(<ScheduleScreen />);
    expect(await screen.findByText(/goes on to: Read your pages; Finish its run/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Say yes again" })).toHaveAccessibleDescription(/Finish its run/);
  });
});

describe("a condition on a number", () => {
  it("is offered for a number only", async () => {
    show(<RulesScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a rule" }));
    await userEvent.click(screen.getByRole("button", { name: "Add a condition" }));
    expect(await offered("How to compare")).toEqual(["contains", "is", "is not"]);
    await pick("When this happens", "A spending limit is used");
    await userEvent.click(screen.getByRole("button", { name: "Add a condition" }));
    expect(await offered("How to compare")).toEqual(["contains", "is", "is not", "is at least", "is at most"]);
  });

  it("is saved only with a number, also one typed in Arabic digits, and is not kept for words", async () => {
    show(<RulesScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a rule" }));
    await pick("When this happens", "A spending limit is used");
    await userEvent.click(screen.getByRole("button", { name: "Add a condition" }));
    await pick("How to compare", "is at least");
    const box = screen.getByRole("textbox", { name: "Number" });
    await userEvent.type(box, "lots");
    expect(box).toHaveAccessibleDescription("Write a number.");
    expect(screen.getByRole("button", { name: "Save rule" })).toBeDisabled();
    await userEvent.clear(box);
    await userEvent.type(box, "٩٠٫٥");
    await userEvent.type(screen.getByRole("textbox", { name: "Words" }), "Near");
    await userEvent.click(screen.getByRole("button", { name: "Save rule" }));
    await waitFor(() => expect(sent("triggers.save")[0]!.only).toEqual([{ field: "percent", is: "at_least", value: "90.5" }]));
  });

  it("turns into words again when the word looked at is no number", async () => {
    rules = [{ ...rule, only: [{ field: "percent", is: "at_most", value: "5" }] }];
    show(<RulesScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "More for Watch" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: "Change" }));
    await pick("What to look at", "Source");
    expect(screen.getByRole("combobox", { name: "How to compare" }).textContent).toContain("contains");
  });

  it("of a saved rule is drawn and kept, and so is one this screen does not know", async () => {
    const only = [{ field: "percent", is: "at_least", value: "90" }, { field: "source", is: "starts_with", value: " ai " }];
    rules = [{ ...rule, only }];
    show(<RulesScreen />);
    expect(await screen.findByText(/Percent is at least “90”. Source starts_with “ ai ”/)).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "More for Watch" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: "Change" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("combobox", { name: "How to compare" }).textContent).toContain("is at least");
    expect(within(dialog).getByText(/Source starts_with/)).toBeTruthy();
    await userEvent.click(within(dialog).getByRole("button", { name: "Save rule" }));
    await waitFor(() => expect(sent("triggers.save")[0]!.only).toEqual(only));
  });
});

describe("a schedule days apart", () => {
  it("can be up to 7 days apart", async () => {
    show(<ScheduleScreen />);
    await userEvent.click(await screen.findByRole("button", { name: "Add a schedule" }));
    await pick("Do this", "Wave");
    await pick("How often", "Through the day");
    await pick("How far apart", "Every 7 days");
    await userEvent.click(screen.getByRole("button", { name: "Save schedule" }));
    await waitFor(() => expect(sent("schedule.save")[0]!.when).toEqual({ kind: "minutes", minutes: 10080 }));
  });

  it("is said in days on its card", async () => {
    jobs = [{ ...job, when: { kind: "minutes", minutes: 4320 } }];
    show(<ScheduleScreen />);
    expect(await screen.findByText(/Every 3 days\. Work/)).toBeTruthy();
  });
});
