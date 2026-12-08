// Security report generator: see docs/superpowers/specs/2026-12-08-security-check-design.md
//
// This part turns the JSON of each scanner (cargo-deny, OSV-Scanner, npm audit, Trivy, the
// Dependabot pull requests and alerts) into normalised findings, and merges the same advisory
// seen by several scanners into one. Every parser throws on unparsable JSON and on an error
// document (the expected top-level container absent or of the wrong type), so that the caller
// records a failed scanner instead of a clean scan; inside the container, missing fields are
// tolerated.
//
// The second part compares the merged findings with the previous state (`state.json`) and the
// accepted list (`accepted.json`), renders `README.md` and the monthly journal line, applies the
// journal retention, and runs as the command line of the workflow's report job.
"use strict";

const fs = require("node:fs");
const path = require("node:path");

const SEVERITY_RANK = { unknown: 0, low: 1, medium: 2, high: 3, critical: 4 };

/** The normalised severity of a scanner's label (CRITICAL, MODERATE, error...) or CVSS score. */
function severityOf(value) {
  if (typeof value === "number" || (typeof value === "string" && /^\s*\d+(\.\d+)?\s*$/.test(value))) {
    const score = Number(value);
    if (score >= 9) return "critical";
    if (score >= 7) return "high";
    if (score >= 4) return "medium";
    if (score > 0) return "low";
    return "unknown";
  }
  if (typeof value !== "string") return "unknown";
  switch (value.trim().toLowerCase()) {
    case "critical":
    case "error":
      return "critical";
    case "high":
      return "high";
    case "medium":
    case "moderate":
    case "warning":
      return "medium";
    case "low":
    case "note":
      return "low";
    default:
      return "unknown";
  }
}

function ecosystemOf(value) {
  const v = String(value || "").toLowerCase();
  if (v === "crates.io" || v === "cargo" || v === "rust" || v === "rustbinary" || v === "rust-binary") return "cargo";
  if (v === "npm" || v === "node-pkg" || v === "yarn" || v === "pnpm") return "npm";
  if (v.startsWith("debian")) return "debian";
  return "other";
}

const obj = (v) => (v && typeof v === "object" ? v : {});
const arr = (v) => (Array.isArray(v) ? v : []);
const str = (v) => (typeof v === "string" && v !== "" ? v : null);

function finding(fields) {
  return {
    source: fields.source,
    id: fields.id,
    aliases: fields.aliases || [],
    package: fields.package,
    ecosystem: fields.ecosystem,
    version: fields.version ?? null,
    fixedVersion: fields.fixedVersion ?? null,
    severity: fields.severity,
    title: fields.title,
    url: fields.url ?? null,
  };
}

/**
 * cargo-deny `--format json`: one JSON object per line, only the diagnostics count. A line that
 * is not a JSON object (a stray plain-text line) is skipped, and output made only of such lines
 * throws. A fatal run (advisory database fetch failed, bad deny.toml) prints a
 * `{"type":"log"}` record of level ERROR and no diagnostic: that throws with the log message,
 * while an ERROR log next to diagnostics is not fatal and the diagnostics are kept.
 * cargo-deny's level (error, warning) is a policy level, not the advisory's severity: the
 * severity is `unknown` unless the advisory carries a numeric CVSS score.
 */
function parseCargoDeny(text) {
  const out = [];
  let records = 0;
  let stray = 0;
  let diagnostics = 0;
  let fatal = null;
  for (const line of String(text).split("\n")) {
    if (line.trim() === "") continue;
    if (!line.trimStart().startsWith("{")) {
      stray += 1;
      continue;
    }
    const record = obj(JSON.parse(line));
    records += 1;
    if (record.type === "log") {
      const log = obj(record.fields);
      if (fatal === null && String(log.level || "").toUpperCase() === "ERROR") fatal = str(log.message) || "error";
      continue;
    }
    if (record.type !== "diagnostic") continue;
    diagnostics += 1;
    const f = obj(record.fields);
    const level = String(f.severity || "").toLowerCase();
    if (level !== "error" && level !== "warning") continue;
    const advisory = obj(f.advisory);
    const id = str(advisory.id) || str(f.code) || "(unknown)";
    const cvss = advisory.cvss;
    const krate = obj(obj(arr(f.graphs)[0]).Krate);
    out.push(finding({
      source: "cargo-deny",
      id,
      aliases: arr(advisory.aliases).filter((a) => typeof a === "string" && a !== id),
      package: str(krate.name) || "(workspace)",
      ecosystem: "cargo",
      version: str(krate.version),
      // A CVSS vector string is not a score: severityOf gives unknown for it.
      severity: severityOf(cvss && typeof cvss === "object" ? cvss.score : cvss),
      title: str(f.message) || id,
      url: id.startsWith("RUSTSEC-") ? `https://rustsec.org/advisories/${id}.html` : null,
    }));
  }
  if (stray > 0 && records === 0) throw new Error("cargo-deny: no JSON record in the output");
  if (fatal !== null && diagnostics === 0) throw new Error(`cargo-deny: ${fatal}`);
  return out;
}

