# TODOs

Open items only. Delete an item when it is done (record it in the devlog).

## Before anyone relies on it

- **Run it against the real dome and camera**, on Windows: port list, DTR reset of the board,
  a full run of 50, retake, unplugging the cable in the middle, a dated tethering subfolder.
- **alpha.2 on the user's Windows computer**: alpha.1 did not open there. Read which graphics it uses
  (Help > About, or the log).
- **macOS**: the tests pass in CI (2026-12-24), but nobody has looked at the window on a Mac.
- Install next to a real PTMGenerator2 and check that its preferences are taken over and left alone.
- Compare a `.ptm` from a real capture with PTMGenerator2's for the same photographs. JPEG decoders
  may differ by a level; from identical pixels the files are identical.
- Third-party licence texts for the crates in the binary, before a public release.
- Branch protection on `main` requiring `test`, once CI is green.

## Later

- The user manual: PTMGenerator2's still describes it, apart from the external fitter.
- A stopped run does not save its table, as in PTMGenerator2. Decide whether it should.
- A capture folder that was moved has the old paths in its `image_data.csv`, so its photographs are not found
  (same in PTMGenerator2).
- The fit needs about 2.3 GB for 48 MP photographs. Fitting in strips would lower that.
