// scripts/security-report.test.cjs
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const r = require("./security-report.cjs");
const fx = (n) => fs.readFileSync(path.join(__dirname, "fixtures", "security", n), "utf8");

test("osv: one finding per package and advisory, GHSA preferred as id", () => {
  const f = r.parseOsv(fx("osv.json"));
  assert.equal(f.length, 2);
  assert.equal(f[0].source, "osv");
  assert.equal(f[0].ecosystem, "cargo");
  assert.ok(f[0].aliases.length >= 1);
});
test("osv: missing severity and aliases give unknown and []", () => {
  const f = r.parseOsv(JSON.stringify({ results: [{ packages: [{ package: { name: "x", version: "1", ecosystem: "npm" }, vulnerabilities: [{ id: "GHSA-1" }] }] }] }));
  assert.equal(f[0].severity, "unknown"); assert.deepEqual(f[0].aliases, []); assert.equal(f[0].fixedVersion, null);
});
test("cargo-deny: diagnostics only, lint without crate is (workspace)", () => {
  const f = r.parseCargoDeny(fx("cargo-deny.jsonl"));
  assert.ok(f.some((x) => x.id.startsWith("RUSTSEC-")));
  assert.ok(f.every((x) => x.source === "cargo-deny"));
});
test("npm audit: empty vulnerabilities give []", () => {
  assert.deepEqual(r.parseNpmAudit(JSON.stringify({ vulnerabilities: {} })), []);
});
test("trivy: FixedVersion absent gives null, severity mapped", () => {
  const f = r.parseTrivy(fx("trivy.json"));
  assert.equal(f[0].ecosystem, "debian");
  assert.ok(["critical", "high", "medium", "low", "unknown"].includes(f[0].severity));
});
test("unparsable input throws", () => { assert.throws(() => r.parseOsv("not json")); });
test("merge: same advisory from two scanners is one finding with both sources", () => {
  const a = { source: "osv", id: "GHSA-1", aliases: ["RUSTSEC-2026-0001"], package: "Hyper", ecosystem: "cargo", version: "1.0", fixedVersion: null, severity: "medium", title: "t", url: null };
  const b = { source: "cargo-deny", id: "RUSTSEC-2026-0001", aliases: [], package: "hyper", ecosystem: "cargo", version: "1.0", fixedVersion: "1.1", severity: "high", title: "t", url: "u" };
  const m = r.mergeFindings([[a], [b]]);
  assert.equal(m.length, 1);
  assert.equal(m[0].key, "hyper@GHSA-1");
  assert.deepEqual(m[0].sources.sort(), ["cargo-deny", "osv"]);
  assert.equal(m[0].severity, "high"); assert.equal(m[0].fixedVersion, "1.1"); assert.equal(m[0].url, "u");
});
test("severityOf", () => {
  assert.equal(r.severityOf("MODERATE"), "medium"); assert.equal(r.severityOf("error"), "critical");
  assert.equal(r.severityOf(9.1), "critical"); assert.equal(r.severityOf(undefined), "unknown");
});