/** The first `fixed` event of the ranges that apply to `name`. */
function osvFixedVersion(vuln, name) {
  for (const affected of arr(vuln.affected)) {
    const pkgName = str(obj(affected.package).name);
    if (pkgName && name && pkgName.toLowerCase() !== name.toLowerCase()) continue;
    for (const range of arr(affected.ranges)) {
      for (const event of arr(range.events)) {
        const fixed = str(obj(event).fixed);
        if (fixed) return fixed;
      }
    }
  }
  return null;
}

function osvSeverity(vuln, groups) {
  const label = severityOf(obj(vuln.database_specific).severity);
  if (label !== "unknown") return label;
  for (const s of arr(vuln.severity)) {
    const score = severityOf(obj(s).score);
    if (score !== "unknown") return score;
  }
  // OSV-Scanner groups the aliases of a package and gives their highest CVSS score.
  const group = groups.find((g) => arr(obj(g).ids).includes(vuln.id) || arr(obj(g).aliases).includes(vuln.id));
  return group ? severityOf(group.max_severity) : "unknown";
}

const osvUrl = (id) => `https://osv.dev/vulnerability/${id}`;

/** OSV-Scanner `--format json`: one finding per package and advisory, a GHSA preferred as id. */
function parseOsv(text) {
  const data = obj(JSON.parse(text));
  if (!Array.isArray(data.results)) throw new Error("OSV-Scanner: no results array");
  const out = [];
  for (const result of data.results) {
    for (const entry of arr(obj(result).packages)) {
      const pkg = obj(obj(entry).package);
      const name = str(pkg.name) || "(unknown)";
      const groups = arr(entry.groups);
      const seen = [];
      for (const raw of arr(entry.vulnerabilities)) {
        const vuln = obj(raw);
        const ownId = str(vuln.id);
        if (!ownId) continue;
        const ids = [ownId, ...arr(vuln.aliases).filter((a) => typeof a === "string" && a !== "")];
        // OSV lists the RustSec and GitHub records of one advisory separately; they alias each other.
        const previous = seen.find((s) => ids.some((i) => s.ids.has(i)));
        const id = ids.find((i) => i.startsWith("GHSA-")) || ownId;
        const severity = osvSeverity(vuln, groups);
        if (previous) {
          const f = previous.finding;
          for (const i of ids) previous.ids.add(i);
          if (SEVERITY_RANK[severity] > SEVERITY_RANK[f.severity]) f.severity = severity;
          if (!f.fixedVersion) f.fixedVersion = osvFixedVersion(vuln, name);
          if (!f.id.startsWith("GHSA-") && id.startsWith("GHSA-")) {
            f.id = id;
            f.url = osvUrl(id);
          }
          f.aliases = [...previous.ids].filter((i) => i !== f.id);
          continue;
        }
        const f = finding({
          source: "osv",
          id,
          aliases: [...new Set(ids)].filter((i) => i !== id),
          package: name,
          ecosystem: ecosystemOf(pkg.ecosystem),
          version: str(pkg.version),
          fixedVersion: osvFixedVersion(vuln, name),
          severity,
          title: str(vuln.summary) || id,
          url: osvUrl(id),
        });
        seen.push({ ids: new Set(ids), finding: f });
        out.push(f);
      }
    }
  }
  return out;
}

/** `npm audit --json`: one finding per advisory object in `via` (names of other packages skipped). */
function parseNpmAudit(text) {
  const data = obj(JSON.parse(text));
  if (data.error !== undefined) throw new Error(`npm audit: ${str(obj(data.error).summary) || "error"}`);
  const vulns = data.vulnerabilities;
  if (!vulns || typeof vulns !== "object" || Array.isArray(vulns)) throw new Error("npm audit: no vulnerabilities object");
  const out = [];
  for (const [key, raw] of Object.entries(vulns)) {
    const entry = obj(raw);
    const name = str(entry.name) || key;
    const fix = obj(entry.fixAvailable);
    for (const via of arr(entry.via)) {
      if (!via || typeof via !== "object") continue;
      const url = str(via.url);
      const ghsa = url && /GHSA-[0-9a-z]{4}-[0-9a-z]{4}-[0-9a-z]{4}/i.exec(url);
      const id = ghsa ? ghsa[0] : via.source != null ? String(via.source) : "(unknown)";
      out.push(finding({
        source: "npm-audit",
        id,
        package: name,
        ecosystem: "npm",
        version: null,
        fixedVersion: str(fix.name) === name ? str(fix.version) : null,
        severity: severityOf(via.severity || entry.severity),
        title: str(via.title) || id,
        url,
      }));
    }
  }
  return out;
}

