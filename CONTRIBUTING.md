# Contributing to EXJIN

EXJIN is an experimental testing launcher. Stability and reproducible bug fixes take priority over new features. Stutters, crashes and graphics issues are possible; please report them with evidence rather than assuming all hardware behaves the same. Preserve upstream credits and avoid changing graphics defaults without a documented reason.

The most useful contribution is a problem you can reproduce and a change someone else can verify. A good report, independent test or confirmation that a bug is fixed on the latest release can save as much review time as a patch.

## Before you write code

Check the [roadmap](ROADMAP.md), [open issues](https://github.com/Jin990/EXJIN/issues) and [PRs](https://github.com/Jin990/EXJIN/pulls). Report security issues privately following [SECURITY.md](SECURITY.md). If someone has a fix, test it and share the result on that thread. Report bugs with the version, setup and minimum reproduction. Remove personal paths and identifying data from evidence. Never upload saves, proprietary game content, caches or unredacted dumps.

Small, obvious bug fixes can go straight to a PR. For larger changes, link the report or discussion. For new features, substantial design changes and platform support, agree on scope with a maintainer first and link that decision. A measured regression counts as a bug.

## One problem per PR

Include every part needed for that fix, including configuration, translations and recovery paths. Split unrelated cleanup. Credit the original author and link the source when adapting other work. Maintain attribution and license notices even if the original PR is replaced.

Use the [template](.github/pull_request_template.md) for drafts too. Give the steps that failed before, expected behavior, what you observed afterward and what remains untested. A passing test count alone leaves the reviewer guessing.

- For UI changes attach before and after screenshots, or a short recording for motion and timing. Keep these out of the repository.
- For graphics and performance give the GPU, driver, scene, settings, [measurement method](docs/development/performance.md), [cache state and invalidation](docs/development/shader-cache.md). Distinguish a shader validation result from a visible fix.
- For crashes, input and saves give a reproduction and the negative case that must continue to work. Use synthetic save data.
- Run [targeted checks](docs/development/testing.md). Say which checks or hardware were unavailable.

## AI disclosure

We accept work from any model. You own the result. End every PR with a visible `## AI Disclosure` section. If you used AI, identify the implementation model and harness, including delegates that wrote code. Separate review assistance. Use the name the tool actually reports. Never infer authorship from style.

```markdown
## AI Disclosure

- Implementation: GPT-6.3 Astra via Codex
- Review: Claude Opus 5.5 via OpenCode
```

For work with no AI assistance use this instead.

```markdown
## AI Disclosure

No AI assistance used.
```

Repeat the implementation and review bullets for each model involved. For AI review of human code use `- Implementation: Human` with a review line. If your tool hides the model, use `Unknown model via Codex` with your actual harness. Omit unused review lines. An optional `- Human verification: ...` bullet records only checks a person performed. Put automated checks under How to verify.

Disclosure is self-reported. The [offline checks](evals/README.md) exercise formatting with examples. The [verification digest](docs/development/agents.md) is read-only. Maintainers review scope and evidence individually. No PR limits, size labels or automatic disclosure checks are active.

Primary hardware coverage targets NVIDIA RTX and AMD RX 6000+ (upstream recommends 8 GB VRAM; limited earlier owner testing used a 6 GB GPU). Windows is primary; Linux and AMD support remain experimental. Describe the supported portion of a mixed change and identify any hardware you could not verify.

## Release and documentation changes

The [published v0.1.14 beta](https://github.com/Jin990/EXJIN/releases/tag/v0.1.14) has [exact public source](https://github.com/Jin990/EXJIN/tree/7052b8ec69e39a4015767db6c055eb5438fb3f6b) and [successful validation](https://github.com/Jin990/EXJIN/actions/runs/52921233210). It is the latest public release; the tag and all three uploaded asset digests match the successful build. Older public tags v0.1.10–v0.1.13 still require matching-source reconciliation. Create new release tags at the exact built commit, never blindly on main. Check the asset hashes, corresponding source and build inputs, all third-party notices, shader parity and hardware evidence before publishing. Do not rewrite historical tags silently.

For performance reports include requested and effective pacing/streaming/translation/controller modes, actual FG backend and multiplier, native and displayed FPS, scene boundaries, cache state and matched route/settings. Distinguish adapter dedicated VRAM from title-pool usage; disclose timing coverage, dropped spans and startup/shutdown samples. Prefer independent original implementations and document provenance and licensing for any adapted code. Keep the existing GPL license and upstream notices intact.

Keep experimental optimization opt-in until supported by evidence. Do not start unrelated CI or publish releases for documentation-only changes. See [README](README.md) and [CHANGELOG](CHANGELOG.md).
