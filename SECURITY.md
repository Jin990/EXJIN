# Security Policy

EXJIN is experimental software. Automated checks and published SHA-256 digests help establish integrity; they do not establish that a binary is vulnerability-free.

## Reporting a vulnerability

Use the repository's [Security tab](https://github.com/Jin990/EXJIN/security). If **Report a vulnerability** is available, submit a private report. If it is unavailable, use a private contact channel provided by the maintainer on [their GitHub profile](https://github.com/Jin990); if none is listed, open a minimal issue asking for a private contact method without exposing vulnerability details. Do not post exploit instructions, secrets or personal data publicly.

Include the release/build ID, operating system, affected component, expected and observed behavior, minimal reproduction using synthetic data, and sanitized evidence. Please allow maintainers time to investigate and coordinate disclosure. No response-time commitment is implied.

## Versions and downloads

- As of 30 December 2026, v0.1.11 is the current published beta and GitHub Latest regular release; v0.1.10 is the preceding published beta. Neither carries stable gameplay guarantees. Report vulnerabilities with the exact affected build ID.
- Download only from [official releases](https://github.com/Jin990/EXJIN/releases). Match SHA-256 against the same release's checksum file before launching. A checksum is integrity evidence, not a malware scan or signature.
- The v0.1.10 binary hashes match the validated candidate; the existing public source tag does not match the binaries. All three published v0.1.11 assets (installer, portable ZIP and checksum file) match candidate workflow hashes. The v0.1.11 public tag still contains v0.1.9 runtime source; matching source and build inputs are not publicly available from the tag. Corresponding source publication and tag reconciliation are urgent outstanding priorities for the distributed releases.
- Do not paste or execute untrusted commands from issues, comments, installers or third-party sites. Do not upload game files, saves, credentials, private paths, caches, or unredacted crash dumps.
- Keep installations isolated. Local mods and optional third-party runtimes have their own trust and licensing requirements. Report suspicious download links without executing them.

See [LICENSE](LICENSE), [README](README.md), and [contributing guidelines](CONTRIBUTING.md).
