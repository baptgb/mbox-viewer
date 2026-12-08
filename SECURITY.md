# Security policy

## Report a vulnerability

Please do not describe a vulnerability in a public issue.

1. If the **Security** tab of the repository offers **Report a vulnerability**, use it. The report
   stays private between you and the maintainer.
2. Otherwise, open an issue that only says you found a security problem, without its details, and
   ask for a private channel. The maintainer, [baptgb](https://github.com/baptgb) on GitHub, answers
   there with a way to send the details privately.

Say which version you use (`mbox-viewer --version`, or the **Updates** tab of Settings in the app),
on which system, and how to reproduce the problem.

## Supported versions

Only the latest release receives security fixes. A fix ships in the next release, listed on the
[releases page](https://github.com/baptgb/mbox-viewer/releases).

## Daily security check

A workflow scans the dependencies and the Docker image every day and publishes its report in
[docs/security](docs/security/README.md). The website explains what it checks and how a finding is
handled: [Security check](https://baptgb.github.io/mbox-viewer/docs/about/security.html).
