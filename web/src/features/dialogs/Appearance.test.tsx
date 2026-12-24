import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Suspense } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import shipped from "../../../../../nuah-plugins/crates/nuah-appearance/presets.json";
import { I18nProvider, type Lang } from "../../i18n/i18n";

type Obj = Record<string, unknown>;
const themes = (shipped as unknown as { id: string; name: string; theme: Obj }[]).slice(0, 40).map((p) => ({ id: "@nuah/theme-" + p.id.replace(/^.*theme-/, ""), name: p.name, tokens: p.theme }));
const l = (en: string, ar?: string) => ({ en, ar });

type Input = Obj & { look: string; overrides: Obj };
const calls: { op: string; input: Input }[] = [];
let items: Obj[] = [];
let declared: Obj[] = [];
let overrides: Obj = {};
let mine: Obj = {};
let who: { subject: string } | null = null;
/** What the next calls of an operation do instead: each entry is used once. */
let next: Record<string, ((input: Input) => unknown)[]> = {};

/** A server that leaves nothing out. */
const echo = ({ look }: { look: string }) => {
  const j = JSON.parse(look);
  return { theme: j.theme, scheme: j.scheme, overrides: j.overrides, settings: j.settings ?? {}, changes: [], left_out: [] };
};
const refusal = (message: string, reason?: string) => () => { throw Object.assign(new Error(message), { reason }); };

vi.mock("../../api/link", () => ({
  link: {
    describe: async () => ({ themes, operations: {}, who }),
    call: async (op: string, input: Input) => {
      calls.push({ op, input });
      const instead = next[op]?.shift();
      if (instead) return instead(input);
      if (op === "appearance.schema") return { groups: [{ id: "colour", label: l("Colour", "الألوان") }, { id: "shape", label: l("Material and shape") }, { id: "space", label: l("Space") }, { id: "look", label: l("Design options") }], items };
      if (op === "prefs.schema") return { items: declared };
      if (op === "appearance.get") return { overrides };
      if (op === "prefs.get") return mine;
      if (op === "prefs.set") return (mine = { ...mine, ...input });
      if (op === "appearance.save") { overrides = input.overrides; return { overrides }; }
      if (op === "appearance.preview") return echo(input);
      return {};
    },
  },
}));
const toasts: string[] = [];
vi.mock("../../ui/overlays", () => ({ toast: (s: string) => toasts.push(s) }));

vi.mock("@nuah/theme-engine", async (original) => {
  const real = await original<typeof import("@nuah/theme-engine")>();
  return { ...real, apply: vi.fn(real.apply) };
});

const { apply } = await import("@nuah/theme-engine");
const { Appearance } = await import("./Appearance");
const { saverOf } = await import("./prefsSaver");
const { PasteLook } = await import("./PasteLook");
const { useApplyAppearance } = await import("../../app/appearance");

const color = (key: string, label: string) => ({ key, group: "colour", type: "color", label: l(label), per_scheme: true, basic: true, used: true });
const base = () => [
  color("primary", "Primary"),
  color("accent", "Accent"),
  { key: "material", group: "shape", type: "choice", label: l("Material"), choices: ["flat", "clay", "glass"], used: true },
  { key: "r", group: "shape", type: "number", label: l("Surface radius"), min: 0, max: 40, used: true },
  { key: "blur", group: "shape", type: "number", label: l("Glass blur"), min: 0, max: 30, used: false },
  { key: "fs", group: "space", type: "number", label: l("Text size"), min: 12, max: 20, used: true },
  { key: "contrast", group: "look", type: "choice", label: l("Contrast", "التباين"), choices: ["normal", "strong"], basic: true, used: true },
];
const basePrefs = () => [
  { key: "theme", group: "appearance", type: "string", label: l("Theme"), default: "shadcn" },
  { key: "a.marks", plugin: "@x/a", about: "looks", type: "boolean", label: l("Show marks", "إظهار العلامات"), default: false, used: true },
  { key: "a.hidden", plugin: "@x/a", about: "looks", type: "boolean", label: l("Unused mark"), default: false, used: false },
  { key: "a.sound", plugin: "@x/a", about: "behaviour", type: "boolean", label: l("Sound"), default: false, used: true },
];