test("osv: id, aliases, fix, severity and url of the fixture findings", () => {
  const [rustls, vite] = r.parseOsv(fx("osv.json"));
  assert.equal(rustls.id, "GHSA-qg5g-gv98-5ffh");
  assert.deepEqual(rustls.aliases, ["RUSTSEC-2024-0399"]);
  assert.equal(rustls.package, "rustls"); assert.equal(rustls.version, "0.23.17");
  assert.equal(rustls.fixedVersion, "0.23.18"); assert.equal(rustls.severity, "high");
  assert.equal(rustls.url, "https://osv.dev/vulnerability/GHSA-qg5g-gv98-5ffh");
  assert.equal(vite.ecosystem, "npm"); assert.equal(vite.severity, "medium");
  assert.equal(vite.url, "https://osv.dev/vulnerability/GHSA-vg6x-rcgg-rjx6");
  assert.deepEqual(r.parseOsv(JSON.stringify({ results: [] })), []);
});
test("cargo-deny: advisory id and aliases, (workspace) lint, help and note dropped", () => {
  const f = r.parseCargoDeny(fx("cargo-deny.jsonl"));
  assert.deepEqual(f.map((x) => x.id), ["RUSTSEC-2024-0399", "RUSTSEC-2024-0384", "license-not-encountered"]);
  assert.deepEqual(f[0].aliases, ["GHSA-qg5g-gv98-5ffh"]); assert.deepEqual(f[1].aliases, []);
  assert.equal(f[0].package, "rustls"); assert.equal(f[0].version, "0.23.17");
  assert.equal(f[0].ecosystem, "cargo"); assert.equal(f[0].url, "https://rustsec.org/advisories/RUSTSEC-2024-0399.html");
  assert.equal(f[2].package, "(workspace)"); assert.equal(f[2].version, null); assert.equal(f[2].url, null);
  assert.deepEqual(r.parseCargoDeny(""), []);
});
test("cargo-deny: the policy level is not a severity, a numeric CVSS score is", () => {
  const f = r.parseCargoDeny(fx("cargo-deny.jsonl"));
  assert.ok(f.every((x) => x.severity === "unknown"));
  const line = (cvss) => JSON.stringify({ type: "diagnostic", fields: { severity: "error", code: "vulnerability", message: "m", graphs: [{ Krate: { name: "a", version: "1" } }], advisory: { id: "RUSTSEC-2026-0001", aliases: [], cvss } } });
  assert.equal(r.parseCargoDeny(line(9.8))[0].severity, "critical");
  assert.equal(r.parseCargoDeny(line({ score: 5.3 }))[0].severity, "medium");
});
test("cargo-deny: a stray non-JSON line is skipped, output with no JSON record throws", () => {
  const text = "2026-12-08 WARN fetching advisory database\n" + fx("cargo-deny.jsonl");
  assert.equal(r.parseCargoDeny(text).length, 3);
  assert.throws(() => r.parseCargoDeny("error: failed to load config\n"));
  assert.throws(() => r.parseCargoDeny('{"type":"diagnostic",'));
});
test("cargo-deny: an ERROR log alone is a failed run, with diagnostics it is not fatal", () => {
  const log = JSON.stringify({ type: "log", fields: { timestamp: "2026-12-08T04:00:12Z", level: "ERROR", message: "failed to fetch advisory database" } });
  assert.throws(() => r.parseCargoDeny(log + "\n"), /failed to fetch advisory database/);
  const f = r.parseCargoDeny(log + "\n" + fx("cargo-deny.jsonl"));
  assert.equal(f.length, 3);
  const warn = JSON.stringify({ type: "log", fields: { level: "WARN", message: "advisory database is stale" } });
  assert.deepEqual(r.parseCargoDeny(warn), []);
});
test("error documents throw instead of looking like a clean scan", () => {
  assert.throws(() => r.parseOsv("{}"));
  assert.throws(() => r.parseOsv(JSON.stringify({ results: {} })));
  assert.throws(() => r.parseNpmAudit(JSON.stringify({ error: { code: "ENOLOCK", summary: "This command requires an existing lockfile." } })));
  assert.throws(() => r.parseNpmAudit("{}"));
  assert.throws(() => r.parseNpmAudit(JSON.stringify({ vulnerabilities: [] })));
  assert.throws(() => r.parseTrivy(JSON.stringify({ Results: [] })));
  assert.throws(() => r.parseDependabotPrs(JSON.stringify({ message: "Not Found" })));
  assert.throws(() => r.parseDependabotAlerts(JSON.stringify({ message: "Resource not accessible by integration", status: "403" })));
});
test("npm audit: one finding per advisory, transitive names skipped", () => {
  const f = r.parseNpmAudit(fx("npm-audit.json"));
  assert.deepEqual(f.map((x) => `${x.package} ${x.id}`), ["esbuild GHSA-67mh-4wv8-2f99", "vite GHSA-vg6x-rcgg-rjx6"]);
  assert.equal(f[0].fixedVersion, null); assert.equal(f[1].fixedVersion, "6.1.0");
  assert.equal(f[1].severity, "medium"); assert.equal(f[1].ecosystem, "npm");
  assert.equal(f[1].url, "https://github.com/advisories/GHSA-vg6x-rcgg-rjx6");
});
test("trivy: fields of the fixture findings, results without vulnerabilities skipped", () => {
  const f = r.parseTrivy(fx("trivy.json"));
  assert.equal(f.length, 2);
  assert.equal(f[0].id, "CVE-2024-13176"); assert.equal(f[0].package, "libssl3");
  assert.equal(f[0].fixedVersion, null); assert.equal(f[0].severity, "low");
  assert.equal(f[1].fixedVersion, "2.36-9+deb12u10"); assert.equal(f[1].severity, "medium");
  assert.deepEqual(r.parseTrivy(JSON.stringify({ SchemaVersion: 2 })), []);
});
test("dependabot pull requests: open and merged kept, closed dropped", () => {
  assert.deepEqual(r.parseDependabotPrs(fx("dependabot-prs.json")), [
    { number: 142, title: "Bump rustls from 0.23.17 to 0.23.18 in /src-tauri", url: "https://github.com/baptgb/mbox-viewer/pull/142", state: "open", mergedAt: null },
    { number: 139, title: "Bump vite from 6.0.7 to 6.1.0", url: "https://github.com/baptgb/mbox-viewer/pull/139", state: "merged", mergedAt: "2026-12-05T09:41:02Z" },
  ]);
  assert.deepEqual(r.parseDependabotPrs("[]"), []);
});
test("dependabot alerts: open alerts only, CVE as alias", () => {
  const f = r.parseDependabotAlerts(fx("dependabot-alerts.json"));
  assert.equal(f.length, 2);
  assert.equal(f[0].ecosystem, "cargo"); assert.deepEqual(f[0].aliases, []); assert.equal(f[0].severity, "high");
  assert.equal(f[1].id, "GHSA-vg6x-rcgg-rjx6"); assert.deepEqual(f[1].aliases, ["CVE-2025-24010"]);
  assert.equal(f[0].fixedVersion, "0.23.18");
  assert.equal(f[1].fixedVersion, "6.0.9"); assert.equal(f[1].source, "dependabot");
  assert.deepEqual(r.parseDependabotAlerts("[]"), []);
});
test("merge: the fixtures of three scanners give one rustls finding", () => {
  const m = r.mergeFindings([r.parseCargoDeny(fx("cargo-deny.jsonl")), r.parseOsv(fx("osv.json")), r.parseDependabotAlerts(fx("dependabot-alerts.json"))]);
  const rustls = m.filter((x) => x.package === "rustls");
  assert.equal(rustls.length, 1);
  assert.equal(rustls[0].key, "rustls@GHSA-qg5g-gv98-5ffh");
  assert.deepEqual(rustls[0].sources, ["cargo-deny", "osv", "dependabot"]);
  assert.equal(rustls[0].severity, "high");
  assert.ok(m.some((x) => x.key === "(workspace)@license-not-encountered"));
});
test("severityOf: other spellings and scores", () => {
  assert.equal(r.severityOf("HIGH"), "high"); assert.equal(r.severityOf("7.5"), "high");
  assert.equal(r.severityOf("warning"), "medium"); assert.equal(r.severityOf(4), "medium");
  assert.equal(r.severityOf("note"), "low"); assert.equal(r.severityOf("help"), "unknown");
  assert.equal(r.severityOf("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"), "unknown");
});
