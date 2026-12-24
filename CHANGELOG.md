# Changelog

All notable changes to PTMGenerator3 are recorded here. This file is the single source of
release notes (desktop/packaging-release.md §7). Versions follow SemVer with the pre-1.0
convention: breaking changes bump MINOR.

## [Unreleased]

## [0.1.0-alpha.2] - 2026-12-24

### Fixed

- On Windows the window may not have opened at all. The program now draws with Direct3D 12 or OpenGL
  instead of Vulkan, which crashes in some graphics drivers, and falls back to drawing without the
  graphics card.
- The log says which graphics are being tried, so a driver that crashes leaves a trace.

### Added

- The licences of the libraries in the program are installed with it.

## [0.1.0-alpha.1] - 2026-12-24

First version in Rust, a port of PTMGenerator2.

### Added

- Capture with the dome: all pictures, a retake of selected ones, a test shot, pause and stop.
- The built-in PTM fitter, using all processor cores. From the same pixels its files are identical to PTMGenerator2's.
- English and Korean, changeable without a restart.
- Preferences of PTMGenerator2 are taken over on the first start; PTMGenerator2 keeps its own.
- The dome seen from above: which lamp is on, which shots are taken, left out or missing. Click a
  lamp to select its shot.

### Changed from PTMGenerator2

- A new look, always dark so that the screen does not light the specimen.
- The window stays usable while capturing and fitting, and a fit can be cancelled.
- If the controller stops responding, the run pauses; Continue reconnects and repeats that shot.
- Closing the window during a capture asks first and turns the LEDs off.
- Preferences can be cancelled, and remember a serial port that is not plugged in at the moment.

### Removed

- The option to use an external `PTMfitter.exe`.