const closed = vi.fn();
let client: QueryClient;
/** The device's own light or dark, which a test can switch. */
const device = { dark: false, heard: new Set<() => void>(), to(dark: boolean) { device.dark = dark; device.heard.forEach((f) => f()); } };
vi.stubGlobal("matchMedia", (query: string) => ({
  get matches() { return query === "(prefers-color-scheme: dark)" && device.dark; },
  addEventListener: (_: string, f: () => void) => device.heard.add(f),
  removeEventListener: (_: string, f: () => void) => device.heard.delete(f),
}));
/** As in the app: the frame puts the look on the page, and the window is inside it. */
function Frame({ open }: { open: boolean }) {
  useApplyAppearance();
  return <Suspense fallback={null}>{open && <Appearance onClose={closed} />}</Suspense>;
}
function show(lang: Lang = "en", again = false) {
  // as in the app: what was read a moment ago is not asked for again
  if (!again) client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 30_000 } } });
  const tree = (open: boolean) => <QueryClientProvider client={client}><I18nProvider lang={lang}><Suspense fallback={null}><Frame open={open} /></Suspense></I18nProvider></QueryClientProvider>;
  const view = render(tree(true));
  /** Closes the window; the frame stays. */
  return { ...view, close: () => view.rerender(tree(false)) };
}
const sent = (op: string) => calls.filter((c) => c.op === op).map((c) => c.input);
const writes = () => calls.filter((c) => c.op === "appearance.save" || c.op === "prefs.set");
const user = () => userEvent.setup();
const press = (name: string | RegExp) => userEvent.click(screen.getByRole("button", { name }));
const ready = () => screen.findByRole("button", { name: "Save" });
const css = (name: string) => document.documentElement.style.getPropertyValue(name);
const showAll = () => userEvent.click(screen.getByRole("checkbox", { name: "Show every setting" }));

/** Pastes a text and asks what it would change. */
async function paste(text: string, u = user()) {
  await u.click(screen.getByRole("button", { name: "Paste a look…" }));
  const box = screen.getByRole("textbox", { name: "Paste a look…" });
  await u.click(box);
  await u.paste(text);
  await u.click(screen.getByRole("button", { name: "Show changes" }));
}
const preview = () => screen.findByRole("region", { name: "What will change" });
const look = (parts: Obj) => JSON.stringify({ format: "look/2", theme: "shadcn", scheme: "auto", overrides: {}, settings: {}, ...parts });

beforeEach(() => {
  calls.length = 0; toasts.length = 0; next = {}; device.dark = false; who = null; localStorage.clear(); overrides = {}; mine = { theme: "shadcn", scheme: "light", "a.marks": false };
  items = base(); declared = basePrefs(); closed.mockClear();
});

