import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Suspense } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider, type Lang } from "../../i18n/i18n";

const calls: { op: string; input: unknown }[] = [];
let refuse: string | null = null;
let items: Record<string, unknown>[] = [];
let mine: Record<string, unknown> = {};
const l = (en: string, ar?: string) => ({ en, ar });

vi.mock("../../api/link", () => ({
  link: {
    describe: async () => ({ themes: [], operations: {} }),
    call: async (op: string, input: unknown) => {
      calls.push({ op, input });
      if (op === "prefs.schema") return { items };
      if (op === "prefs.get") return mine;
      if (op === "emoji.sets") return { sets: [] };
      if (op === "prefs.set") {
        if (refuse) throw new Error(refuse);
        mine = { ...mine, ...(input as object) };
        return mine;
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

beforeEach(() => { calls.length = 0; refuse = null; mine = {}; items = []; });

describe("the Settings page", () => {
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
    refuse = null;
    await userEvent.click(screen.getByRole("checkbox", { name: "On" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });
});
