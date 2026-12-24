import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Button, IconButton } from "./Button";
import { Checkbox, Switch } from "./Check";

/**
 * The ring around what the keyboard is on is drawn in one place, `:focus-visible` in styles/app.css, from the look's own `--focus`,
 * `--focus-w` and `--focus-offset`. Tailwind's `outline-none` switches off every outline of the element, also one asked for with
 * `focus-visible:outline-2` beside it, so a control that can have the focus must not carry it.
 */
const files = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap((f) => (f.isDirectory() ? files(join(dir, f.name)) : /\.tsx?$/.test(f.name) && !f.name.includes(".test.") ? [join(dir, f.name)] : []));

describe("the focus ring", () => {
  it("is not switched off on the controls people press and tick", () => {
    render(<><Button>Save</Button><IconButton icon="x" label="Close" /><Checkbox aria-label="Done" /><Switch aria-label="Sound" /></>);
    for (const el of [screen.getByRole("button", { name: "Save" }), screen.getByRole("button", { name: "Close" }), screen.getByRole("checkbox"), screen.getByRole("switch")]) {
      expect(el.className.split(/\s+/)).not.toContain("outline-none");
    }
  });

  it("is never asked for and switched off in one breath", () => {
    const wrong = files("src").flatMap((f) => (readFileSync(f, "utf8").match(/(["'`])(?:(?!\1)[^\n])*\1/g) ?? []).filter((s) => /(^|[\s"'`])outline-none(?=[\s"'`])/.test(s) && /focus-visible\]?:-?outline-/.test(s)).map((s) => `${f}: ${s.slice(0, 80)}`));
    expect(wrong).toEqual([]);
  });

  it("is drawn from the look's own tokens", () => {
    expect(readFileSync("src/styles/app.css", "utf8")).toMatch(/:focus-visible \{ outline: var\(--focus-w\) solid var\(--focus\); outline-offset: var\(--focus-offset\); \}/);
  });
});