describe("the Appearance page", () => {
  it("asks what Madar uses, and shows nothing it does not", async () => {
    show();
    await ready();
    await showAll();
    for (const input of sent("appearance.schema")) expect(input).toEqual({ face: "web-react" });
    expect(sent("appearance.schema").length).toBeGreaterThan(0);
    expect(screen.getByRole("slider", { name: "Surface radius" })).toBeTruthy();
    expect(screen.queryByText("Glass blur")).toBeNull();
    expect(screen.queryByText("Unused mark")).toBeNull();
    expect(screen.queryByText("Sound")).toBeNull();
  });

  it("shows a locked group as set by the owner, once, without controls, and keeps what stays free", async () => {
    items = base().map((i) => ({ ...i, locked: ["colour", "shape", "space", "look"].includes(i.group) && !["fs", "contrast"].includes(i.key) }));
    declared = basePrefs().map((i) => (i.key === "theme" ? { ...i, locked: true } : i));
    show();
    await ready();
    await showAll();
    for (const gone of ["Primary", "Accent", "Surface radius", "shadcn"]) expect(screen.queryByRole("button", { name: new RegExp(gone, "i") })).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Material" })).toBeNull();
    // the theme row, colour and shape; space and design options have only free items here
    expect(screen.getAllByText("Set by the owner")).toHaveLength(3);
    expect(screen.getByRole("heading", { name: "Colour" })).toBeTruthy();
    expect(screen.getByRole("slider", { name: "Text size" })).toBeTruthy();
    expect(screen.getByRole("combobox", { name: "Contrast" })).toBeTruthy();
  });

  it("reads the lock and the stored look anew each time it opens, not what was read a moment ago", async () => {
    overrides = {};
    items = base().map((i) => ({ ...i, locked: i.key === "primary" }));
    const first = show();
    await ready();
    expect(screen.queryByRole("button", { name: "Primary" })).toBeNull();
    first.unmount();
    // the lock ended, and the stored value is the person's again
    items = base();
    overrides = { "light:primary": "#112233" };
    show("en", true);
    await ready();
    await screen.findByRole("button", { name: "Primary" });
    await press("Save");
    await waitFor(() => expect(closed).toHaveBeenCalled());
    expect(sent("appearance.save")).toEqual([{ overrides: { "light:primary": "#112233" }, face: "web-react" }]);
  });

  it("sends no locked key, and neither choosing a theme nor Reset touches one", async () => {
    // a stored value of a key locked since it was read
    overrides = { "light:primary": "#112233", r: 9, blur: 4 };
    items = base().map((i) => ({ ...i, locked: i.key === "primary" }));
    show();
    await ready();
    await press("Reset to preset");
    await press(themes[1]!.name);
    await press("Save");
    await waitFor(() => expect(closed).toHaveBeenCalled());
    const [save] = sent("appearance.save");
    expect(save).toEqual({ overrides: { blur: 4 }, face: "web-react" });
  });

  it("keeps what is stored but hidden through saving, Reset and choosing a theme", async () => {
    overrides = { blur: 4, "sig.orbit": true, r: 9 };
    show();
    await ready();
    await press("Reset to preset");
    await press(themes[1]!.name);
    await press("Save");
    await waitFor(() => expect(closed).toHaveBeenCalled());
    expect(sent("appearance.save")).toEqual([{ overrides: { blur: 4, "sig.orbit": true }, face: "web-react" }]);
    expect(sent("prefs.set")).toEqual([{ theme: themes[1]!.id.replace("@nuah/theme-", "") }]);
  });

  it("puts the stored look back when the frame goes with the window still open, as when the session ends", async () => {
    const view = show();
    await ready();
    const before = css("--muted");
    await userEvent.click(screen.getByRole("combobox", { name: "Contrast" }));
    await userEvent.click(await screen.findByRole("option", { name: /strong/i }));
    await waitFor(() => expect(css("--muted")).not.toBe(before));
    view.unmount();
    expect(css("--muted")).toBe(before);
  });

  it("writes no density on the page, which nothing reads", async () => {
    mine = { ...mine, density: "compact" };
    show();
    await ready();
    expect(document.documentElement.dataset.density).toBeUndefined();
  });

  it("finds another publisher's theme by its whole id", async () => {
    const other = themes[1]!.tokens as { light: Record<string, string> };
    themes.push({ id: "@acme/theme-neon", name: "Neon", tokens: { ...other, light: { ...other.light, bg: "#fefefd" } } });
    try {
      mine = { ...mine, theme: "@acme/theme-neon" };
      show();
      await ready();
      expect(css("--bg")).toBe("#fefefd");
      expect(screen.getByRole("button", { name: "Neon" }).getAttribute("aria-pressed")).toBe("true");
    } finally {
      themes.pop();
    }
  });

  it("previews stronger contrast at once, and a close without saving puts the look back", async () => {
    const u = user();
    const view = show();
    await ready();
    const before = css("--muted");
    await u.click(screen.getByRole("combobox", { name: "Contrast" }));
    await u.click(await screen.findByRole("option", { name: "Stronger" }));
    await waitFor(() => expect(css("--muted")).not.toBe(before));
    view.close();
    expect(css("--muted")).toBe(before);
    expect(writes()).toEqual([]);
  });

  it("keeps the draft on screen when the stored look is read again, and shows the stored one once closed", async () => {
    const view = show();
    await ready();
    await userEvent.click(screen.getByRole("combobox", { name: "Contrast" }));
    await userEvent.click(await screen.findByRole("option", { name: "Stronger" }));
    await waitFor(() => expect(css("--muted")).not.toBe(""));
    const muted = css("--muted");
    // another tab saved, and this one hears of it
    overrides = { "light:primary": "#112233" };
    await act(async () => { await client.invalidateQueries(); });
    await waitFor(() => expect(css("--primary")).toBe("#112233"));   // what this window did not touch is the stored look as it is read
    expect(css("--muted")).toBe(muted);
    view.close();
    expect(css("--muted")).not.toBe(muted);
    expect(css("--primary")).toBe("#112233");
  });

  it("keeps the draft when the device switches in Auto, and edits the colours of the mode on screen", async () => {
    mine = { ...mine, scheme: "auto" };
    overrides = { "light:primary": "#112233", "dark:primary": "#445566" };
    show();
    await ready();
    await userEvent.click(screen.getByRole("combobox", { name: "Contrast" }));
    await userEvent.click(await screen.findByRole("option", { name: "Stronger" }));
    const light = css("--muted");
    await act(async () => device.to(true));
    expect(document.documentElement.dataset.scheme).toBe("dark");
    expect(css("--primary")).toBe("#445566");
    expect(screen.getByRole("button", { name: "Primary" }).textContent).toContain("#445566");
    const dark = css("--muted");
    expect(dark).not.toBe(light);
    await act(async () => { device.to(false); });
    expect(css("--muted")).toBe(light);
  });

  it("offers no device choice when nobody is signed in", async () => {
    show();
    await ready();
    expect(screen.queryByRole("radiogroup", { name: "On this device" })).toBeNull();
  });

  it("shows the device's own mode at once, edits its colours, and leaves it out of Save and copy", async () => {
    who = { subject: "ann" };
    mine = { ...mine, scheme: "dark" };
    overrides = { "light:primary": "#112233", "dark:primary": "#445566" };
    show();
    await ready();
    const here = screen.getByRole("radiogroup", { name: "On this device" });
    expect(screen.queryByText(/does not show on this device/)).toBeNull();
    await userEvent.click(within(here).getByRole("radio", { name: "Light" }));
    await waitFor(() => expect(document.documentElement.dataset.scheme).toBe("light"));
    expect(css("--primary")).toBe("#112233");
    expect(screen.getByRole("button", { name: "Primary" }).textContent).toContain("#112233");
    expect(screen.getByText(/does not show on this device/)).toBeTruthy();
    expect(localStorage.getItem("madar.scheme.ann")).toBe("light");
    expect(writes()).toEqual([]);
    const u = user();
    await u.click(screen.getByRole("button", { name: "Copy as JSON" }));
    expect(JSON.parse(await navigator.clipboard.readText()).scheme).toBe("dark");
    await press("Save");
    await waitFor(() => expect(closed).toHaveBeenCalled());
    expect(sent("prefs.set")).toEqual([]);
    // it is not undone by closing
    expect(document.documentElement.dataset.scheme).toBe("light");
  });

  it("leaves the saved look on screen after saving", async () => {
    const view = show();
    await ready();
    await userEvent.click(screen.getByRole("combobox", { name: "Contrast" }));
    await userEvent.click(await screen.findByRole("option", { name: "Stronger" }));
    const strong = css("--muted");
    await press("Save");
    await waitFor(() => expect(closed).toHaveBeenCalled());
    view.close();
    expect(css("--muted")).toBe(strong);
  });

  it("lists the declared settings about looks, and saves only what changed", async () => {
    show();
    await ready();
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    expect(writes()).toEqual([]);
    await press("Save");
    await waitFor(() => expect(closed).toHaveBeenCalled());
    expect(writes().map((c) => [c.op, c.input])).toEqual([["appearance.save", { overrides: {}, face: "web-react" }], ["prefs.set", { "a.marks": true }]]);
  });

  it("shows a hairline theme's material as the flat one it is drawn as", async () => {
    const hairline = themes.find((t) => (t.tokens.tokens as Obj).material === "hairline")!;
    mine = { ...mine, theme: hairline.id.replace("@nuah/theme-", "") };
    show();
    await ready();
    await showAll();
    expect(screen.getByRole("combobox", { name: "Material" }).textContent).toContain("Flat");
  });

  it("shows changes by name and what is left out, and why, before anything is saved; Cancel changes nothing", async () => {
    next["appearance.preview"] = [() => ({
      theme: themes[1]!.id.replace("@nuah/theme-", ""), scheme: "dark", overrides: { "light:primary": "#ff0000", material: "glass" }, settings: { "a.marks": true }, changes: [],
      left_out: [{ key: "zz.unknown", why: "unknown" }, { key: "blur", why: "not_used" }, { key: "r", why: "locked" }, { key: "fs", why: "bad_value" }, { key: "backdrop_media", why: "picture" }, { key: "theme2", why: "no_such_theme" }],
    })];
    show();
    await ready();
    const before = css("--primary");
    await paste("{\"overrides\":{}}");
    const box = await preview();
    expect(sent("appearance.preview")).toEqual([{ look: "{\"overrides\":{}}", face: "web-react" }]);
    // the window takes the focus back a moment after the element that had it is removed
    await act(() => new Promise((res) => setTimeout(res, 100)));
    expect(document.activeElement).toBe(box);
    const rows = within(box).getAllByRole("listitem").map((r) => r.textContent);
    expect(rows).toEqual([
      `Preset: ${themes[0]!.name} → changes to ${themes[1]!.name}`,
      "Mode: Light → changes to Dark",
      "Primary (Light): From the theme → changes to #ff0000",
      "Material: From the theme → changes to Glass",
      "Show marks: No → changes to Yes",
      "zz.unknown: This app does not know it.",
      "Glass blur: This app does not use it.",
      "Surface radius: Set by the owner.",
      "Text size: Its value is not allowed here.",
      "backdrop_media: Pictures are not copied with a look.",
      "theme2: That theme is not installed.",
    ]);
    expect(screen.getByRole("status").textContent).toBe("Changes: 5. Left out: 6.");
    expect(css("--primary")).toBe(before);
    await userEvent.click(within(screen.getByRole("group", { name: "Paste a look…" })).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("region", { name: "What will change" })).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Paste a look…" }));
    expect(css("--primary")).toBe(before);
    expect(writes()).toEqual([]);
  });

  it("Use this look fills the draft, keeping what was left out as it is on screen, and saves only on Save", async () => {
    overrides = { blur: 4, r: 9, "light:accent": "#010101" };
    next["appearance.preview"] = [() => ({ scheme: "dark", overrides: { "light:primary": "#ff0000", r: 9 }, settings: { "a.marks": true }, changes: [], left_out: [{ key: "r", why: "bad_value" }] })];
    show();
    await ready();
    await paste("{}");
    await userEvent.click(within(await preview()).getByRole("button", { name: "Use this look" }));
    expect(writes()).toEqual([]);
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Paste a look…" }));
    expect(screen.getByRole("checkbox", { name: "Show marks" }).getAttribute("aria-checked")).toBe("true");
    await press("Save");
    await waitFor(() => expect(closed).toHaveBeenCalled());
    expect(sent("appearance.save")).toEqual([{ overrides: { blur: 4, r: 9, "light:primary": "#ff0000" }, face: "web-react" }]);
    expect(sent("prefs.set")).toEqual([{ scheme: "dark", "a.marks": true }]);
  });

  it("compares a pasted look with what is on screen, not only with what is saved", async () => {
    show();
    await ready();
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    await paste(look({ scheme: "light", settings: { "a.marks": false } }));
    expect(within(await preview()).getByRole("listitem").textContent).toBe("Show marks: Yes → changes to No");
  });

  it("copy then paste gives no changes, and the copy holds only what Madar uses", async () => {
    overrides = { blur: 4, r: 9, "light:primary": "#112233" };
    const u = user();
    show();
    await ready();
    await u.click(screen.getByRole("button", { name: "Copy as JSON" }));
    const text = await navigator.clipboard.readText();
    expect(JSON.parse(text)).toEqual({ format: "look/2", theme: "shadcn", scheme: "light", overrides: { r: 9, "light:primary": "#112233" }, settings: { "a.marks": false } });
    await paste(text, u);
    const box = await preview();
    expect(within(box).queryAllByRole("listitem")).toEqual([]);
    expect(within(box).getByText("Nothing will change.")).toBeTruthy();
  });

  it("shows the copy to take by hand when the clipboard is refused", async () => {
    const u = user();
    show();
    await ready();
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValueOnce(new Error("no"));
    await u.click(screen.getByRole("button", { name: "Copy as JSON" }));
    expect((await screen.findByRole("textbox", { name: "Copy this text" }) as HTMLTextAreaElement).value).toContain("look/2");
  });

  it("says when a text is not a look, or could not be checked", async () => {
    next["appearance.preview"] = [refusal("this text is not a look", "appearance.not_a_look"), refusal("the server is busy")];
    show();
    await ready();
    await paste("hello");
    expect((await screen.findByRole("alert")).textContent).toBe("That is not a look.");
    await press("Show changes");
    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("This look could not be checked: the server is busy"));
  });

  it("shows a slow check, asks once however often pressed, and ignores an answer for older text", async () => {
    const waiting: ((v: unknown) => void)[] = [];
    const slow = () => new Promise((res) => waiting.push(res));
    next["appearance.preview"] = [slow, slow];
    show();
    await ready();
    await paste("one");
    expect(screen.getByRole("status").textContent).toBe("Checking…");
    await userEvent.dblClick(screen.getByRole("button", { name: "Show changes" }));
    expect(sent("appearance.preview")).toHaveLength(1);
    await userEvent.type(screen.getByRole("textbox", { name: "Paste a look…" }), "2");
    await press("Show changes");
    await act(async () => waiting[0]!({ overrides: { r: 1 }, settings: {}, changes: [], left_out: [] }));
    expect(screen.queryByRole("region", { name: "What will change" })).toBeNull();
    await act(async () => waiting[1]!({ overrides: { r: 2 }, settings: {}, changes: [], left_out: [] }));
    expect((await preview()).textContent).toContain("changes to 2");
  });

  it("a save refused because a part got locked keeps the draft, says why and reads the lock again", async () => {
    show();
    await ready();
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    await userEvent.click(screen.getByRole("combobox", { name: "Contrast" }));
    await userEvent.click(await screen.findByRole("option", { name: "Stronger" }));
    next["appearance.save"] = [refusal("contrast is locked", "appearance.locked")];
    const asked = sent("appearance.schema").length;
    await press("Save");
    expect((await screen.findByRole("alert")).textContent).toBe("Not saved: the owner has locked part of the look.");
    await waitFor(() => expect(sent("appearance.schema").length).toBeGreaterThan(asked));
    expect(closed).not.toHaveBeenCalled();
    expect(sent("prefs.set")).toEqual([]);
    expect(screen.getByRole("combobox", { name: "Contrast" }).textContent).toContain("Stronger");
    expect(screen.getByRole("checkbox", { name: "Show marks" }).getAttribute("aria-checked")).toBe("true");
  });

  it("when prefs.set is refused, saves the earlier overrides again and says so", async () => {
    overrides = { r: 9 };
    show();
    await ready();
    await press("Reset to preset");
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    next["prefs.set"] = [refusal("a.marks is locked")];
    await press("Save");
    expect((await screen.findByRole("alert")).textContent).toBe("Not saved: a.marks is locked. Your earlier look is back.");
    expect(sent("appearance.save").map((s) => s.overrides)).toEqual([{}, { r: 9 }]);
    expect(closed).not.toHaveBeenCalled();
    expect(screen.getByRole("checkbox", { name: "Show marks" }).getAttribute("aria-checked")).toBe("true");
  });

  it("says so too when the earlier look cannot be put back", async () => {
    show();
    await ready();
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    next["prefs.set"] = [refusal("busy")];
    next["appearance.save"] = [(i) => ({ overrides: i.overrides }), refusal("busy")];
    await press("Save");
    expect((await screen.findByRole("alert")).textContent).toBe("Not saved: busy. The earlier look could not be put back: check your look and save again.");
  });

  it("says a refused save even when the window was closed meanwhile", async () => {
    let refuse!: () => void;
    const view = show();
    await ready();
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    next["prefs.set"] = [() => new Promise((_, rej) => { refuse = () => rej(new Error("busy")); })];
    await press("Save");
    await waitFor(() => expect(sent("prefs.set")).toHaveLength(1));
    view.unmount();
    await act(async () => refuse());
    await waitFor(() => expect(toasts).toEqual(["Not saved: busy. Your earlier look is back."]));
    expect(closed).not.toHaveBeenCalled();
  });

  it("saves more than 40 settings in parts, and a refused later part takes the earlier ones back", async () => {
    const many = Array.from({ length: 45 }, (_, i) => `a.n${i}`);
    declared = [...basePrefs(), ...many.map((key) => ({ key, plugin: "@x/a", about: "looks", type: "boolean", label: l(key), default: false, used: true }))];
    mine = { ...mine, ...Object.fromEntries(many.map((k) => [k, false])) };
    next["appearance.preview"] = [() => ({ overrides: {}, settings: Object.fromEntries(many.map((k) => [k, true])), changes: [], left_out: [] })];
    next["prefs.set"] = [(i) => (mine = { ...mine, ...i }), refusal("busy")];
    show();
    await ready();
    await paste("{}");
    await userEvent.click(within(await preview()).getByRole("button", { name: "Use this look" }));
    await press("Save");
    expect((await screen.findByRole("alert")).textContent).toBe("Not saved: busy. Your earlier look is back.");
    expect(sent("prefs.set").map((i) => Object.keys(i).length)).toEqual([40, 5, 40]);
    expect(many.every((k) => mine[k] === false)).toBe(true);
  });

  it("waits for a save still pending from Settings before it writes", async () => {
    let answer!: () => void;
    show();
    await ready();
    next["prefs.set"] = [(i) => new Promise((res) => { answer = () => res((mine = { ...mine, ...i })); })];
    act(() => saverOf(client).save("a.sound", true));
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    await press("Save");
    expect(sent("appearance.save")).toEqual([]);
    await act(async () => answer());
    await waitFor(() => expect(closed).toHaveBeenCalled());
    expect(writes().map((c) => c.op)).toEqual(["prefs.set", "appearance.save", "prefs.set"]);
  });

  /** An answer that waits until the test gives it. */
  function hold(op: string) {
    let answer!: (with_?: (input: Input) => unknown) => void;
    (next[op] ??= []).push((input) => new Promise((res, rej) => {
      answer = (give) => { try { res(give?.(input)); } catch (e) { rej(e as Error); } };
    }));
    return async (give?: (input: Input) => unknown) => { await waitFor(() => expect(answer).toBeTruthy()); await act(async () => answer(give)); };
  }
  const chooseStronger = async () => {
    await userEvent.click(screen.getByRole("combobox", { name: "Contrast" }));
    await userEvent.click(await screen.findByRole("option", { name: "Stronger" }));
  };
  const save = async () => { await press("Save"); await waitFor(() => expect(closed).toHaveBeenCalled()); };
  const overridesSent = () => sent("appearance.save").map((i) => i.overrides);

  it("keeps the stored colours of a lock that ended while the window was open, with nothing edited", async () => {
    items = base().map((i) => ({ ...i, locked: i.key === "primary" }));
    show();
    await ready();
    items = base();
    overrides = { "light:primary": "#112233" };
    await save();
    expect(overridesSent()).toEqual([{ "light:primary": "#112233" }]);
  });

  it("changes only what this person touched when another tab changed the rest", async () => {
    overrides = { r: 5 };
    show();
    await ready();
    await chooseStronger();
    overrides = { r: 9, "light:accent": "#010101" };
    await save();
    expect(overridesSent()).toEqual([{ r: 9, "light:accent": "#010101", contrast: "strong" }]);
  });

  it("an edit made before the fresh read arrives does not write the old look back", async () => {
    overrides = { r: 5 };
    const first = show();
    await ready();
    first.unmount();
    overrides = { r: 9 };
    const read = hold("appearance.get");
    show("en", true);
    await ready();
    await chooseStronger();
    await save();
    expect(overridesSent()).toEqual([{ r: 9, contrast: "strong" }]);
    await read(() => ({ overrides }));
  });

  it("a refused save puts back what was stored at Save, not what was read at opening", async () => {
    overrides = { r: 5 };
    show();
    await ready();
    overrides = { r: 9 };
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    next["prefs.set"] = [refusal("busy")];
    await press("Save");
    await screen.findByRole("alert");
    expect(overridesSent()).toEqual([{ r: 9 }, { r: 9 }]);
  });

  it("does not send a change to a part the owner locked meanwhile, and says so", async () => {
    show();
    await ready();
    await showAll();
    await userEvent.click(screen.getByRole("combobox", { name: "Material" }));
    await userEvent.click(await screen.findByRole("option", { name: "Glass" }));
    await chooseStronger();
    items = base().map((i) => ({ ...i, locked: i.key === "material" }));
    await save();
    expect(overridesSent()).toEqual([{ contrast: "strong" }]);
    expect(toasts).toEqual(["The owner has locked part of the look, so those changes were not saved."]);
  });

  it("writes nothing into the cache when the session ended before the answer came", async () => {
    show();
    await ready();
    await userEvent.click(screen.getByRole("checkbox", { name: "Show marks" }));
    const answer = hold("prefs.set");
    await press("Save");
    await waitFor(() => expect(sent("prefs.set")).toHaveLength(1));
    const before = client.getQueryData(["prefs.get", {}]);
    saverOf(client).forgetSession();
    await answer(() => ({ theme: "another person's" }));
    expect(client.getQueryData(["prefs.get", {}])).toBe(before);
  });

  it("writes nothing into the cache from a late answer while putting settings back", async () => {
    const many = Array.from({ length: 45 }, (_, i) => `a.n${i}`);
    declared = [...basePrefs(), ...many.map((key) => ({ key, plugin: "@x/a", about: "looks", type: "boolean", label: l(key), default: false, used: true }))];
    mine = { ...mine, ...Object.fromEntries(many.map((k) => [k, false])) };
    next["appearance.preview"] = [() => ({ overrides: {}, settings: Object.fromEntries(many.map((k) => [k, true])), changes: [], left_out: [] })];
    show();
    await ready();
    await paste("{}");
    await userEvent.click(within(await preview()).getByRole("button", { name: "Use this look" }));
    next["prefs.set"] = [(i) => (mine = { ...mine, ...i }), refusal("busy")];
    const undo = hold("prefs.set");
    await press("Save");
    await waitFor(() => expect(sent("prefs.set")).toHaveLength(3));
    const before = client.getQueryData(["prefs.get", {}]);
    saverOf(client).forgetSession();
    await undo(() => ({ theme: "another person's" }));
    expect(client.getQueryData(["prefs.get", {}])).toBe(before);
    expect(sent("appearance.save")).toHaveLength(1);
  });

  it("says in plain words that the owner locked the theme during a save, and the next try works", async () => {
    show();
    await ready();
    await press(themes[1]!.name);
    const answer = hold("prefs.set");
    await press("Save");
    await waitFor(() => expect(sent("prefs.set")).toHaveLength(1));
    declared = basePrefs().map((i) => (i.key === "theme" ? { ...i, locked: true } : i));
    await answer(refusal("theme is locked", "prefs.locked"));
    expect((await screen.findByRole("alert")).textContent).toBe("Not saved: the owner has locked part of the look.");
    await waitFor(() => expect(screen.queryByRole("button", { name: themes[1]!.name })).toBeNull());
    await save();
    expect(sent("prefs.set")).toHaveLength(1);
  });

  it("copies no picture and no picture backdrop, which this app does not use", async () => {
    items = [...base(), { key: "texture", group: "look", type: "choice", label: l("Backdrop"), choices: ["none", "media"], used: false }, { key: "backdrop_media", group: "look", type: "id", label: l("Own backdrop"), used: false }];
    overrides = { texture: "media", backdrop_media: "abc", r: 9 };
    const u = user();
    show();
    await ready();
    await u.click(screen.getByRole("button", { name: "Copy as JSON" }));
    expect(JSON.parse(await navigator.clipboard.readText()).overrides).toEqual({ r: 9 });
  });

  it("holds the controls still while a save is on its way", async () => {
    show();
    await ready();
    const marks = screen.getByRole("checkbox", { name: "Show marks" });
    expect(marks.closest("[inert]")).toBeNull();
    const answer = hold("appearance.save");
    await press("Save");
    await waitFor(() => expect(marks.closest("[inert]")).not.toBeNull());
    expect(screen.getByRole("button", { name: themes[1]!.name }).closest("[inert]")).not.toBeNull();
    for (const name of ["Reset to preset", "Paste a look…"]) expect(screen.getByRole("button", { name })).toBeDisabled();
    await answer(refusal("busy"));
    await waitFor(() => expect(marks.closest("[inert]")).toBeNull());
    expect(screen.getByRole("button", { name: "Reset to preset" })).not.toBeDisabled();
  });

  it("does not apply the look again when nothing about it changed", async () => {
    overrides = { r: 9 };
    show();
    await ready();
    await act(async () => {});
    const calls = vi.mocked(apply).mock.calls.length;
    await showAll();
    await showAll();
    expect(vi.mocked(apply).mock.calls.length).toBe(calls);
  });

  it.each([["en", "Save", "Not saved: You are offline. Page text is saved on this device; other changes need a connection."], ["ar", "حفظ", ""]] as const)("says a save without a connection in plain words (%s)", async (lang, button, words) => {
    show(lang);
    await screen.findByRole("button", { name: button });
    next["appearance.get"] = [() => { throw Object.assign(new Error("The server cannot be reached."), { category: "unavailable" }); }];
    await press(button);
    const said = (await screen.findByRole("alert")).textContent!;
    if (words) expect(said).toBe(words);
    else expect(said).toMatch(/^لم يُحفظ: (?!.*[A-Za-z]).+/);
    expect(writes()).toEqual([]);
  });

  it("speaks Arabic", async () => {
    next["appearance.preview"] = [() => ({ overrides: { contrast: "strong" }, settings: {}, changes: [], left_out: [{ key: "a", why: "unknown" }, { key: "b", why: "not_used" }, { key: "c", why: "locked" }, { key: "d", why: "bad_value" }, { key: "e", why: "no_such_theme" }, { key: "f", why: "picture" }] })];
    show("ar");
    await screen.findByRole("button", { name: "حفظ" });
    await press("الصق مظهرًا…");
    await userEvent.type(screen.getByRole("textbox", { name: "الصق مظهرًا…" }), "x");
    await press("اعرض التغييرات");
    const box = await screen.findByRole("region", { name: "ما الذي سيتغيّر" });
    const rows = within(box).getAllByRole("listitem").map((r) => r.textContent!);
    expect(rows[0]).toContain("أقوى");
    for (const row of rows.slice(1)) expect(row.slice(2)).not.toMatch(/[a-z_]/i);
  });

  it.each([["en", "and 10 more"], ["ar", "و10 أخرى"]] as const)("shows at most 50 rows of each list and counts the rest (%s)", async (lang, more) => {
    const rows = Array.from({ length: 60 }, (_, i) => String(i));
    const compare = () => ({ changes: rows.map((i) => ({ key: i, label: "c" + i, from: "a", to: "b" })), leftOut: rows.map((i) => ({ key: i, label: "o" + i, why: "w" })) });
    const u = user();
    render(<I18nProvider lang={lang}><PasteLook compare={compare} onUse={() => undefined} onCancel={() => undefined} /></I18nProvider>);
    await u.click(screen.getByRole("textbox"));
    await u.paste("{}");
    await u.click(screen.getByRole("button", { name: lang === "en" ? "Show changes" : "اعرض التغييرات" }));
    const found = await screen.findByRole("region");
    const lists = within(found).getAllByRole("list");
    for (const list of lists) expect(within(list).getAllByRole("listitem")).toHaveLength(50);
    expect(within(found).getAllByText(more)).toHaveLength(2);
  });
});

