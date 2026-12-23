# Quality gates

GitHub secret `CS_ACCESS_TOKEN` authenticates the CodeScene CLI and the CodeScene Cloud project for this repository. The workflow uses CLI 1.0.67, build `2901d618cbb00bcc500cf96f6106db9cfada3edd`. It verifies the Linux download's SHA-256 and checks the binary version. Use the same version for agent and developer checks. [CodeScene CLI reference](https://codescene.io/docs/cli/command-reference.html)

```sh
git add <changed-files>
python3 scripts/ci/codescene.py delta
python3 scripts/ci/codescene.py absolute
```

The two independent Actions jobs use the following evidence.

| Job | Required result |
| --- | --- |
| CodeScene delta | The CLI reports zero regressions. The workflow verifies scope metadata, rejects new or worsened findings, and compares the before and after scores of modified or renamed source files. CodeScene includes fixed and improved findings in its delta report. A score drop also fails when it has no corresponding finding. |
| CodeScene absolute | Every tracked scorable first-party file must exceed 9.75. The repository-wide worst-file score must independently exceed 9.75, which prevents a high-scoring file from compensating for any other file. On `main` and release tags, the CodeScene Cloud project average must also exceed 9.75 and its analysis must match the checked-out revision. |

The goal is 10.0. Both checks fail on missing scores, missing expected files, mismatched delta counts, authentication errors, or analyzer errors. The CodeScene Cloud project is `89645`. When the latest Cloud report is stale, the check requests a project analysis and waits up to four minutes for the matching revision. Create release tags on the `main` commit being packaged so Cloud can analyze the same revision. [CodeScene public API](https://api.codescene.io/v2/docs)

PR checks run against the merge result and base. GitHub withholds repository secrets from fork workflows. Their credential-dependent checks fail closed. A maintainer can review the contribution and run it from a branch in this repository. The workflows do not use a privileged fork-triggered event to execute contributor code with secrets.

## Scope and exclusions

The source inventory includes Rust application and test files, Python scripts, and any other tracked source extension recognized by the pinned CLI. It excludes generated Slint and regenerated Rust scaffolding under `examples/workspace` as listed in the gate script. Cargo build artifacts, packaged output, and Git metadata stay outside the tracked source inventory. The workspace has no vendored source.

CodeScene does not score Slint, shell, YAML, TOML, JSON, Markdown, or binary design and image assets. Slint is checked with the actual compiler and visual regression tests, shell with ShellCheck, workflow YAML with actionlint, Cargo TOML with Cargo, and the plugin manifest with FigCraft's WASM host. The FigCraft fixture is read by the real host in integration tests. Python is analyzed by CodeScene and checked by Python's compiler and integration runs.

## Coverage and dependency checks

Coverage uses LLVM's instrumented line counts for the complete `assets`, `codegen`, `core`, and `figcraft` crate sources. The check requires at least 90% and a report for every source file in those crates. Cargo's formatter and Clippy run on the workspace, and Clippy also checks the WASM guest. The tests exercise deterministic export, Slint compilation, and actual FigCraft plugin import.

Cargo Audit checks both lockfiles against RustSec. Its standard advisory policy fails on vulnerabilities and reports informational advisories. Cargo Deny enforces the documented dependency license policy for both graphs. Slint exceptions are scoped to the pinned dependencies and applicable licenses. The policy does not assign a project license or resolve the terms of public binary redistribution.

## MCP

Trust this repository in your Codex client to load its project configuration. It starts the official CodeHealth MCP server over stdio using `npx --yes @codescene/codehealth-mcp@1.5.28`. For other clients, configure the same command and supply credentials through the client environment or the vendor's OAuth flow. The GitHub secret is available to the CI jobs only. [Official CodeHealth MCP server](https://github.com/codescene-oss/codehealth-mcp)
