import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../../i18n/i18n";

const asked: Record<string, unknown>[] = [];
const all = Array.from({ length: 501 }, (_, i) => ({ id: `c${i}`, author: "ada", author_display: "Ada", at: 1, body: `Comment ${i}`, parent: null }));

vi.mock("../../api/link", () => ({
  link: {
    call: async (_op: string, input: { limit: number; after?: string }) => {
      asked.push(input);
      const from = input.after ? all.findIndex((c) => c.id === input.after) + 1 : 0;
      const comments = all.slice(from, from + input.limit);
      return { comments, next: from + input.limit < all.length ? comments.at(-1)!.id : null };
    },
  },
}));
vi.mock("../../api/session", async (original) => ({ ...(await original<typeof import("../../api/session")>()), useDescribe: () => ({ who: { subject: "ada" } }), usePrefs: () => ({}) }));

import BlockThread from "./BlockThread";

beforeEach(() => { asked.length = 0; });

describe("the comments on a block", () => {
  it("shows the last comment of a thread longer than one page of the server", async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(<QueryClientProvider client={client}><I18nProvider lang="en"><BlockThread project="p" page="g" block="b" manager={false} onClose={() => undefined} /></I18nProvider></QueryClientProvider>);
    expect(await screen.findByText("Comment 500", {}, { timeout: 5000 })).toBeTruthy();
    expect(screen.getByText("Comment 0")).toBeTruthy();
    expect(asked.map((a) => a.after)).toEqual([undefined, "c499"]);
  });
});