/** Trivy `--format json` on the Docker image. */
function parseTrivy(text) {
  const data = obj(JSON.parse(text));
  if (data.SchemaVersion === undefined) throw new Error("Trivy: no SchemaVersion");
  if (data.Results !== undefined && data.Results !== null && !Array.isArray(data.Results)) {
    throw new Error("Trivy: Results is not an array");
  }
  const out = [];
  for (const raw of arr(data.Results)) {
    const result = obj(raw);
    let ecosystem = ecosystemOf(result.Type);
    if (ecosystem === "other" && /debian/i.test(String(result.Target || ""))) ecosystem = "debian";
    for (const v of arr(result.Vulnerabilities)) {
      const vuln = obj(v);
      const id = str(vuln.VulnerabilityID) || "(unknown)";
      out.push(finding({
        source: "trivy",
        id,
        package: str(vuln.PkgName) || "(unknown)",
        ecosystem,
        version: str(vuln.InstalledVersion),
        fixedVersion: str(vuln.FixedVersion),
        severity: severityOf(vuln.Severity),
        title: str(vuln.Title) || id,
        url: str(vuln.PrimaryURL),
      }));
    }
  }
  return out;
}

/** The top-level array of a `gh` output; an object (`{"message": ...}`) is an error. */
function ghArray(text, what) {
  const data = JSON.parse(text);
  if (!Array.isArray(data)) throw new Error(`${what}: ${str(obj(data).message) || "not an array"}`);
  return data;
}

/** `gh pr list --json number,title,url,state,mergedAt,createdAt`: open and merged pull requests. */
function parseDependabotPrs(text) {
  const out = [];
  for (const raw of ghArray(text, "Dependabot pull requests")) {
    const pr = obj(raw);
    const state = String(pr.state || "").toLowerCase();
    if (state !== "open" && state !== "merged") continue;
    out.push({
      number: Number(pr.number),
      title: str(pr.title) || "",
      url: str(pr.url) || "",
      state,
      mergedAt: state === "merged" ? str(pr.mergedAt) : null,
    });
  }
  return out;
}

/** `gh api repos/OWNER/REPO/dependabot/alerts`: the open alerts. */
function parseDependabotAlerts(text) {
  const out = [];
  for (const raw of ghArray(text, "Dependabot alerts")) {
    const alert = obj(raw);
    if (alert.state != null && alert.state !== "open") continue;
    const advisory = obj(alert.security_advisory);
    const pkg = obj(obj(alert.dependency).package);
    const id = str(advisory.ghsa_id) || str(advisory.cve_id) || `alert-${alert.number}`;
    const cve = str(advisory.cve_id);
    out.push(finding({
      source: "dependabot",
      id,
      aliases: cve && cve !== id ? [cve] : [],
      package: str(pkg.name) || "(unknown)",
      ecosystem: ecosystemOf(pkg.ecosystem),
      version: null,
      fixedVersion: str(obj(obj(alert.security_vulnerability).first_patched_version).identifier),
      severity: severityOf(advisory.severity),
      title: str(advisory.summary) || id,
      url: str(alert.html_url),
    }));
  }
  return out;
}

/** The first GHSA, then RUSTSEC, then CVE identifier of `ids`, or the first one. */
function canonicalId(ids) {
  for (const prefix of ["GHSA-", "RUSTSEC-", "CVE-"]) {
    const hit = ids.find((i) => i.startsWith(prefix));
    if (hit) return hit;
  }
  return ids[0];
}

/**
 * One finding per package and advisory across the scanners. Findings of the same package that
 * share an identifier (id or alias) are one advisory: the union of their sources and aliases,
 * the highest severity, the first non-null version, fixed version and url.
 */
