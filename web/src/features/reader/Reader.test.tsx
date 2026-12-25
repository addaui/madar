import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const sent: { pin?: string; page?: string }[] = [];
let answer: (input: { pin?: string; page?: string }) => unknown;

vi.mock("../../api/link", () => ({
  link: {
    describe: async () => ({ plugins: [], operations: {}, who: { subject: "" } }),
    call: async (_op: string, input: { pin?: string; page?: string }) => {
      sent.push(input);
      return answer(input);
    },
  },
}));

const { Reader } = await import("./Reader");

const refused = (reason: string, params: unknown = null) => () => { throw Object.assign(new Error(reason), { category: "denied", reason: `shares.${reason}`, params }); };
const opened = () => ({
  share: { id: "S1", kind: "page", title: "Plan", audience: "pin", mode: "live", pass: "pass.abc" },
  tree: [{ id: "p1", title: "One" }, { id: "p2", title: "Two" }], page: null, elements: { kinds: [], runners: [] }, fonts: [],
});

function show() {
  const client = new QueryClient();
  return render(<QueryClientProvider client={client}><Reader share="S1" /></QueryClientProvider>);
}
const type = async (pin: string) => {
  await userEvent.type(await screen.findByLabelText(/PIN/), pin);
  await userEvent.click(screen.getByRole("button", { name: "Open" }));
};

beforeEach(() => { sent.length = 0; sessionStorage.clear(); history.replaceState(null, "", "/share/S1"); });

describe("a reader of a link with a PIN", () => {
  it("is told how long to wait after too many wrong tries, and can try again", async () => {
    answer = (i) => (i.pin ? refused("too_many_tries", { retry_after: 130 })() : refused("pin_required")());
    show();
    await type("12345678");
    expect(await screen.findByText("Too many wrong tries. Try again in 3 min.")).toBeTruthy();
    answer = opened;
    await type("12345678");
    expect((await screen.findAllByRole("link", { name: "Two" })).length).toBeGreaterThan(0);
  });

  it("keeps the pass in place of the PIN and asks with it from then on", async () => {
    answer = (i) => (i.pin ? opened() : refused("pin_required")());
    show();
    await type("12345678");
    await userEvent.click((await screen.findAllByRole("link", { name: "Two" }))[0]!);
    await waitFor(() => expect(sent.at(-1)).toMatchObject({ page: "p2", pin: "pass.abc" }));
    expect(sessionStorage.getItem("madar-share-pin:S1")).toBe("pass.abc");
  });

  it("forgets a wrong PIN, so that coming back to the page is not another try", async () => {
    answer = (i) => (i.pin ? refused("bad_pin")() : refused("pin_required")());
    show();
    await type("12345678");
    expect(await screen.findByText("That PIN is not right.")).toBeTruthy();
    expect(sessionStorage.getItem("madar-share-pin:S1")).toBeNull();
    const before = sent.length;
    window.dispatchEvent(new Event("visibilitychange"));
    await new Promise((r) => setTimeout(r, 50));
    expect(sent.length).toBe(before);
  });
});
