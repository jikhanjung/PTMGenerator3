# PTMGenerator3

Automated Polynomial Texture Mapping capture: lights the 50 LEDs of a dome one at a time, fires
the camera for each, collects the photographs as they arrive, and fits a `.ptm` file from them.

A port of [PTMGenerator2](https://github.com/jikhanjung/PTMGenerator) from Python to Rust. Both can
be installed side by side; PTMGenerator3 takes over the preferences of PTMGenerator2 the first time
it starts and reads its capture folders.

**Status:** alpha. Not yet run against the real dome; use PTMGenerator2 for real work.

## Use

1. Choose the controller's port in **Edit › Preferences**.
2. **Open Folder**: the folder your camera software saves to. A dated subfolder is found by itself.
3. **Take All Pictures**. Uncheck what should not be used; select rows and **Retake Picture** to
   repeat them.
4. **Generate PTM**.

## Build

Install Rust with [rustup](https://rustup.rs); the toolchain version is pinned in
`rust-toolchain.toml`.

```sh
cargo test --workspace
cargo run --release
```

On Linux the window needs `libxkbcommon-x11-0` under X11.

The controller firmware is `PTMController/` in the PTMGenerator repository.

## License

MIT. See `LICENSE`. The bundled font, Pretendard, is under the SIL Open Font License
(`assets/fonts/Pretendard-LICENSE.txt`). The libraries in the Windows program and their licences are in
`licenses/THIRD-PARTY-LICENSES.txt`.