function mergeFindings(lists) {
  const groups = [];
  for (const list of arr(lists)) {
    for (const f of arr(list)) {
      const pkg = String(f.package).toLowerCase();
      const ids = [f.id, ...arr(f.aliases)];
      const matching = groups.filter((g) => g.pkg === pkg && ids.some((i) => g.ids.includes(i)));
      const group = matching[0] || { pkg, ids: [], members: [] };
      if (!matching.length) groups.push(group);
      for (const other of matching.slice(1)) {
        group.ids.push(...other.ids);
        group.members.push(...other.members);
        groups.splice(groups.indexOf(other), 1);
      }
      group.ids.push(...ids);
      group.members.push(f);
    }
  }
  return groups.map((g) => {
    const ids = [...new Set(g.ids)];
    const id = canonicalId(ids);
    const [first] = g.members;
    const pick = (field) => g.members.map((m) => m[field]).find((v) => v != null) ?? null;
    const severity = g.members
      .map((m) => m.severity)
      .reduce((a, b) => ((SEVERITY_RANK[b] ?? 0) > (SEVERITY_RANK[a] ?? 0) ? b : a), "unknown");
    return {
      ...first,
      id,
      aliases: ids.filter((i) => i !== id),
      version: pick("version"),
      fixedVersion: pick("fixedVersion"),
      severity,
      url: pick("url"),
      key: `${g.pkg}@${id}`,
      sources: [...new Set(g.members.map((m) => m.source))],
    };
  });
}

const SCANNERS = [
  { name: "cargo-deny", file: "cargo-deny.jsonl", label: "cargo-deny", parse: parseCargoDeny, source: "cargo-deny" },
  { name: "osv", file: "osv.json", label: "OSV-Scanner", parse: parseOsv, source: "osv" },
  { name: "npm-audit", file: "npm-audit.json", label: "npm audit", parse: parseNpmAudit, source: "npm-audit" },
  { name: "trivy", file: "trivy.json", label: "Trivy", parse: parseTrivy, source: "trivy" },
  { name: "dependabot-prs", file: "dependabot-prs.json", label: "Dependabot pull requests", parse: parseDependabotPrs, source: null },
  { name: "dependabot-alerts", file: "dependabot-alerts.json", label: "Dependabot alerts", parse: parseDependabotAlerts, source: "dependabot" },
];
const SOURCE_LABELS = { "cargo-deny": "cargo-deny", osv: "OSV-Scanner", "npm-audit": "npm audit", trivy: "Trivy", dependabot: "Dependabot" };
const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const DOCS_URL = "https://baptgb.github.io/mbox-viewer/docs/about/security/";
const JOURNAL_HEADER = "| Date | Run | Open | New | Fixed | Note |\n|---|---|---|---|---|---|\n";

/** The content of a file, or null when it does not exist. */
function readText(file) {
  try {
    return fs.readFileSync(file, "utf8");
  } catch (e) {
    if (e.code === "ENOENT") return null;
    throw e;
  }
}

function readJson(file, what) {
  const text = readText(file);
  if (text === null) return null;
  try {
    return JSON.parse(text);
  } catch (e) {
    throw new Error(`${what}: ${e.message}`);
  }
}

/**
 * The scanner outputs of the workflow's work directory. `<name>.status` (written by the workflow)
 * holding `failed` or `skipped` is taken as is; otherwise the output is parsed: `ok` when it
 * parses, `unparsable` when the status file said `ok`, `failed` when there is no status file or
 * no output. `count` is the number of findings, or of open pull requests for `dependabot-prs`.
 */
function loadInputs(dir) {
  const lists = [];
  const scanners = [];
  let prs = [];
  for (const s of SCANNERS) {
    const declared = (readText(path.join(dir, `${s.name}.status`)) || "").trim().toLowerCase();
    const version = (readText(path.join(dir, `${s.name}.version`)) || "").trim().split("\n")[0].trim() || null;
    const status = { name: s.name, status: "ok", count: 0, version };
    scanners.push(status);
    if (declared === "failed" || declared === "skipped") {
      status.status = declared;
      continue;
    }
    const text = readText(path.join(dir, s.file));
    let items;
    try {
      if (text === null) throw new Error("no output");
      items = s.parse(text);
    } catch {
      status.status = text !== null && declared === "ok" ? "unparsable" : "failed";
      continue;
    }
    if (s.name === "dependabot-prs") {
      prs = items;
      status.count = items.filter((pr) => pr.state === "open").length;
    } else {
      lists.push(items);
      status.count = items.length;
    }
  }
  return { findings: mergeFindings(lists), prs, scanners };
}

const bySeverityThenKey = (a, b) => (SEVERITY_RANK[b.severity] ?? 0) - (SEVERITY_RANK[a.severity] ?? 0) || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0);

function splitKey(key) {
  const at = key.lastIndexOf("@");
  return at > 0 ? { package: key.slice(0, at), id: key.slice(at + 1) } : { package: key, id: key };
}

