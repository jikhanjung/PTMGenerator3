# PTMGenerator3

Automates Polynomial Texture Mapping capture for artefact documentation: an Arduino-driven dome
lights 50 LEDs one at a time and fires a camera for each; the application drives that over
serial, waits for each photograph to land on disk, and fits a `.ptm` from them.

A port of [PTMGenerator2](https://github.com/jikhanjung/PTMGenerator) (Python + PyQt5) to
**Rust** with **egui / eframe**. The sibling checkout `../PTMGenerator` is where to read how
something works there; the controller firmware (`PTMController/`) also stays there.
What was decided and why: `devlog/20261223_jikhanjung_001_port_from_ptmgenerator2.md`.

## Layout

- `crates/ptmgenerator3-core/`: everything that needs no window. **No GUI dependency, ever.**
  - `capture_session`: the policy, one tick at a time: settle, poll, retake, give up.
  - `capture_worker`: runs a session on its own thread; takes `Command`s, reports `Event`s.
  - `serial`, `images` (finding and decoding), `capture_table` (`image_data.csv`), `lights`
  - `fit`, `ptm`, `generate`: photographs to `.ptm` and `.lp`
  - `settings`, `preferences`, `paths`, `logging`, `i18n`, `identity`, `build_info`, `self_test`
- `crates/ptmgenerator3/`: the window. `app` (state and layout), `theme` (all colours and
  type), `dome` (the lamps seen from above), `dialogs`, `preview`, `fitting`,
  `self_test` (`--self-test DIR` opens the real window and checks what was drawn).
- `installer/`: Inno Setup template, filled in by `.github/workflows/build.yml`.

## Rules

- **Nothing slow on the window's thread.** The serial port, polling, decoding and the fit have
  their own threads and wake the window with `request_repaint`.
- **A missing shot stays in the table** as `-`,`-`. Rows, LEDs and light directions stay aligned;
  never compact the list.
- **The fit is byte-identical to PTMGenerator2's** for the same decoded images
  (`tests/ptmgenerator2_reference.rs`; `tests/fixtures/make_reference.py` regenerates the expected
  files from its code). A change that breaks this is a decision, not a refactoring.
- **`image_data.csv` is shared with PTMGenerator2**: keep it readable by it.
- **Identifiers** (vendor, app name, bundle id, installer AppId) live in `identity.rs`. They are
  keys: never change them after the first release. The AppId is not PTMGenerator2's, on purpose.
- **Version** lives only in the root `Cargo.toml`; a bump needs a `## [x.y.z]` section in
  `CHANGELOG.md` (tested).
- **Looks** come from `theme.rs`. Always dark and untinted grey: the screen is next to the capture,
  and photographs are judged on it. Amber is light and the one next action, blue is selection.
  Only actions that apply now are shown, and one of them is primary.
- **Graphics** are chosen in `start.rs`, never by the default of wgpu: no Vulkan on Windows. CI has no
  graphics card, so it cannot notice a driver that crashes; try a release on a real computer.
- **Licences**: after a change to `Cargo.lock`, `.github/check-licenses.sh` says whether
  `licenses/THIRD-PARTY-LICENSES.txt` has to be made again, and how.
- This repository is public: no names or details of private projects or servers in the records.
- **Texts**: English in the source, Korean in `i18n.rs`. A test fails on a missing or leftover one.
- `unsafe` is forbidden. No `unwrap`/`expect` outside tests.
- Set `PTMGENERATOR3_CONFIG_DIR` and `PTMGENERATOR3_DATA_DIR` when running it for a trial, or it
  writes to the real preferences and log.

## Checks

```sh
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
xvfb-run -a cargo run -- --self-test /tmp/screens   # the real window; window.png shows it
```

CI runs the tests on Linux, Windows and macOS with the pinned toolchain and the MSRV (1.95, what
eframe needs). `gh workflow run build.yml` makes and tries the Windows installer without
releasing; do that before a tag when anything touching the executable changed.

## Guides and records

- `.guides` is a symlink to `../devdocs/guides`, private and never committed. Start at
  `.guides/desktop/README.md`; how it maps to Rust here is in `docs/desktop-adoption.md`.
- `devlog/`: one entry per meaningful step (`devlog/README.md`). `TODOs.md`: open items only.
- Commit, push and release only when the user asks.
