---
title: Security check
description: A workflow scans the dependencies of Mbox Viewer and its Docker image every day and publishes a dated report. See what it checks and how a finding is handled.
section: about
order: 3
updated: 2026-12-08
related:
  - about/privacy
  - about/build-from-source
  - command-line/docker
faq:
  - q: Does the check change the app I installed?
    a: >-
      No. The check runs on the servers of GitHub. It only reads the lock files of the repository,
      the Dependabot pull requests (and the Dependabot alerts when the maintainer gives the workflow a
      token for them) and the published Docker image. A fix reaches your computer when you install
      the next release.
  - q: Why is a finding still open?
    a: >-
      A finding stays open until the fixed version is merged on `main`. Either no fixed version has
      been published yet ("Fixed in" then says none known), or the update waits in a Dependabot pull
      request or needs a manual change. An accepted finding leaves the open table, and the report
      lists it under "Accepted findings" with its reason and its expiry date.
  - q: Can I run the same checks?
    a: >-
      Yes. The commands are in the workflow file, and the section
      [How do I run the same checks?](#how-do-i-run-the-same-checks) gives them for a terminal. The
      four tools are free and need no account.
  - q: How often does the check run?
    a: >-
      It runs once a day at 05:17 UTC. The maintainer can also start it by hand, and each run on
      `main` adds or replaces the line of its day in the journal.
  - q: Does a finding mean that the app is vulnerable?
    a: >-
      Not always. A finding means that a version in a lock file or in the image matches a published
      advisory. Whether the app uses the affected code is a separate question, which the reason of
      an accepted finding answers.
  - q: Why is the Docker image scanned on its own?
    a: >-
      Its system packages come from the Debian base image, not from the lock files. The executable
      inside it is built from the `Cargo.lock` of the latest release, while cargo-deny and
      OSV-Scanner read the lock file on `main`. A crate fixed on `main` stays in the published image
      until the next release.
  - q: What happens when a scanner fails?
    a: >-
      The report marks that scanner as failed. The findings that only it reported stay in the report
      and are not counted as fixed. The other scanners still run, and the report is still written.
  - q: How do I report a vulnerability?
    a: >-
      Follow the `SECURITY.md` file at the root of the repository. Do not describe the problem in a
      public issue: ask for a private channel first.
---

Every day, a GitHub Actions workflow checks the dependencies of Mbox Viewer and its Docker image
against the public databases of known vulnerabilities. It writes a dated report in the
[docs/security](https://github.com/baptgb/mbox-viewer/tree/main/docs/security) folder of
the repository. The check reads and reports. It never changes a dependency, and it has no access to the
app on your computer.

## What does the check scan?

| Scanner | What it reads | What it reports |
|---|---|---|
| cargo-deny | The Rust dependencies, in `src-tauri/Cargo.lock` | RustSec advisories, yanked and unmaintained crates, licenses outside the allowed list and crates from an unknown source |
| OSV-Scanner | `src-tauri/Cargo.lock` and `package-lock.json` | Known vulnerabilities of the OSV database, which includes the GitHub Advisory Database |
| npm audit | `package-lock.json` | npm advisories for the frontend dependencies |
| Trivy | The published Docker image, `ghcr.io/baptgb/mbox-viewer:latest` | Known vulnerabilities in the operating-system packages of the image. The report lists those of medium severity or higher and counts the others. |
| Dependabot | The pull requests that Dependabot opens on the repository | Its open and merged pull requests, and its open alerts when the maintainer gives the workflow a token for them |

The Rust executable in the Docker image is built from the `Cargo.lock` of the latest release.
cargo-deny and OSV-Scanner read the lock file on `main`, so a crate fixed on `main` stays in the
published image until the next release. Trivy covers what the lock files cannot show, which is the
system packages of the image.

Trivy findings of low or unknown severity are counted, not listed. A line under the open findings
of the report gives their number. These findings are operating-system packages that mostly have no
fix. They are not part of the open, new and fixed counts.

## When does it run?

The workflow runs once a day at 05:17 UTC, and the maintainer can start it by hand at any time.
Only runs on the `main` branch write the report. A pull request that changes the check runs the
scans without committing anything.

## What does the check never do?

- It never changes a dependency. It runs no `cargo update` and no `npm audit fix`, and it commits
  no lock file.
- It never installs or changes anything in the app you use. It runs on the servers of GitHub and
  reads the repository and the public Docker image.
- It never fails because of a finding. A failed run means that the workflow itself is broken.

The workflow downloads the scanners and their databases, and it pulls the public image. It sends
nothing about you or your mail, because it never sees either.

## Where is the report?

| File | What it holds |
|---|---|
| [docs/security/README.md](https://github.com/baptgb/mbox-viewer/blob/main/docs/security/README.md) | Every run on `main` rewrites this file with the current state. It lists each scanner with its status and version, the open findings, the Dependabot pull requests, what was fixed since the previous report and the accepted findings. |
| [docs/security/journal](https://github.com/baptgb/mbox-viewer/tree/main/docs/security/journal) | The journal holds one file per month (`YYYY-MM.md`) with one line per day. Each line gives the counts of open, new and fixed findings and a short note, which says "no change" when nothing changed. |
| [docs/security/accepted.json](https://github.com/baptgb/mbox-viewer/blob/main/docs/security/accepted.json) | It lists the findings that the maintainer accepts. Each one has a reason and an expiry date. The maintainer edits this file by hand, and the workflow never writes it. |

Journal files older than twelve months are deleted, and git keeps their history. The daily line in
the journal shows that the check ran, even on a day when nothing changed.

## How is a finding handled?

1. Dependabot opens a pull request that updates the dependency when a fixed version exists. The CI
   runs the tests on it, and the maintainer reviews and merges it.
2. When Dependabot cannot do it, the maintainer updates the dependency by hand and the same tests
   run.
3. When no fix exists, or the affected code is not used by the app, the maintainer can accept the
   finding in `accepted.json` with a reason and an expiry date. After that date, the finding is open
   again.

The next report lists the finding under "Fixed since the previous report", whatever removed it. The
fix reaches your computer with the next release of Mbox Viewer, and the
[Changelog and releases](/docs/about/changelog) page lists every release.

## How do I run the same checks?

The commands below match the
[workflow file](https://github.com/baptgb/mbox-viewer/blob/main/.github/workflows/security.yml).
They leave out its JSON output options. Run them from a clone of the repository, as described in
[Build from source](/docs/about/build-from-source).

```sh
cargo deny --manifest-path src-tauri/Cargo.toml --config src-tauri/deny.toml check
osv-scanner scan source --lockfile src-tauri/Cargo.lock --lockfile package-lock.json
npm audit
trivy image --scanners vuln ghcr.io/baptgb/mbox-viewer:latest
```

The last command scans the image that [Run Mbox Viewer in Docker](/docs/command-line/docker)
describes. The connections that the app itself can make are listed in
[Privacy and offline use](/docs/about/privacy).