/** A finding of the previous state that only failed scanners reported: kept as it was. */
function carriedOver(key, old, sources) {
  const { package: pkg, id } = splitKey(key);
  return {
    source: sources[0], id, aliases: [], package: pkg, ecosystem: "other", version: null, fixedVersion: null,
    severity: str(old.severity) || "unknown", title: id, url: null, key, sources, carriedOver: true,
  };
}

/**
 * This run's findings against the previous state and the accepted list. An accepted entry
 * counts up to and including its `until` date; after it, the finding is open again and also
 * listed in `expired`. A previous finding that is absent now and that only scanners of
 * `failedScanners` (status failed, unparsable or skipped) reported is carried over instead of
 * fixed. A second run on the date of the previous state compares with the same previous report
 * as the first run of that date: findings first seen that date are new again, and the ones it
 * found fixed are fixed again.
 */
function diffState(previous, findings, accepted, date, failedScanners = []) {
  const prev = obj(previous);
  const rerun = prev.date === date;
  const before = { ...obj(prev.findings) };
  if (rerun) {
    for (const [key, old] of Object.entries(before)) if (obj(old).firstSeen === date) delete before[key];
    for (const f of arr(prev.fixed)) if (str(obj(f).key)) before[f.key] = f;
  }
  const failedSources = arr(failedScanners).map((n) => (SCANNERS.find((s) => s.name === n) || { source: n }).source);
  const current = [...arr(findings)];
  const now = new Set(current.map((f) => f.key));
  const fixed = [];
  for (const [key, raw] of Object.entries(before)) {
    if (now.has(key)) continue;
    const old = obj(raw);
    const sources = arr(old.sources).filter((x) => typeof x === "string");
    if (sources.length && sources.every((x) => failedSources.includes(x))) {
      current.push(carriedOver(key, old, sources));
      continue;
    }
    fixed.push({ key, ...splitKey(key), severity: str(old.severity) || "unknown", firstSeen: str(old.firstSeen) || "unknown", sources });
  }
  const keys = new Set(current.map((f) => f.key));
  const report = {
    date,
    previousDate: str(rerun ? prev.previousDate : prev.date),
    open: [],
    accepted: [],
    expired: [],
    fixed,
    unmatchedAccepted: arr(accepted).map((a) => obj(a).key).filter((k) => !keys.has(k)).sort(),
  };
  const acceptedByKey = new Map(arr(accepted).map((a) => [obj(a).key, obj(a)]));
  for (const f of current) {
    const isNew = !Object.hasOwn(before, f.key);
    const firstSeen = str(obj(before[f.key]).firstSeen) || date;
    const a = acceptedByKey.get(f.key);
    if (a && DATE_RE.test(String(a.until)) && a.until >= date) {
      report.accepted.push({ ...f, firstSeen, isNew, reason: str(a.reason) || "", until: a.until });
      continue;
    }
    if (a) report.expired.push({ ...f, until: String(a.until) });
    report.open.push({ ...f, firstSeen, isNew });
  }
  for (const list of [report.open, report.accepted, report.expired, report.fixed]) list.sort(bySeverityThenKey);
  return report;
}

/**
 * The state to store for the next run: every finding still reported, open or accepted, and
 * what this run found fixed (used by a second run on the same date).
 */
function nextState(report) {
  const findings = {};
  for (const f of [...report.open, ...report.accepted].sort((a, b) => (a.key < b.key ? -1 : 1))) {
    findings[f.key] = { firstSeen: f.firstSeen, severity: f.severity, sources: f.sources };
  }
  const fixed = report.fixed.map((f) => ({ key: f.key, firstSeen: f.firstSeen, severity: f.severity, sources: f.sources }));
  return { date: report.date, previousDate: report.previousDate ?? null, findings, fixed };
}

const countsOf = (report) => ({
  open: report.open.length,
  new: report.open.filter((f) => f.isNew).length,
  fixed: report.fixed.length,
});

/** Throws if the text breaks the repository's writing rule (no em dash). */
function assertAscii(text) {
  if (String(text).includes("\u2014")) throw new Error("generated text holds an em dash (U+2014)");
  return text;
}

