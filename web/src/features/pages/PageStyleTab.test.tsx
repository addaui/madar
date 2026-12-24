import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { Suspense } from "react";
import { expect, it, vi } from "vitest";
import { I18nProvider } from "../../i18n/i18n";

vi.mock("../../api/link", () => ({
  link: { describe: async () => ({ themes: [], operations: {}, who: { subject: "ann" } }), call: async () => ({}) },
}));

const { PageStyleTab } = await import("./PageStyleTab");

it("draws the looks in the app's light or dark, also when that changes while the tab is open", async () => {
  document.documentElement.dataset.scheme = "light";
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><I18nProvider lang="en"><Suspense fallback={null}><PageStyleTab page={{ id: "p", settings: {} } as never} scope={{} as never} writer /></Suspense></I18nProvider></QueryClientProvider>);
  const more = await screen.findByRole("button", { name: "More" });
  const tiles = () => more.parentElement!.innerHTML;
  const light = tiles();
  document.documentElement.dataset.scheme = "dark";
  await waitFor(() => expect(tiles()).not.toBe(light));
});
