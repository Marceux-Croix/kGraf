# Decision 0061: The Windows MSI is built with `wixl` (msitools)

**Status:** Accepted
**Related:** [decision 0055](0055-reuse-existing-code-before-writing-new-code.md)

## In short

The Windows installer (`.msi`) is built on macOS or Linux with `wixl`, an open-source tool from the `msitools` project. `wixl` only builds the package. None of it is shipped inside kGraf.

## Context

`cargo-dist`, `cargo-packager` and `cargo-wix` all need Microsoft's WiX binaries to make an MSI. Those are native Windows and .NET programs with no macOS or Linux equivalent. `cargo-dist` runs that step on a Windows CI runner.

## Decision

`scripts/package-windows.sh` builds the MSI with `wixl` (LGPL-2.1-or-later), as a subprocess. It always also builds a zip archive. Without `msitools` it says so and ships the zip.

## Why

`wixl` implements the WiX XML format and runs on macOS and Linux. It produces a real MSI, checked with `file` and `msiinfo` for the File, Component, Environment, Upgrade and Shortcut tables.

## Options rejected

- **`cargo-dist`, `cargo-packager`, `cargo-wix`:** need Windows binaries, and current WiX versions are under the Microsoft Reciprocal License or a commercial license.
- **Zip only:** loses Add/Remove Programs, a Start Menu shortcut and the PATH entry.
- **An MIT crate that writes raw MSI tables:** would rebuild what `wixl` already does.
- **Inno Setup:** needs Windows, and its license is not on the accepted list.
- **NSIS:** runs on macOS, but makes a plain `.exe` with no MSI upgrade model. It is the fallback if `wixl` becomes unusable.

## Consequences and limits

`wixl` supports only part of WiX (no bundles, and some version 4 attributes are unknown; architecture is set by a flag). The installer definition stays within that. A Windows build machine would allow `cargo-wix` or `cargo-dist` as well; `wixl` would still work.