/** Text from a scanner, a pull request or accepted.json, made safe for one Markdown table cell. */
const cell = (v) => String(v ?? "").replace(/\u2014/g, "-").replace(/\s+/g, " ").trim().replace(/\|/g, "\\|");
const linkText = (v) => cell(v).replace(/([[\]])/g, "\\$1");
/** The UTC day of an ISO timestamp. */
function day(iso) {
  const d = new Date(String(iso || ""));
  return Number.isNaN(d.getTime()) ? null : d.toISOString().slice(0, 10);
}
/** An http(s) URL that is safe as a Markdown link target, or null. */
const safeUrl = (url) => (typeof url === "string" && /^https?:\/\/[^\s()<>\u2014]+$/.test(url) ? url : null);
const link = (text, url) => (safeUrl(url) ? `[${linkText(text)}](${url})` : cell(text));
function runLink(url) {
  const m = /\/runs\/(\d+)/.exec(url || "") || /(\d+)\/?$/.exec(url || "");
  return link(m ? `run ${m[1]}` : "run", url);
}
const idLink = (f) => link(f.id, /^(GHSA|RUSTSEC|CVE)-/.test(f.id) ? osvUrl(f.id) : f.url);
const prLink = (pr) => link(`#${pr.number} ${pr.title}`, pr.url);
const carriedNote = (f) => `carried over: ${f.sources.map((x) => SOURCE_LABELS[x] || x).join(", ")} failed this run`;
const mergedSince = (prs, previousDate) =>
  prs.filter((pr) => pr.state === "merged" && (!previousDate || (day(pr.mergedAt) || "") >= previousDate));
const scannerLabel = (name) => (SCANNERS.find((s) => s.name === name) || { label: name }).label;

function statusText(s, run) {
  if (s.status === "failed") return `failed, see ${run}`;
  if (s.status === "unparsable") return `output unparsable, see ${run}`;
  return s.status;
}

function severityLine(open) {
  const parts = Object.keys(SEVERITY_RANK)
    .reverse()
    .map((sev) => [sev, open.filter((f) => f.severity === sev).length])
    .filter(([, n]) => n > 0)
    .map(([sev, n]) => `${n} ${sev}`);
  return `Open findings by severity: ${parts.length ? parts.join(", ") : "none"}.`;
}

function dependabotLines(report, meta, run) {
  const lines = [];
  const alerts = meta.scanners.find((s) => s.name === "dependabot-alerts");
  if (alerts && alerts.status === "skipped") {
    lines.push("Dependabot alerts: not read (no token); open Dependabot pull requests are listed below.");
  } else if (alerts && alerts.status !== "ok") {
    lines.push(`Dependabot alerts: could not be read, see ${run}.`);
  } else if (alerts) {
    const open = report.open.filter((f) => f.sources.includes("dependabot")).length;
    lines.push(open
      ? `Dependabot alerts: ${open} open, listed under "Open findings" with the scanner Dependabot.`
      : "Dependabot alerts: none open.");
  }
  if (lines.length) lines.push("");
  const prsScanner = meta.scanners.find((s) => s.name === "dependabot-prs");
  const open = meta.prs.filter((pr) => pr.state === "open");
  if (prsScanner && prsScanner.status !== "ok") lines.push(`Dependabot pull requests: could not be read, see ${run}.`);
  else if (!open.length) lines.push("No open Dependabot pull request.");
  else lines.push("Open Dependabot pull requests:", "", ...open.map((pr) => `- ${prLink(pr)}`));
  return lines;
}

function fixedLines(report, meta) {
  const lines = [];
  const merged = mergedSince(meta.prs, meta.previousDate);
  if (!meta.previousDate) lines.push("This is the first report: there is no previous state to compare with.", "");
  if (merged.length) {
    lines.push("Dependabot pull requests merged:", "", ...merged.map((pr) => `- ${prLink(pr)}, merged on ${day(pr.mergedAt) || "an unknown date"}`), "");
  }
  if (report.fixed.length) {
    lines.push("Findings no longer reported by any scanner:", "", "| Id | Package | Severity | Open since |", "|---|---|---|---|");
    for (const f of report.fixed) lines.push(`| ${idLink(f)} | ${cell(f.package)} | ${cell(f.severity)} | ${cell(f.firstSeen)} |`);
    lines.push("");
  }
  if (!merged.length && !report.fixed.length) lines.push("Nothing fixed since the previous report.", "");
  return lines;
}

