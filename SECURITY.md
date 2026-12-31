# Security Policy

EXJIN is experimental software. Automated checks and published SHA-256 digests help establish integrity; they do not establish that a binary is vulnerability-free.

## Reporting a vulnerability

Use the repository's [Security tab](https://github.com/Jin990/EXJIN/security). If **Report a vulnerability** is available, submit a private report. If it is unavailable, use a private contact channel provided by the maintainer on [their GitHub profile](https://github.com/Jin990); if none is listed, open a minimal issue asking for a private contact method without exposing vulnerability details. Do not post exploit instructions, secrets or personal data publicly.

Include the release/build ID, operating system, affected component, expected and observed behavior, minimal reproduction using synthetic data, and sanitized evidence. Please allow maintainers time to investigate and coordinate disclosure. No response-time commitment is implied.

## Versions and downloads

- As of 31 December 2026, [v0.1.14](https://github.com/Jin990/EXJIN/releases/tag/v0.1.14) is the latest published beta, superseding v0.1.13. It is marked GitHub regular Latest, but remains experimental and carries no stable gameplay or security guarantee. Report vulnerabilities with exact launcher and runtime build IDs.
- Download only from [official releases](https://github.com/Jin990/EXJIN/releases). Match SHA-256 against the same release's checksum file before launching. A checksum is integrity evidence, not a malware scan or signature.
- The three published v0.1.14 asset digests match the successful build and the tag identifies the exact source revision. Verify your downloaded installer, ZIP or checksum file against [the recorded build hashes](README.md#release-checksums-and-source); use the [matching source revision](https://github.com/Jin990/EXJIN/tree/7052b8ec69e39a4015767db6c055eb5438fb3f6b). Older v0.1.10–v0.1.13 public tags still require exact source reconciliation. Do not treat a GitHub Verified commit, build success or SHA-256 as executable code signing or malware certification.
- Do not paste or execute untrusted commands from issues, comments, installers or third-party sites. Do not upload game files, saves, credentials, private paths, caches, or unredacted crash dumps.
- Keep installations isolated. Local mods and optional third-party runtimes have their own trust and licensing requirements. Report suspicious download links without executing them.

See [LICENSE](LICENSE), [README](README.md), and [contributing guidelines](CONTRIBUTING.md).
