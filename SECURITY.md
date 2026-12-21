# Security

scuttler writes a sudoers rule, swaps its own app bundle when it updates, and runs
plugins as you. If you find a way to abuse any of that, or anything else, please report
it privately.

## Reporting a vulnerability

Use GitHub's private vulnerability reporting: open the
[Security tab](https://github.com/mitchmalone/scuttler/security) of this repository and
choose **Report a vulnerability**. The report is visible only to the maintainer until a
fix is published.

Please do not open a public issue, pull request or discussion for a vulnerability.

A useful report says:

- the scuttler version (from Settings, or the release you installed) and the macOS
  version;
- what an attacker can do, and from where (a plugin, a widget, a downloaded file, the
  network, another local user);
- the steps to reproduce, or a proof of concept.

Do not attach your `~/.config/scuttler/config.json` or the logbook: they can hold tokens
and personal paths. Redact what the report does not need.

## Supported versions

Only the latest release is supported. Fixes ship as a new release, not as patches to
older ones; the self-updater and the Homebrew cask both move you to it. The self-updater
in 0.7.0 through 0.9.0 cannot install a release, so update to 0.9.1 by hand once
([docs/releases/v0.9.1.md](docs/releases/v0.9.1.md)).

## What to expect

- An acknowledgement within a week.
- An assessment, and a plan or a reason for declining, once the report is reproduced.
- A fix in a release, credited to you in the release notes and the advisory unless you
  would rather not be named.

scuttler is maintained by one person; these are aims, not guarantees.