/** `docs/security/README.md`: the sections of the design (6.2), in its order. */
function renderReadme(report, meta) {
  const run = runLink(meta.runUrl);
  const L = [
    "# Security check",
    "",
    `Generated by the Security check workflow on ${report.date} (${run}). Nothing here is edited by hand except accepted.json. How the check works: ${DOCS_URL}`,
    "",
    "## Scanners",
    "",
    "| Scanner | Status | Version | Findings |",
    "|---|---|---|---|",
  ];
  for (const s of meta.scanners) {
    const count = s.status !== "ok" ? "not read" : s.name === "dependabot-prs" ? `${s.count} open` : String(s.count);
    L.push(`| ${scannerLabel(s.name)} | ${statusText(s, run)} | ${cell(s.version) || "not recorded"} | ${count} |`);
  }
  L.push("", severityLine(report.open), "", "## Open findings", "");
  if (!report.open.length) L.push("No open finding.");
  else {
    L.push("| Scanner(s) | Id | Package | Version | Severity | Fixed in | Since |", "|---|---|---|---|---|---|---|");
    for (const f of report.open) {
      const expired = report.expired.find((e) => e.key === f.key);
      const since = (f.isNew ? "new" : f.firstSeen) + (f.carriedOver ? `, ${carriedNote(f)}` : "") + (expired ? `, accepted until ${expired.until}, expired` : "");
      const sources = f.sources.map((src) => SOURCE_LABELS[src] || src).join(", ");
      L.push(`| ${sources} | ${idLink(f)} | ${cell(f.package)} | ${cell(f.version) || "unknown"} | ${cell(f.severity)} | ${cell(f.fixedVersion) || "none known"} | ${cell(since)} |`);
    }
  }
  L.push("", "## Dependabot", "", ...dependabotLines(report, meta, run), "");
  L.push(meta.previousDate ? `## Fixed since the previous report (${meta.previousDate})` : "## Fixed since the previous report", "");
  L.push(...fixedLines(report, meta), "## Accepted findings", "");
  if (!report.accepted.length) L.push("No accepted finding.");
  else {
    L.push("| Id | Package | Severity | Reason | Until |", "|---|---|---|---|---|");
    for (const f of report.accepted) {
      const reason = f.reason + (f.carriedOver ? ` (${carriedNote(f)})` : "");
      L.push(`| ${idLink(f)} | ${cell(f.package)} | ${cell(f.severity)} | ${cell(reason)} | ${cell(f.until)} |`);
    }
  }
  if (report.expired.length) {
    L.push("", "Expired acceptances, listed as open again:", "", ...report.expired.map((f) => `- ${idLink(f)} in ${cell(f.package)}, accepted until ${cell(f.until)}`));
  }
  if (report.unmatchedAccepted.length) {
    L.push("", `Accepted entries matching no finding: ${report.unmatchedAccepted.map(cell).join(", ")}.`);
  }
  L.push(
    "",
    "## How to read this report",
    "",
    "Every run rewrites this file and appends one line to the month's file in `journal/`. Journal files older than twelve months are deleted (git keeps their history). `state.json` keeps the date each finding was first seen.",
    "",
    "Open findings have one row per package and advisory, merged across the scanners that report it. Since is `new` for a finding first seen in this run, otherwise the date it was first seen. When a scanner fails, the findings that only it reported are carried over from the previous report (said in Since) instead of being counted as fixed. Severity is the highest one a scanner gave; `unknown` means no scanner gave one (cargo-deny reports a policy level, not a severity).",
    "",
    "Fixed lists the findings of the previous report that no scanner reports any more, whatever removed them, and the Dependabot pull requests merged since then.",
    "",
    'Accepted findings come from `accepted.json`, edited by hand: an array of `{ "key": "package@ID", "reason": "...", "until": "YYYY-MM-DD" }`, where the key is the one of the finding (the package in lower case, then the identifier shown in the Id column). An entry holds up to and including its date; after it, the finding is open again.',
    "",
    "The workflow only reports: it never changes a dependency. Fixes come from Dependabot pull requests or by hand.",
    "",
  );
  return assertAscii(L.join("\n"));
}

/** One line of `journal/YYYY-MM.md`. */
function renderJournalLine(report, meta) {
  const counts = countsOf(report);
  const merged = mergedSince(meta.prs, meta.previousDate).length;
  const notes = [
    ...report.open.filter((f) => f.isNew).map((f) => `new: ${f.id} in ${f.package}`),
    ...(merged ? [`fixed: ${merged} Dependabot PR${merged > 1 ? "s" : ""} merged`] : []),
    ...report.fixed.map((f) => `fixed: ${f.id} in ${f.package}`),
  ];
  const note = notes.length ? notes.slice(0, 3).join("; ") + (notes.length > 3 ? `; and ${notes.length - 3} more` : "") : "no change";
  return assertAscii(`| ${report.date} | ${runLink(meta.runUrl)} | ${counts.open} | ${counts.new} | ${counts.fixed} | ${cell(note)} |`);
}

const monthIndex = (ym) => Number(ym.slice(0, 4)) * 12 + Number(ym.slice(5, 7)) - 1;

