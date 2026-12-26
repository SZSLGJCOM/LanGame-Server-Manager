const assert = require("node:assert/strict");
const test = require("node:test");
require("./helpers/register-configuration-imports.cjs");

const {
  collectConfigurationNavigationAncestors,
  reconcileConfigurationNavigationExpansion,
  toggleConfigurationNavigationExpansion
} = require("../src/views/settings/ConfigurationSectionNavigation.tsx");

function node(id, options = {}) {
  return {
    id,
    title: options.title ?? id,
    order: options.order ?? 0,
    breadcrumb: options.breadcrumb ?? [options.title ?? id],
    items: [],
    children: options.children ?? [],
    actionable: options.actionable ?? false
  };
}

const roots = [
  node("room", { actionable: true }),
  node("world", {
    children: [
      node("rules", { actionable: true }),
      node("breeding", {
        children: [node("imprinting", { actionable: true })]
      })
    ]
  })
];

test("expands every ancestor of the selected configuration section", () => {
  const ancestors = collectConfigurationNavigationAncestors(roots, "imprinting");
  assert.deepEqual([...ancestors], ["world", "breeding"]);
  assert.deepEqual(
    [...reconcileConfigurationNavigationExpansion(roots, new Set(), ancestors)],
    ["world", "breeding"]
  );
});

test("searching another branch discards the previous path", () => {
  const sections = [...roots, node("cluster", { children: [node("master")] })];
  assert.deepEqual([...collectConfigurationNavigationAncestors(sections, "master")], ["cluster"]);
  assert.deepEqual([...collectConfigurationNavigationAncestors(sections, "missing")], []);
  assert.deepEqual([...collectConfigurationNavigationAncestors(sections, "world")], []);
});

test("toggles a branch without changing unrelated expansion state", () => {
  const expanded = new Set(["world", "breeding"]);
  assert.deepEqual(
    [...toggleConfigurationNavigationExpansion(expanded, "world")],
    ["breeding"]
  );
  assert.deepEqual(
    [...toggleConfigurationNavigationExpansion(expanded, "imprinting")],
    ["world", "breeding", "imprinting"]
  );
  assert.deepEqual([...expanded], ["world", "breeding"], "toggle must be immutable");
});

test("drops stale branch ids when a different game hierarchy loads", () => {
  const sections = [node("cluster", { children: [node("master", { actionable: true })] })];
  assert.deepEqual(
    [...reconcileConfigurationNavigationExpansion(
      sections,
      new Set(["world", "breeding"]),
      collectConfigurationNavigationAncestors(sections, "master")
    )],
    ["cluster"]
  );
});
