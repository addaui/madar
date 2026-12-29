import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../../i18n/i18n";

type Row = { id: string; title: { en: string }; account: string; status: string; message: string | null };
let rows: Row[] = [], refuse: string | null = null, has = true, kinds: unknown[] = [];
const calls: { op: string; input: unknown }[] = [];
const KIND = { id: "runs-code", title: { en: "Runs code" }, description: { en: "A place where the code of your pages runs" }, icon: "code", available: true, fields: [
  { key: "address", title: { en: "Address" }, kind: "text", required: true, hint: { en: "Such as runs.example.com" } }, { key: "key", title: { en: "Key" }, kind: "secret", required: true }] };
vi.mock("../../api/link", () => ({
  link: {
    call: async (op: string, input: { id: string }) => {
      calls.push({ op, input });
      if (op === "connections.list") return { connections: rows };
      if (op === "connections.kinds") return { kinds };
      if (op === "connections.connect") {
        if (refuse) throw new Error(refuse);
        rows = [{ id: "c1", title: { en: "Runs code" }, account: "runs.example.com", status: "active", message: null }];
      }
      if (op === "connections.disconnect") rows = rows.filter((r) => r.id !== input.id);
      return {};
    },
  },
}));
vi.mock("../../api/session", () => ({ useHasOp: () => has }));
vi.mock("../../ui/overlays", () => ({ askConfirm: async () => true, toast: () => undefined }));
const { Connections } = await import("./Connections");

function show() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}><I18nProvider lang="en"><Connections /></I18nProvider></QueryClientProvider>);
}
const field = (name: string) => screen.getByLabelText(name) as HTMLInputElement;
async function fill(key: string) {
  fireEvent.click(await screen.findByRole("button", { name: "Connect: Runs code" }));
  fireEvent.change(field("Address"), { target: { value: "runs.example.com" } });
  fireEvent.change(field("Key"), { target: { value: key } });
  fireEvent.click(screen.getByRole("button", { name: "Connect" }));
}
beforeEach(() => { rows = []; refuse = null; has = true; kinds = [KIND]; calls.length = 0; });

describe("connections", () => {
  it("connects_a_place_with_the_fields_it_asks_for_and_removes_it", async () => {
    show();
    await fill("my-key");
    expect(await screen.findByText("runs.example.com")).toBeTruthy();
    expect(screen.getByText("Works")).toBeTruthy();
    expect(calls.find((c) => c.op === "connections.connect")?.input).toEqual({ kind: "runs-code", fields: { address: "runs.example.com", key: "my-key" } });
    expect(document.body.innerHTML).not.toContain("my-key");
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.queryByText("runs.example.com")).toBeNull());
  });

  it("a_key_is_typed_unseen_and_a_refusal_is_said_with_the_fields_kept", async () => {
    refuse = "This key is not accepted there";
    show();
    await fill("wrong");
    expect((await screen.findByRole("alert")).textContent).toContain("This key is not accepted there");
    expect(field("Key").type).toBe("password");
    expect(field("Address").value).toBe("runs.example.com");
  });

  it("one_that_does_not_work_says_why", async () => {
    rows = [{ id: "c1", title: { en: "Runs code" }, account: "runs.example.com", status: "needs_key", message: "It no longer accepts your key" }];
    show();
    expect(await screen.findByText("It no longer accepts your key")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Check" }));
    await waitFor(() => expect(calls.some((c) => c.op === "connections.check")).toBe(true));
  });

  it("nothing_is_shown_where_nothing_can_be_connected", async () => {
    has = false;
    expect(show().container.textContent).toBe("");
    [has, kinds] = [true, []];
    const { container } = show();
    await waitFor(() => expect(calls.some((c) => c.op === "connections.kinds")).toBe(true));
    expect(container.textContent).toBe("");
  });
});
