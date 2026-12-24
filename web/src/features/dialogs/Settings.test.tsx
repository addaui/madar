import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Suspense } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider, type Lang } from "../../i18n/i18n";

const calls: { op: string; input: unknown }[] = [];
let refuse: string | null = null;
let hold = false;
/** The saves not answered yet, in the order they were sent. */
let held: { input: object; answer: () => void; refuse: (why: string) => void }[] = [];
let items: Record<string, unknown>[] = [];
let mine: Record<string, unknown> = {};
const l = (en: string, ar?: string) => ({ en, ar });

vi.mock("../../api/link", () => ({
  link: {
    describe: async () => ({ themes: [], operations: {}, who: { subject: "ann" } }),
    call: async (op: string, input: unknown) => {
      calls.push({ op, input });
      if (op === "prefs.schema") return { items };
      if (op === "prefs.get") return mine;
      if (op === "emoji.sets") return { sets: [] };
      if (op === "prefs.set") {
        if (refuse) throw new Error(refuse);
        const save = () => (mine = { ...mine, ...(input as object) });
        if (!hold) return save();
        return new Promise((res, rej) => held.push({ input: input as object, answer: () => res(save()), refuse: (why) => rej(new Error(why)) }));
      }
      return {};
    },
  },
}));
vi.mock("./About", () => ({ About: () => null }));
vi.mock("./ApiKeys", () => ({ ApiKeys: () => null }));

const { Settings } = await import("./Settings");

function show(lang: Lang = "en") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}><I18nProvider lang={lang}><Suspense fallback={null}><Settings onClose={() => undefined} onAppearance={() => undefined} onFeatures={() => undefined} /></Suspense></I18nProvider></QueryClientProvider>);
}
const saved = () => calls.filter((c) => c.op === "prefs.set").map((c) => c.input);

beforeEach(() => { calls.length = 0; refuse = null; hold = false; held = []; mine = {}; items = []; localStorage.clear(); });

