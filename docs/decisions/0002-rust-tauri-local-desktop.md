# Decision 0002: Rust core, local only, all platforms

**Status:** Accepted. The choice of desktop shell is superseded by [0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md).

**Superseded by:** [0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md) (in part: the shell)

**Related:** [0001](0001-native-agent-loop.md)

## In short

kGraf is a desktop program for macOS, Windows and Linux, written in Rust. It runs on your machine, and there is no hosted version. It can read your whole project and run your build without uploading the project to a kGraf service.

## Context

The code graph has to stay responsive with about ten thousand nodes and live updates. The engine has to parse a whole repository and keep the index fresh on every edit. It also has to run many agents at once and stop any of them for real. The code you most want help with is often the code you can least upload. A local program can read the whole tree, run the build and sit idle at no cost.

## Decision

- A desktop application on macOS, Windows and Linux with its own icon.
- A Rust core. The desktop shell (the program that draws the window) is native Rust too ([0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md)).
- No website, no browser version, no hosted mode.

## Why

Rust gives real parallelism for indexing and a good parsing library (tree-sitter). A local program keeps your code on your machine.

## Options rejected

- **A local server with a browser tab.** Easy to build, but the product should be a program, not one tab among forty. An easy hosted mode is not a benefit, because none is wanted.
- **Electron.** A Node core is the wrong engine for repository-scale parsing and many agents, and each install ships a browser.
- **TypeScript throughout.** Weaker parsing libraries and no real parallel indexing.

## Consequences and limits

- Packaging and signing must be solved on three platforms.
- Sandboxing worker commands must be solved from Rust on three platforms ([0011](0011-sandboxing-per-platform.md)).
- There is no account system, shared state or remote index. Any proposal that needs a service run by kGraf would have to replace this record.
