# Repository instructions

- Run CodeScene before committing. Stage the complete changes, run `python3 scripts/ci/codescene.py delta` and `python3 scripts/ci/codescene.py absolute`, and review the findings in each affected source file. Use the pinned CodeScene CLI documented in [Quality gates](docs/quality.md).
- Aim for Code Health 10.0. Every analyzed first-party file and the repository metric must be strictly above 9.75. Any drop on a pull request is a regression.
- Refactor for cohesive responsibilities and simple control flow. Preserve behavior with regression tests and rerun CodeScene after significant refactoring.
- Keep CodeScene's standard rules. Changes that hide findings, change exclusions to improve the score, or break up a file without improving its design are unacceptable.
- Run format, Clippy, tests, conversion coverage, dependency audit and license checks, and FigCraft and Slint checks before declaring the work complete. Treat failed or unavailable gates as outstanding.
- Use the official CodeHealth MCP server if the client supports project-scoped MCP. Keep tokens in the environment or sign in through the official server. The MCP review supplements the CI checks.
