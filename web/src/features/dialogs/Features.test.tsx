import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Suspense } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider, type Lang } from "../../i18n/i18n";

const calls: { op: string; input: unknown }[] = [];
let failDisable: { reason: string; message: string } | null = null;
let asked: { id: string; needs: string[]; may: string[] }[] | null = null;
let looks: { key: string; group?: string; label: { en: string; ar?: string }; used?: boolean; lockable?: boolean }[] = [];
let ticked: string[] | null = null;
let personal: { key: string; plugin: string; unused_by: string[]; schema: unknown }[] = [];
const l = (en: string, ar?: string) => ({ en, ar });

vi.mock("../../api/link", () => ({
  link: {
    describe: async () => ({ operations: { "appearance.schema": {} }, person_settings: personal }),
    call: async (op: string, input: unknown) => {
      calls.push({ op, input });
      if (op === "appearance.schema") return { items: looks };
      if (op === "features.list") {
        return {
          features: [
            { id: "@nuah/gifs", kind: "plugin", name: "GIFs", description: "Find GIFs", enabled: true, needs: [], provides: [], settings_schema: null, settings: null },
            { id: "@nuah/gifs-giphy", kind: "plugin", name: "GIPHY", description: "GIF source", enabled: false, needs: ["@nuah/gifs"], provides: ["gifs.provider"],
              settings_schema: { properties: { api_key: { type: "string", title: "GIPHY API key", "x-secret": true }, rating: { type: "string", enum: ["g", "pg"], title: "Rating" } } }, settings: null },
            { id: "@nuah/appearance", kind: "plugin", name: "Appearance", description: "", enabled: true, needs: [], provides: [], settings: ticked && { locked: ticked },
              settings_schema: { properties: {
                locked: { type: "array", title: "Locked parts", items: { type: "string", enum: ["theme", "space", "type"], "x-choices": { theme: l("Theme", "السمة"), space: l("Spacing") } } },
                start: { type: "string", title: "Start with", enum: ["g"], "x-choices": { g: l("General", "عام") } },
                default_theme: { type: "string", title: "Theme for a new person" },
                days: { type: "integer", title: "Days to keep" },
              } } },
            { id: "@nuah/theme-elevated", kind: "theme", name: "Elevated", description: "", enabled: true, needs: [], provides: [], settings_schema: null, settings: null },
          ],
          platform: [{ id: "@nuah/link-analyzer", name: "Link analyzer", description: "", enabled: true, reasons: ["needs the capability net"] }],
        };
      }
      if (op === "features.disable" && failDisable && !(input as { cascade?: boolean }).cascade) throw Object.assign(new Error(failDisable.message), failDisable);
      if (op === "features.enable" && asked && !(input as { accept?: unknown }).accept) throw Object.assign(new Error("asks"), { reason: "features.asks", params: { plugins: asked } });
      return { saved: true, restart_required: true };
    },
  },
}));

const { Features } = await import("./Features");

function show(lang: Lang = "en") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}><I18nProvider lang={lang}><Suspense fallback={null}><Features onClose={() => undefined} /></Suspense></I18nProvider></QueryClientProvider>);
}
const card = async (name: string) => (await screen.findByRole("heading", { name })).closest("section")!;

beforeEach(() => { calls.length = 0; failDisable = null; asked = null; looks = []; personal = []; ticked = null; });

