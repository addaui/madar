import { differs, SIG, type Overrides, type Preset } from "@nuah/theme-engine";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import shipped from "../../../../nuah-plugins/crates/nuah-appearance/presets.json";
import contract from "../../contract/offers.json";

// No option without an effect: what the Face says it draws (contract/offers.json, written by the Rust tests) is held against what the
// theme engine changes for an option and what Madar reads of it. It shows that a change is read, not that a person can see it.

interface Token { key: string; type: string; choices?: string[]; min?: number; max?: number; per_scheme?: boolean }
// the signature flags a product does not list are still tokens of a theme, so the engine's own list of them is added
const listed = contract.tokens as Token[];
const tokens: Token[] = [...listed, ...SIG.map((s) => ({ key: `sig.${s}`, type: "bool" })).filter((s) => !listed.some((t) => t.key === s.key))];
const offered = contract.offers.settings as Record<string, true | string[]>;
const presets = (shipped as unknown as { theme: Preset }[]).map((p) => p.theme);

const SRC = join(process.cwd(), "src");
const sources = (readdirSync(SRC, { recursive: true }) as string[])
  .filter((f) => /\.(ts|tsx|css)$/.test(f) && !/\.test\.|\.d\.ts$/.test(f))
  .map((f) => readFileSync(join(SRC, f), "utf8"))
  .join("\n");

/** Does Madar read this CSS variable, `data-*` attribute or `sig-*` class? */
const answered = new Map<string, boolean>();
const reads = (name: string): boolean => answered.get(name) ?? answered.set(name, search(name)).get(name)!;
function search(name: string): boolean {
  if (name.startsWith("--")) return new RegExp(`(var\\(\\s*|\\()${name}(?![\\w-])`).test(sources);
  if (name.startsWith("data-")) {
    const camel = name.slice(5).replace(/-(\w)/g, (_, c: string) => c.toUpperCase());
    return new RegExp(`\\[${name}(?![\\w-])|dataset\\.${camel}\\b`).test(sources);
  }
  return new RegExp(`${name}(?![\\w-])`).test(sources);
}

/** Options whose variable Madar reads but whose change no screen shows. */
const NEVER_SHOWN: Record<string, string> = {
  tt: "--tt styles page headings and the block list's groups, and a later rule sets the case of both",
  "sig.r_tier": "--raised is only the colour `bg-raised`, which nothing uses",
  headface: "`pixel` puts Pixelify Sans into --head, a font Madar does not load, so headings show the system font instead",
};

const values = (t: Token): unknown[] =>
  t.type === "color" ? ["#102030", "#e0d0c0"]
    : t.type === "bool" ? [false, true]
    : t.choices ?? (t.type === "number" || t.type === "number_or_auto" ? [t.min, t.max, ...(t.type === "number_or_auto" ? ["auto"] : [])] : ["one", "two"]);

/** Other choices that switch an option on: opacity means something only for glass, a backdrop's strength only with a backdrop. */
const WITH: Overrides[] = [{}, { material: "glass" }, { material: "glass", glass: "frosted" }, { rcard: "auto" }, { texture: "mesh" }];

/** Whether changing only this option changes something Madar reads, in some shipped theme, scheme and with one of the companions. */
function moves(t: Token, a: unknown, b: unknown): boolean {
  return presets.some((preset) => (["light", "dark"] as const).some((sc) => WITH.some((also) => {
    const key = t.per_scheme ? `${sc}:${t.key}` : t.key;
    return differs(preset, { ...also, [key]: a }, { ...also, [key]: b }, sc).some(reads);
  })));
}

/** Do two values of an option look different anywhere Madar reads? */
const shows = (t: Token, a: unknown, b: unknown): boolean => !(t.key in NEVER_SHOWN) && moves(t, a, b);
/** Does any value look different from the first one (`none`, `off`, the low end)? If none does, none differ from each other either. */
const works = (t: Token): boolean => values(t).slice(1).some((v) => shows(t, values(t)[0], v));

describe("the look options Madar offers", () => {
  it("every offered option changes something Madar reads", () => {
    const dead = Object.keys(offered).filter((key) => !tokens.some((t) => t.key === key && works(t)));
    expect(dead).toEqual([]);
  });

  it("offers only choices the option declares", () => {
    const unknown = Object.entries(offered).flatMap(([key, how]) =>
      how === true ? [] : how.filter((v) => !tokens.find((t) => t.key === key)?.choices?.includes(v)).map((v) => `${key}: ${v}`));
    expect(unknown).toEqual([]);
  });

  it("every offered choice looks different from every other offered choice", () => {
    const alike = Object.entries(offered).flatMap(([key, how]) => {
      const t = tokens.find((x) => x.key === key);
      const choices = how === true ? t?.choices ?? [] : how;
      return choices.flatMap((a, i) => choices.slice(i + 1).filter((b) => !(t && shows(t, a, b))).map((b) => `${key}: ${a} = ${b}`));
    });
    expect(alike).toEqual([]);
  });

  it("no option that works is hidden", () => {
    const hidden = tokens.filter((t) => !(t.key in offered) && works(t)).map((t) => t.key);
    expect(hidden).toEqual([]);
  });

  // The engine draws its backdrops behind the page, where the page's own background covers them; a stylesheet lets them through by styling
  // [data-backdrop]. `differs` does not see a backdrop's strength or own picture, so all three go by this.
  it("offers the backdrop options only if the page lets a backdrop through", () => {
    for (const key of ["texture", "backdrop_strength", "backdrop_media"]) expect(key in offered, key).toBe(reads("data-backdrop"));
  });
});