/** The journal files whose month is more than twelve months before `date`. */
function oldJournals(outDir, date) {
  const dir = path.join(outDir, "journal");
  let names;
  try {
    names = fs.readdirSync(dir);
  } catch (e) {
    if (e.code === "ENOENT") return [];
    throw e;
  }
  return names
    .filter((n) => /^\d{4}-\d{2}\.md$/.test(n) && monthIndex(date) - monthIndex(n) > 12)
    .sort()
    .map((n) => path.join(dir, n));
}

function applyRetention(outDir, date) {
  const old = oldJournals(outDir, date);
  for (const file of old) fs.rmSync(file);
  return old;
}

function readAccepted(file) {
  const data = readJson(file, "accepted.json");
  if (data === null) return [];
  if (!Array.isArray(data)) throw new Error("accepted.json: not an array");
  for (const e of data) {
    if (!str(obj(e).key) || !DATE_RE.test(String(obj(e).until))) {
      throw new Error(`accepted.json: every entry needs a key and an until date (YYYY-MM-DD): ${JSON.stringify(e)}`);
    }
  }
  return data;
}

/** Reads the inputs and the previous state, writes the report files (nothing with `dryRun`). */
function writeReport({ inputDir, outDir, date, runUrl, dryRun }) {
  const accepted = readAccepted(path.join(outDir, "accepted.json"));
  const previous = readJson(path.join(outDir, "state.json"), "state.json");
  const { findings, prs, scanners } = loadInputs(inputDir);
  const failed = scanners.filter((s) => s.status !== "ok").map((s) => s.name);
  const report = diffState(previous, findings, accepted, date, failed);
  const meta = { runUrl, scanners, prs, previousDate: report.previousDate };
  const readme = renderReadme(report, meta);
  const journalLine = renderJournalLine(report, meta);
  const counts = countsOf(report);
  if (dryRun) return { readme, journalLine, deleted: oldJournals(outDir, date), counts };
  fs.mkdirSync(path.join(outDir, "journal"), { recursive: true });
  fs.writeFileSync(path.join(outDir, "README.md"), readme);
  const month = date.slice(0, 7);
  const journal = path.join(outDir, "journal", `${month}.md`);
  const existing = readText(journal);
  const lines = existing === null ? [`# Security check journal, ${month}`, "", ...JOURNAL_HEADER.trimEnd().split("\n")] : existing.replace(/\n+$/, "").split("\n");
  // A second run on the same date replaces that date's line.
  const same = lines.findIndex((l) => l.startsWith(`| ${date} |`));
  if (same >= 0) lines[same] = journalLine;
  else lines.push(journalLine);
  fs.writeFileSync(journal, `${lines.join("\n")}\n`);
  fs.writeFileSync(path.join(outDir, "state.json"), `${JSON.stringify(nextState(report), null, 2)}\n`);
  return { readme, journalLine, deleted: applyRetention(outDir, date), counts };
}

const USAGE = "usage: node scripts/security-report.cjs --input <dir> --out <dir> --date YYYY-MM-DD --run-url <url> [--dry-run]";

function parseArgs(argv) {
  const names = { "--input": "inputDir", "--out": "outDir", "--date": "date", "--run-url": "runUrl" };
  const opts = { dryRun: false };
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--dry-run") opts.dryRun = true;
    else if (names[argv[i]] && i + 1 < argv.length && !argv[i + 1].startsWith("--")) opts[names[argv[i]]] = argv[(i += 1)];
    else return null;
  }
  if (!opts.inputDir || !opts.outDir || !opts.runUrl || !DATE_RE.test(opts.date || "")) return null;
  return opts;
}

/** The command line; a dry run also prints the README and the journal line before the counts. */
function main(argv) {
  const opts = parseArgs(argv);
  if (!opts) {
    process.stderr.write(`${USAGE}\n`);
    return 1;
  }
  const res = writeReport(opts);
  if (opts.dryRun) process.stdout.write(`${res.readme}\n${res.journalLine}\n\n`);
  process.stdout.write(`open=${res.counts.open} new=${res.counts.new} fixed=${res.counts.fixed}\n`);
  return 0;
}

module.exports = {
  severityOf,
  parseCargoDeny,
  parseOsv,
  parseNpmAudit,
  parseTrivy,
  parseDependabotPrs,
  parseDependabotAlerts,
  mergeFindings,
  loadInputs,
  diffState,
  nextState,
  renderReadme,
  renderJournalLine,
  applyRetention,
  writeReport,
  assertAscii,
};

if (require.main === module) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (e) {
    process.stderr.write(`security-report: ${e.message}\n`);
    process.exitCode = 1;
  }
}