describe("the Features page", () => {
  it("shows features as cards, themes not at all, and platform plugins read-only with the reason", async () => {
    show();
    expect(await screen.findByText("GIFs")).toBeTruthy();
    expect(screen.getByText("GIPHY")).toBeTruthy();
    expect(screen.queryByText("Elevated")).toBeNull();
    await userEvent.click(screen.getByText(/Managed by the operator/));
    expect(screen.getByText("needs the capability net")).toBeTruthy();
    expect(screen.queryByRole("switch", { name: "Link analyzer" })).toBeNull();
  });

  it("switching a feature on asks the Core, then offers to start the app again", async () => {
    show();
    await userEvent.click(await screen.findByRole("switch", { name: "GIPHY" }));
    await waitFor(() => expect(calls.some((c) => c.op === "features.enable")).toBe(true));
    expect(calls.find((c) => c.op === "features.enable")!.input).toEqual({ id: "@nuah/gifs-giphy" });
    expect(await screen.findByText(/Start the app again/)).toBeTruthy();
  });

  it("when other features need one, the Core's message is shown and only a confirmation switches them all off", async () => {
    failDisable = { reason: "features.needed_by", message: "@nuah/gifs is needed by @nuah/gifs-giphy." };
    show();
    await userEvent.click(await screen.findByRole("switch", { name: "GIFs" }));
    expect(await screen.findByText(/is needed by/)).toBeTruthy();
    expect(calls.filter((c) => c.op === "features.disable")).toHaveLength(1);
    await userEvent.click(screen.getByRole("button", { name: "Switch all off" }));
    await waitFor(() => expect(calls.filter((c) => c.op === "features.disable")).toHaveLength(2));
    expect(calls.filter((c) => c.op === "features.disable")[1]!.input).toEqual({ id: "@nuah/gifs", cascade: true });
  });

  it("permissions it does not have are shown in words, and only the ones agreed to are given", async () => {
    asked = [{ id: "@nuah/gifs-giphy", needs: ["call:@nuah/gifs:gifs.search"], may: ["event:@nuah/gifs:gifs.used", "net"] }];
    show();
    await userEvent.click(await screen.findByRole("switch", { name: "GIPHY" }));
    expect(await screen.findByText("Use gifs.search of GIFs, with your rights")).toBeTruthy();
    expect(screen.queryByText(/Start the app again/)).toBeNull();
    await userEvent.click(screen.getByRole("checkbox", { name: "Hear about gifs.used from GIFs" }));
    await userEvent.click(screen.getByRole("button", { name: "Allow and switch on" }));
    await waitFor(() => expect(calls.filter((c) => c.op === "features.enable")).toHaveLength(2));
    expect(calls.filter((c) => c.op === "features.enable")[1]!.input).toEqual({ id: "@nuah/gifs-giphy", accept: { "@nuah/gifs-giphy": ["call:@nuah/gifs:gifs.search", "event:@nuah/gifs:gifs.used"] } });
    expect(await screen.findByText(/Start the app again/)).toBeTruthy();
  });

  it("saying no to the permissions changes nothing", async () => {
    asked = [{ id: "@nuah/gifs-giphy", needs: ["net"], may: [] }];
    show();
    await userEvent.click(await screen.findByRole("switch", { name: "GIPHY" }));
    await userEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(calls.filter((c) => c.op === "features.enable")).toHaveLength(1);
  });

  it("a question at the top of the long list is brought to the person who switched something further down, and they go back to it", async () => {
    asked = [{ id: "@nuah/gifs-giphy", needs: ["net"], may: [] }];
    show();
    await userEvent.click(await screen.findByRole("switch", { name: "GIPHY" }));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("alert", { name: "Permissions it asks for" })));
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(document.activeElement).toBe(screen.getByRole("switch", { name: "GIPHY" }));
  });

  it("names on a plugin's card the options Madar does not use, by their labels", async () => {
    personal = [
      { key: "gifs.autoplay", plugin: "@nuah/gifs", unused_by: ["web-react"], schema: { "x-label": l("Play GIFs by themselves") } },
      { key: "gifs.size", plugin: "@nuah/gifs", unused_by: ["other-face"], schema: { "x-label": l("GIF size") } },
    ];
    looks = [{ key: "motion", label: l("Movement", "الحركة"), used: false }, { key: "blur", label: l("Blur"), used: false }, { key: "gap", label: l("Gap"), used: true }];
    show();
    await waitFor(async () => expect((await card("Appearance")).textContent).toContain("Not used in Madar: Movement, Blur"));
    expect((await card("GIFs")).textContent).toContain("Not used in Madar: Play GIFs by themselves");
    expect((await card("GIFs")).textContent).not.toContain("GIF size");
    expect((await card("GIPHY")).textContent).not.toContain("Not used in Madar");
    expect(calls.find((c) => c.op === "appearance.schema")!.input).toEqual({ face: "web-react" });
  });

  it("says nothing when everything is used", async () => {
    looks = [{ key: "gap", label: l("Gap"), used: true }];
    show();
    await screen.findByText("GIFs");
    await waitFor(() => expect(calls.some((c) => c.op === "appearance.schema")).toBe(true));
    expect(screen.queryByText(/Not used in Madar/)).toBeNull();
  });

  it("shows a lock box only where something of this app can be locked, and always the theme's", async () => {
    // space holds nothing this app draws, type only what no lock holds
    looks = [{ key: "gap", group: "space", label: l("Gap"), used: false }, { key: "contrast", group: "type", label: l("Contrast"), used: true, lockable: false }];
    show();
    await screen.findByRole("checkbox", { name: "Theme" });
    await waitFor(() => expect(screen.queryByRole("checkbox", { name: "Spacing" })).toBeNull());
    expect(screen.queryByRole("checkbox", { name: "type" })).toBeNull();
  });

  it("keeps a box that is ticked now, though it locks nothing here, until the settings are saved", async () => {
    looks = [{ key: "gap", group: "space", label: l("Gap"), used: false }];
    ticked = ["space"];
    show();
    const space = await screen.findByRole("checkbox", { name: "Spacing" });
    await waitFor(() => expect(screen.queryByRole("checkbox", { name: "type" })).toBeNull());
    await userEvent.click(space);
    expect(screen.getByRole("checkbox", { name: "Spacing" })).toBe(space);
  });

  it("tick boxes and choices read by their names, in Arabic too, not by their values", async () => {
    looks = [{ key: "motion", label: l("Movement", "الحركة"), used: false }, { key: "gap", group: "space", label: l("Gap"), used: true }, { key: "font", group: "type", label: l("Font"), used: true }];
    show("ar");
    expect(await screen.findByRole("checkbox", { name: "السمة" })).toBeTruthy();
    expect(screen.getByRole("checkbox", { name: "Spacing" })).toBeTruthy();
    expect(screen.getByRole("checkbox", { name: "type" })).toBeTruthy();
    expect(screen.getByRole("combobox", { name: "Start with" }).textContent).toContain("عام");
    expect(await screen.findByText(/غير مستخدم في مدار: الحركة/)).toBeTruthy();
  });

  it("names each text and number field where it can be seen", async () => {
    show();
    for (const name of ["Theme for a new person", "Days to keep"]) expect((await screen.findByText(name)).className).not.toContain("sr-only");
  });
});
