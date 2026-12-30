import ts from "typescript";
import { expect, it } from "vitest";
import * as rules from "../../../store/generated/PackageRules";

const sources = import.meta.glob<string>(
  [
    "./**/*.{ts,tsx}",
    "../../worldEditor/**/*.{ts,tsx}",
    "../../../pages/WorldEditor.tsx",
    "../../../services/packageEditorService.ts",
    "../../../store/packageEditorTypes.ts",
    "../../match/types.ts",
    "!./**/*.test.{ts,tsx}",
    "!../../worldEditor/**/*.test.{ts,tsx}",
  ],
  { eager: true, query: "?raw", import: "default" },
);

const choices: Set<string>[] = [];
const limits = new Set<number>([rules.RATING_MAX, ...Object.values(rules.WIRE_MAX)]);
for (const values of Object.values(rules)) {
  if (Array.isArray(values)) choices.push(new Set<string>(values));
}
const declarations = new Set(
  Object.keys(rules).map((name) => name.replace(/_/g, "").toLowerCase()),
);

function choiceLiteral(item: ts.Node) {
  if (ts.isLiteralTypeNode(item)) return item.literal;
  if (ts.isObjectLiteralExpression(item)) {
    for (const property of item.properties) {
      if (ts.isPropertyAssignment(property) && property.name.getText() === "value")
        return property.initializer;
    }
  }
  return item;
}

function copiedRules(source: string, path: string) {
  const file = ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true);
  const found: string[] = [];
  function visit(node: ts.Node) {
    const report = () =>
      found.push(`${path}:${file.getLineAndCharacterOfPosition(node.getStart()).line + 1}`);
    if (ts.isEnumDeclaration(node)) report();
    if (ts.isNumericLiteral(node) && limits.has(Number(node.text))) report();
    if (
      ts.isNumericLiteral(node) &&
      Number(node.text) === rules.REPUTATION_MAX &&
      (ts.isCallExpression(node.parent) ||
        ts.isJsxExpression(node.parent) ||
        ts.isVariableDeclaration(node.parent) ||
        ts.isPropertyAssignment(node.parent))
    )
      report();
    if ((ts.isVariableDeclaration(node) || ts.isPropertyAssignment(node)) && node.initializer) {
      const name = node.name.getText();
      const normal = name.replace(/_/g, "").toLowerCase();
      if (
        (declarations.has(normal) && !ts.isCallExpression(node.initializer)) ||
        (/(min|max|limit|bound|ceiling)/i.test(name) &&
          /rating|reputation|wire|attribute|player|team|staff/i.test(name) &&
          ts.isNumericLiteral(node.initializer))
      )
        report();
    }
    if (ts.isArrayLiteralExpression(node) || ts.isUnionTypeNode(node)) {
      if (ts.isPropertyAccessExpression(node.parent) && node.parent.name.text === "includes")
        return;
      const items = ts.isArrayLiteralExpression(node) ? node.elements : node.types;
      const literals = Array.from(items as readonly ts.Node[], choiceLiteral)
        .filter(ts.isStringLiteralLike)
        .map((item) => item.text);
      if (choices.some((values) => literals.filter((item) => values.has(item)).length >= 2))
        report();
    }
    ts.forEachChild(node, visit);
  }
  visit(file);
  return found;
}

/** Given the editor sources, when inspecting declarations, then package
 * choices and limits come from generated modules. */
it("no_package_rule_outside_the_backend", () => {
  expect(Object.keys(sources).some((path) => path.endsWith("/helpers.ts"))).toBe(true);
  expect(Object.entries(sources).flatMap(([path, source]) => copiedRules(source, path))).toEqual(
    [],
  );
});

/** Given a renamed copy, when a choice list or bound is reintroduced,
 * then changing the declaration style cannot hide it. */
it.each([
  'const choices = ["Coach", "Scout"] as const',
  'type Kind = "patch" | "database"',
  "enum MyRoles { Coach, Scout }",
  "const maxRating = 100",
  "const MAX_REP = 1000",
  "const limits = { minRating: 1 }",
  "const bounds = { reputation: 1000 }",
  'const options = [{ value: "Scout" }, { value: "Coach" }]',
  "Math.min(99, score)",
  "Math.min(1000, reputation)",
  "export const WIRE_MAX = { u8: 255 }",
])("detects copied package rules in %s", (source) => {
  expect(copiedRules(source, "example.ts")).not.toHaveLength(0);
});

/** Given display logic, when inspecting it, then a position comparison,
 * a page size and a currency divisor are not package declarations. */
it("allows display logic unrelated to the package schema", () => {
  expect(
    copiedRules(
      `const limit = 5; const label = money / 1000;
    const isWide = ["LeftWinger", "RightWinger"].includes(position);`,
      "display.ts",
    ),
  ).toEqual([]);
});
