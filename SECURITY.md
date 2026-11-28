# Security policy

## Reporting a vulnerability

Please report security issues privately to **security@findly.app** (placeholder; replace before launch) or through GitHub's *Report a vulnerability* (private advisory). Do not open public issues for vulnerabilities.

Please include affected version(s), platform, reproduction steps and impact. Do **not** include real personal files; use synthetic samples instead.

We aim to acknowledge reports within 3 business days and to ship a fix or mitigation for high-severity issues within 30 days. We will credit reporters who wish to be credited.

## Supported versions

Only the latest minor release receives security fixes during the 0.x series.

## Scope

In scope:
- The FINDLY desktop app and engine. Examples: malicious files that crash or hang indexing, cause excessive resource use, escape the selected folders, or cause content to be executed or rendered as HTML; IPC commands that reach files outside the index; the update channel; the model download.
- The findly.app website.

Out of scope: issues requiring an already compromised machine or user account; vulnerabilities in third-party apps opened through "Open file" (the OS default application is used).

## Hardening summary

See *Security model* in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). In short: the webview is untrusted and has no filesystem or shell permissions. Commands are typed and validated. Files are opened only by indexed id with containment re-checked. Parsers are bounded and panic-isolated. There is no XML entity expansion. A strict CSP applies, and document text is rendered only as text nodes.