describe("the Settings page", () => {
  it("offers light or dark for this device next to the mode, kept here and never sent", async () => {
    items = [{ key: "scheme", type: "choice", group: "appearance", label: l("Mode"), default: "auto", choices: [{ value: "auto", label: l("Auto") }, { value: "dark", label: l("Dark") }] }];
    show();
    const here = await screen.findByRole("radiogroup", { name: "On this device" });
    expect(within(here).getByRole("radio", { name: "Follow my account" })).toBeChecked();
    expect(screen.getByText("Light or dark for this device only. Your account stays as it is.")).toBeTruthy();
    await userEvent.click(within(here).getByRole("radio", { name: "Dark" }));
    expect(localStorage.getItem("madar.scheme.ann")).toBe("dark");
    expect(saved()).toEqual([]);
  });

  it("keeps the line about this device in place and only changes its words, so a screen reader hears them", async () => {
    items = [{ key: "scheme", type: "choice", group: "appearance", label: l("Mode"), default: "auto", choices: [{ value: "auto", label: l("Auto") }] }];
    show();
    const here = await screen.findByRole("radiogroup", { name: "On this device" });
    await userEvent.click(within(here).getByRole("radio", { name: "Follow my account" }));
    const status = screen.getByRole("status");
    expect(status.textContent).toBe("");
    await userEvent.click(within(here).getByRole("radio", { name: "Dark" }));
    expect(screen.getByRole("status")).toBe(status);
    expect(status.textContent).toBe("Your account’s mode does not show on this device now.");
  });

  it.each(["density", "confirm_before_delete", "tasks.due_soon_days", "projects.default_tab"])("does not offer %s, which nothing in Madar acts on", async (key) => {
    items = [
      { key, type: "boolean", group: "behaviour", label: l("Changes nothing"), default: true },
      { key: "a.flag", type: "boolean", group: "behaviour", label: l("A flag"), default: false },
    ];
    show();
    await screen.findByText("A flag");
    expect(screen.queryByText("Changes nothing")).toBeNull();
  });

  it("names the device choice in Arabic", async () => {
    items = [{ key: "scheme", type: "choice", group: "appearance", label: l("Mode", "الوضع"), default: "auto", choices: [{ value: "auto", label: l("Auto") }] }];
    show("ar");
    expect(await screen.findByRole("radiogroup", { name: "على هذا الجهاز" })).toBeTruthy();
  });

  it("asks what Madar uses, and shows and saves a setting of a plugin it does not know", async () => {
    items = [{ key: "reading.show_time", plugin: "@x/reading", type: "boolean", group: "behaviour", label: l("Show reading time"), default: true, used: true }];
    show();
    const box = await screen.findByRole("checkbox", { name: "Show reading time" });
    expect(calls.find((c) => c.op === "prefs.schema")!.input).toEqual({ face: "web-react" });
    await userEvent.click(box);
    await waitFor(() => expect(saved()).toEqual([{ "reading.show_time": false }]));
    await waitFor(() => expect(box.getAttribute("aria-checked")).toBe("false"));
  });

  it("leaves out what Madar does not use, and shows what the owner set without a control", async () => {
    items = [
      { key: "a.unused", type: "boolean", group: "behaviour", label: l("Unused one"), default: true, used: false },
      { key: "a.locked", type: "boolean", group: "behaviour", label: l("Locked one"), default: true, locked: true },
      { key: "theme", type: "string", group: "appearance", label: l("Theme"), default: "shadcn", locked: true },
    ];
    show();
    expect(await screen.findByText("Locked one")).toBeTruthy();
    expect(screen.queryByText("Unused one")).toBeNull();
    expect(screen.getAllByText("Set by the owner")).toHaveLength(2);
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(screen.queryByRole("combobox")).toBeNull();
  });

  it("puts a group it has no heading for under Other, once, and uses English where Arabic is missing", async () => {
    items = [
      { key: "a.one", type: "boolean", group: "reading", label: l("Only English"), default: false },
      { key: "a.two", type: "boolean", group: "other", label: l("Two", "اثنان"), default: false },
    ];
    show("ar");
    expect(await screen.findByText("Only English")).toBeTruthy();
    expect(screen.getAllByText("أخرى")).toHaveLength(1);
    expect(screen.queryByText(/g_/)).toBeNull();
  });

  it("draws every declared kind, and holds text to its longest length", async () => {
    items = [
      { key: "a.text", type: "string", label: l("Text"), default: "hi", max_length: 5 },
      { key: "a.number", type: "integer", label: l("Number"), default: 3, min: 0, max: 30 },
      { key: "a.choice", type: "choice", label: l("Choice"), default: "x", choices: [{ value: "x", label: l("Ex") }] },
      { key: "a.colour", type: "color", label: l("Colour"), default: "#112233" },
    ];
    show();
    const text = await screen.findByRole("textbox", { name: "Text" });
    expect(text.getAttribute("maxlength")).toBe("5");
    expect(screen.getByRole("textbox", { name: "Number" })).toBeTruthy();
    expect(screen.getByRole("combobox", { name: "Choice" }).textContent).toContain("Ex");
    expect(screen.getByRole("button", { name: "Colour" }).textContent).toContain("#112233");
    await userEvent.type(text, "!{Tab}");
    await waitFor(() => expect(saved()).toEqual([{ "a.text": "hi!" }]));
  });

  it("saves a number once, when it is finished, not at each key", async () => {
    items = [{ key: "a.number", type: "integer", label: l("Number"), default: 15, min: 10, max: 30 }];
    show();
    const field = await screen.findByRole("textbox", { name: "Number" });
    await userEvent.clear(field);
    await userEvent.type(field, "20");
    await userEvent.tab();
    await waitFor(() => expect(saved()).toEqual([{ "a.number": 20 }]));
  });

  it("a save that fails says why and puts the control back", async () => {
    items = [
      { key: "a.text", type: "string", label: l("Text"), default: "hi" },
      { key: "a.number", type: "integer", label: l("Number"), default: 3, min: 0, max: 30 },
      { key: "a.on", type: "boolean", label: l("On"), default: true },
    ];
    refuse = "a.text must not be empty";
    show();
    const text = await screen.findByRole("textbox", { name: "Text" });
    await userEvent.clear(text);
    await userEvent.tab();
    expect((await screen.findByRole("alert")).textContent).toContain("must not be empty");
    await waitFor(() => expect((screen.getByRole("textbox", { name: "Text" }) as HTMLInputElement).value).toBe("hi"));
    await userEvent.clear(screen.getByRole("textbox", { name: "Number" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Number" }), "7{Tab}");
    await waitFor(() => expect((screen.getByRole("textbox", { name: "Number" }) as HTMLInputElement).value).toBe("3"));
    await userEvent.click(screen.getByRole("checkbox", { name: "On" }));
    await waitFor(() => expect(saved().at(-1)).toEqual({ "a.on": false }));
    expect(screen.getByRole("checkbox", { name: "On" }).getAttribute("aria-checked")).toBe("true");
    // each row keeps its own until it is changed again
    expect(screen.getAllByRole("alert")).toHaveLength(3);
    refuse = null;
    await userEvent.click(screen.getByRole("checkbox", { name: "On" }));
    await waitFor(() => expect(screen.getAllByRole("alert")).toHaveLength(2));
  });

  const number = { key: "a.number", type: "integer", label: l("Number"), default: 3, min: 0, max: 30 };
  const on = { key: "a.on", type: "boolean", label: l("On"), default: true };
  const field = (name: string) => screen.getByRole("textbox", { name }) as HTMLInputElement;
  const box = () => screen.getByRole("checkbox", { name: "On" });
  /** Answers the oldest save still waiting, once it has been sent. */
  const next = async (how: (h: (typeof held)[number]) => void = (h) => h.answer()) => {
    await waitFor(() => expect(held.length).toBeGreaterThan(0));
    await act(async () => how(held.shift()!));
  };

  it("sends a change made while a save is waiting, after it, and one at a time", async () => {
    items = [number, { key: "a.text", type: "string", label: l("Text"), default: "hi" }];
    hold = true;
    show();
    await screen.findByRole("textbox", { name: "Number" });
    await userEvent.click(field("Number"));
    await userEvent.keyboard("{ArrowUp}{ArrowDown}");
    expect(field("Number").value).toBe("3");
    expect(saved()).toEqual([{ "a.number": 4 }]);
    await next();
    expect(field("Number").value).toBe("3");
    await next();
    expect(saved()).toEqual([{ "a.number": 4 }, { "a.number": 3 }]);
    expect(mine["a.number"]).toBe(3);

    await userEvent.type(field("Text"), "!{Tab}");
    // the field is the last control: the window takes the focus back a moment after it leaves
    await waitFor(() => expect(document.activeElement?.tagName).not.toBe("SPAN"));
    await userEvent.type(field("Text"), "{Backspace}{Tab}");
    expect(field("Text").value).toBe("hi");
    await next();
    await next();
    expect(mine["a.text"]).toBe("hi");
    expect(field("Text").value).toBe("hi");
  });

  it("when an older save is refused and a newer one waits, keeps showing the newer and saves it", async () => {
    items = [number];
    hold = true;
    show();
    await screen.findByRole("textbox", { name: "Number" });
    await userEvent.click(field("Number"));
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    await next((h) => h.refuse("busy"));
    expect(field("Number").value).toBe("5");
    expect(screen.queryByRole("alert")).toBeNull();
    await next();
    expect(field("Number").value).toBe("5");
    expect(mine["a.number"]).toBe(5);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps the focus on the control whose save is refused, and says it was not saved", async () => {
    items = [on, number];
    hold = true;
    show();
    await screen.findByRole("checkbox", { name: "On" });
    box().focus();
    await userEvent.keyboard(" ");
    expect(box().getAttribute("aria-checked")).toBe("false");
    await next((h) => h.refuse("On is locked"));
    expect(box().getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(box());
    expect(screen.getByRole("alert").textContent).toBe("Not saved: On is locked");

    await userEvent.click(field("Number"));
    await userEvent.keyboard("{ArrowUp}");
    await next((h) => h.refuse("busy"));
    expect(field("Number").value).toBe("3");
    expect(document.activeElement).toBe(field("Number"));
  });

  it("says it was not saved in Arabic too", async () => {
    items = [on];
    refuse = "busy";
    show("ar");
    await userEvent.click(await screen.findByRole("checkbox", { name: "On" }));
    expect((await screen.findByRole("alert")).textContent).toBe("لم يُحفظ: busy");
  });

  it("a number field emptied and left shows the stored value again, and saving one warns of nothing", async () => {
    items = [number];
    const complaints = vi.spyOn(console, "error");
    const user = userEvent.setup();
    show();
    await screen.findByRole("textbox", { name: "Number" });
    await user.clear(field("Number"));
    expect(field("Number").value).toBe("");
    await user.tab();
    expect(field("Number").value).toBe("3");
    expect(saved()).toEqual([]);
    // the number field is the last control: the window takes the focus back a moment after it leaves
    await waitFor(() => expect(document.activeElement?.tagName).not.toBe("SPAN"));
    await user.clear(field("Number"));
    await user.keyboard("12");
    await user.tab();
    await waitFor(() => expect(saved()).toEqual([{ "a.number": 12 }]));
    await waitFor(() => expect(field("Number").value).toBe("12"));
    expect(complaints).not.toHaveBeenCalled();
    complaints.mockRestore();
  });

  it("two settings changed at once are both saved", async () => {
    items = [on, number];
    hold = true;
    show();
    await userEvent.click(await screen.findByRole("checkbox", { name: "On" }));
    await userEvent.click(field("Number"));
    await userEvent.keyboard("{ArrowUp}");
    expect(box().getAttribute("aria-checked")).toBe("false");
    expect(field("Number").value).toBe("4");
    await next();
    await next();
    expect(mine).toEqual({ "a.on": false, "a.number": 4 });
    expect(box().getAttribute("aria-checked")).toBe("false");
    expect(field("Number").value).toBe("4");
  });
});
