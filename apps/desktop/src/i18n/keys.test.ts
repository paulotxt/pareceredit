import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import ptBR from "./locales/pt-BR.json";

const SRC = join(dirname(fileURLToPath(import.meta.url)), "..");

/** Every `.ts` and `.tsx` file of the app, tests left out. */
function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return sources(path);
    const code = /\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name);
    return code ? [path] : [];
  });
}

/** `a.b.c` for every text of the file; the plural forms count as one key. */
function leaves(node: unknown, prefix = ""): string[] {
  if (typeof node !== "object" || node === null) return [prefix];
  return Object.entries(node).flatMap(([key, value]) =>
    leaves(value, prefix === "" ? key : `${prefix}.${key}`),
  );
}

/**
 * ADR 0023, item 20: every text of pt-BR.json is used. A key that only a
 * deleted screen read is a text the user never sees, and it hides the ones
 * that are missing (those the type of `t()` already refuses).
 */
describe("the texts of the interface", () => {
  it("are all used by the code", () => {
    const code = sources(SRC)
      .map((path) => readFileSync(path, "utf8"))
      .join("\n");
    // Keys built at run time: t(`errors.${code}`) uses every `errors.*`.
    const dynamic = [...code.matchAll(/`([A-Za-z0-9_.]+)\.\$\{/g)].map((match) => `${match[1]}.`);
    const keys = [
      ...new Set(leaves(ptBR).map((key) => key.replace(/_(zero|one|other|many)$/, ""))),
    ];
    const unused = keys.filter(
      (key) =>
        !code.includes(`"${key}"`) &&
        !code.includes(`'${key}'`) &&
        !code.includes(`\`${key}\``) &&
        !dynamic.some((prefix) => key.startsWith(prefix)),
    );
    expect(unused).toEqual([]);
  });

  it("name every error and every kind of task the backend sends", () => {
    // Comments first, so that a `;` in one does not end a type early.
    const bindings = readFileSync(join(SRC, "bindings.ts"), "utf8").replace(
      /\/\*[\s\S]*?\*\//g,
      "",
    );
    // The members of `export type Name = "a" | "b" | ...;`.
    const members = (name: string): string[] => {
      const start = bindings.indexOf(`export type ${name} =`);
      const end = bindings.indexOf(";", start);
      const body = bindings.slice(start, end);
      return [...body.matchAll(/"([A-Za-z0-9]+)"/g)].map((match) => match[1] ?? "");
    };
    const errors = members("ErrorCode");
    const kinds = members("TaskKind");
    expect(errors.length).toBeGreaterThan(10);
    expect(kinds.length).toBeGreaterThan(5);
    const texts = ptBR as unknown as {
      errors: Record<string, string>;
      tasks: { kind: Record<string, string> };
    };
    for (const code of errors) expect(texts.errors[code], code).toBeTruthy();
    for (const kind of kinds) expect(texts.tasks.kind[kind], kind).toBeTruthy();
  });
});
