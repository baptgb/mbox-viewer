// Security report generator: see docs/superpowers/specs/2026-12-08-security-check-design.md
//
// This part turns the JSON of each scanner (cargo-deny, OSV-Scanner, npm audit, Trivy, the
// Dependabot pull requests and alerts) into normalised findings, and merges the same advisory
// seen by several scanners into one. Every parser throws on unparsable JSON and on an error
// document (the expected top-level container absent or of the wrong type), so that the caller
// records a failed scanner instead of a clean scan; inside the container, missing fields are
// tolerated.
"use strict";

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

module.exports = {
  severityOf,
  parseCargoDeny,
  parseOsv,
  parseNpmAudit,
  parseTrivy,
  parseDependabotPrs,
  parseDependabotAlerts,
  mergeFindings,
};
