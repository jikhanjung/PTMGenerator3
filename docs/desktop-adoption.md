# Desktop guidelines → PTMGenerator3 (Rust)

`.guides/desktop/README.md` is written for Python + Qt + PyInstaller. This page maps its
prioritized checklist to this repository and records what is deliberately not done, so a
choice can be told apart from a gap.

| # | Guideline item | In PTMGenerator3 | Status |
|---|---|---|---|
| 1 | Cross-platform CI matrix + headless smoke | `test.yml`: {ubuntu, windows, macos} × {MSRV 1.95, pinned 1.100.1}; the window's tests need no display | ⏳ first run |
| 2 | Lint + tests gating | No `continue-on-error`; clippy `-D warnings`. Branch protection after CI is green | ⏳ protection |
| 3 | One linter/formatter, version-pinned | rustfmt + clippy, pinned by `rust-toolchain.toml` | ✅ |
| 4 | `filterwarnings = error` | Warnings are errors in CI | ✅ |
| 5 | Lockfile + audit | `Cargo.lock` committed, `--locked` in CI, `cargo audit` job | ⏳ first run |
| 6 | Global excepthook | Panic hook in `main.rs`: logs, then shows a message; the capture thread is restarted | ✅ |
| 7 | Coverage gate | Not measured (solo scale) | ⚪ deliberately later |
| 8 | Static type checking | Built into Rust | ✅ n/a |
| 9 | Version single source + consistency test | `[workspace.package] version`; `tests/version.rs` checks the binary and CHANGELOG | ✅ |
| 10 | Packaged-artifact smoke, signing | `build.yml` runs `--self-test` on the .exe and again on what the installer installed | ⏳ first run / signing |
| 11 | Property-based tests for parsers and numerics | `proptest` in the core | ✅ |
| 12 | File locations + installer identity | `paths.rs`, `identity.rs`, new AppId (not PTMGenerator2's) | ✅ |
| 13 | Verify each gate sees what you think | Run once against known-bad input after the first CI run | ⏳ |

## Deliberately not done (solo scale)

- Code signing: deferred, as for PTMGenerator2.
- macOS and Linux packages: the dome's computer runs Windows. CI only keeps the code building there.
- Per-push packaging builds: `build.yml` is started by hand or by a `v*` tag.
