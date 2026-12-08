// scripts/dependabot-update-kind.test.cjs
const test = require("node:test");
const assert = require("node:assert/strict");
const { classify, compareKind } = require("./dependabot-update-kind.cjs");

const LOCK = ["src-tauri/Cargo.lock", "src-tauri/Cargo.toml"];

/** A single-dependency Dependabot commit message; `updateType` null leaves the line out. */
function single(name, from, to, updateType) {
  return [
    `Bump ${name} from ${from} to ${to} in /src-tauri`,
    "",
    `Bumps [${name}](https://github.com/example/${name}) from ${from} to ${to}.`,
    `- [Release notes](https://github.com/example/${name}/releases)`,
    `- [Commits](https://github.com/example/${name}/compare/v${from}...v${to})`,
    "",
    "---",
    "updated-dependencies:",
    `- dependency-name: ${name}`,
    `  dependency-version: ${to}`,
    "  dependency-type: direct:production",
    ...(updateType ? [`  update-type: version-update:semver-${updateType}`] : []),
    "...",
    "",
    "Signed-off-by: dependabot[bot] <support@github.com>",
  ].join("\n");
}

/** A grouped Dependabot commit message; each update is [name, from, to, updateType or null]. */
function grouped(updates) {
  const lines = [
    `Bump the rust-minor-and-patch group across 1 directory with ${updates.length} updates`,
    "",
    `Bumps the rust-minor-and-patch group with ${updates.length} updates in the /src-tauri directory: ` +
      updates.map(([n]) => `[${n}](https://github.com/example/${n})`).join(", ") + ".",
    "",
  ];
  for (const [n, from, to] of updates) {
    lines.push(`Updates \`${n}\` from ${from} to ${to}`, `- [Commits](https://github.com/example/${n}/compare/v${from}...v${to})`, "");
  }
  lines.push("---", "updated-dependencies:");
  for (const [n, , to, type] of updates) {
    lines.push(`- dependency-name: ${n}`, `  dependency-version: ${to}`, "  dependency-type: direct:production");
    if (type) lines.push(`  update-type: version-update:semver-${type}`);
    lines.push("  dependency-group: rust-minor-and-patch");
  }
  lines.push("...", "", "Signed-off-by: dependabot[bot] <support@github.com>");
  return lines.join("\n");
}

test("version update with update-type lines", () => {
  assert.equal(classify([grouped([["serde", "1.0.1", "1.0.2", "patch"], ["regex", "1.11.0", "1.11.1", "patch"]])], LOCK), "patch");
  assert.equal(
    classify([grouped([["serde", "1.0.1", "1.0.2", "patch"], ["tokio", "1.40.0", "1.41.0", "minor"], ["regex", "1.11.0", "1.11.1", "patch"]])], LOCK),
    "minor",
  );
  assert.equal(
    classify([grouped([["serde", "1.0.1", "1.0.2", "patch"], ["zip", "8.6.0", "9.0.5", "major"], ["regex", "1.11.0", "1.11.1", "patch"]])], LOCK),
    "major",
  );
});

test("update-type lines win over the versions", () => {
  // Dependabot's own reading is trusted when it is written down.
  assert.equal(classify([single("tauri", "2.1.0", "2.2.0", "patch")], LOCK), "patch");
});

test("security update without update-type lines", () => {
  assert.equal(classify([single("zip", "8.6.0", "9.0.5", null)], LOCK), "major");
  assert.equal(classify([single("serde_with", "3.17.0", "3.25.0", null)], LOCK), "minor");
  assert.equal(classify([single("serde_json", "1.0.154", "1.0.157", null)], LOCK), "patch");
});

test("pre-1.0 minor is major", () => {
  assert.equal(classify([single("tantivy", "0.38.4", "0.41.0", null)], LOCK), "major");
  assert.equal(classify([single("quick-xml", "0.2.18", "0.2.19", null)], LOCK), "patch");
});

test("grouped update", () => {
  const msg = grouped([
    ["serde", "1.0.1", "1.0.2", null],
    ["tokio", "1.40.0", "1.41.0", null],
    ["regex", "1.11.0", "1.11.1", null],
  ]);
  assert.equal(classify([msg], LOCK), "minor");
  const patches = grouped([
    ["serde", "1.0.1", "1.0.2", null],
    ["regex", "1.11.0", "1.11.1", null],
    ["log", "0.4.20", "0.4.22", null],
  ]);
  assert.equal(classify([patches], LOCK), "patch");
});

test("a dependency of the YAML block without a readable previous version is major", () => {
  const msg = [
    "Bump the npm-minor-and-patch group with 2 updates",
    "",
    "Updates `vite` from 7.0.0 to 7.0.1",
    "",
    "---",
    "updated-dependencies:",
    "- dependency-name: vite",
    "  dependency-version: 7.0.1",
    "- dependency-name: typescript",
    "  dependency-version: 5.9.0",
    "...",
  ].join("\n");
  assert.equal(classify([msg], ["package.json", "package-lock.json"]), "major");
});

test("workflow file", () => {
  assert.equal(classify([single("serde", "1.0.1", "1.0.2", "patch")], [".github/workflows/ci.yml"]), "workflow");
  assert.equal(classify([""], ["src-tauri/Cargo.lock", ".github/workflows/ci.yml"]), "workflow");
});

test("nothing readable is major", () => {
  assert.equal(classify([""], LOCK), "major");
  assert.equal(classify([], []), "major");
});

test("compareKind", () => {
  assert.equal(compareKind("1.2.3", "1.2.4"), "patch");
  assert.equal(compareKind("1.2.3", "1.3.0"), "minor");
  assert.equal(compareKind("1.2.3", "2.0.0"), "major");
  assert.equal(compareKind("0.9.1", "0.10.0"), "major");
  assert.equal(compareKind("1.2.3", "1.2.3-rc1"), "major");
  assert.equal(compareKind("v4", "v5"), "major");
});

test("0.0.x: any change is major", () => {
  // Cargo and npm carets treat every 0.0.x release as incompatible.
  assert.equal(compareKind("0.0.3", "0.0.4"), "major");
});
