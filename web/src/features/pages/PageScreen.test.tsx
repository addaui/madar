import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../../i18n/i18n";

let can: string[] | null = [];
const seen: { editor: unknown[]; side: unknown[] } = { editor: [], side: [] };
const PAGE = { id: "k1", rev: 1, title: "Rain", icon: null, body: { type: "doc", content: [] }, settings: {}, tags: [] };
vi.mock("../../api/link", () => ({
  link: { call: async (op: string) => {
    if (op === "projects.get") { if (!can) throw new Error("away"); return { id: "p1", can }; }
    if (op === "knowledge.get" || op === "pages.get") return PAGE;
    return {};
  } },
}));
vi.mock("../../api/session", () => ({ useHasOp: () => false, useDescribe: () => ({ who: { subject: "me", display: "Me" }, operations: {} }), usePrefs: () => ({}) }));
vi.mock("../../app/regions", () => ({ BottomBar: () => null, Topbar: () => null, ContextSidebar: ({ children }: { children: React.ReactNode }) => children }));
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => () => undefined }));
vi.mock("./useLive", () => ({ useLive: () => ({ open: { live: { doc: {} }, presence: {} }, state: "sent", failed: false, generation: 0 }), usePresence: () => [] }));
vi.mock("./PageEditor", () => ({ PageEditor: (p: { editable: boolean }) => { seen.editor.push(p.editable); return <div data-testid="editor" />; } }));
vi.mock("./PageSide", () => ({ PageSide: (p: { writer: boolean }) => { seen.side.push(p.writer); return null; } }));
const { PageHost } = await import("./PageScreen");
const { ownScope, projectScope } = await import("./scope");

const show = async (scope: Parameters<typeof PageHost>[0]["scope"]) => {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={qc}><I18nProvider lang="en"><PageHost id="k1" scope={scope} chrome={false} go={() => undefined} /></I18nProvider></QueryClientProvider>);
  await screen.findByTestId("editor");
};
const title = () => screen.getByRole("textbox", { name: "Title" }) as HTMLInputElement;
beforeEach(() => { can = []; seen.editor.length = 0; seen.side.length = 0; });

describe("who may write a page", () => {
  it("somebody_who_may_only_read_the_page_cannot_change_it_or_run_its_code", async () => {
    can = ["projects.read"];
    await show(projectScope("p1"));
    // never editable, not even for a moment: a block draws its Run button when the page opens
    expect(new Set(seen.editor)).toEqual(new Set([false]));
    expect(new Set(seen.side)).toEqual(new Set([false]));
    expect(title().readOnly).toBe(true);
    expect((screen.getByRole("button", { name: "Choose an icon" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("a_writer_of_the_project_changes_it", async () => {
    can = ["projects.read", "projects.write"];
    await show(projectScope("p1"));
    expect(new Set(seen.editor)).toEqual(new Set([true]));
    expect(new Set(seen.side)).toEqual(new Set([true]));
    expect(title().readOnly).toBe(false);
  });

  it("your_own_page_is_yours_to_change", async () => {
    can = null;
    await show(ownScope("default"));
    expect(new Set(seen.editor)).toEqual(new Set([true]));
  });

  it("when_the_rights_cannot_be_read_the_page_is_only_shown", async () => {
    can = null;
    await show(projectScope("p1"));
    expect(new Set(seen.editor)).toEqual(new Set([false]));
  });
});
