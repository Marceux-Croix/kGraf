# Decision 0055: Reuse existing code before writing new code

**Status:** Accepted
**Related:** [decision 0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md), [decision 0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md), [decision 0061](0061-windows-msi-via-wixl.md)

## In short

Much of kGraf is existing open-source code with a license that permits reuse. New code is written only when a search finds nothing usable, and the reason is recorded. Reused code must meet the same standards as new code, so you get the same checks on both.

## Context

The large areas of the product (agent loop, orchestration, scheduling, native shell, graph renderer, document parsing, sandboxing, packaging) all have mature open-source code. Searching is faster than writing from nothing.

## Decision

- **Search first.** Each area has reuse candidates. A candidate is only a lead. Its license is checked at the source on the day code is taken. The result must pass the same acceptance tests as new code.
- **Take the smallest unit** that covers the work: a crate, a module, or a function ported to Rust.
- **Notices.** A license tool generates `THIRD_PARTY_NOTICES.md` for package dependencies. Some code is copied from repositories that are not published packages. It goes under `third_party/<repo>/`, trimmed to what kGraf calls. An `UPSTREAM` file there names the repository, commit, paths and license. Whole external workspaces are not pulled in by git dependency.
- **License positions.** LibreChat and big-AGI are MIT. Open WebUI carries extra proprietary terms on top of BSD-3-Clause, so nothing is copied or ported from it.
- **Same rules apply.** Reused code is rejected if it bypasses token accounting, degrades silently, or has not been verified against a real running counterpart.
- **Harness-path performance.** Reused code on that path is reviewed and benchmarked before it merges, against measured latency budgets. Rust code already in production use is preferred over a fresh port.
- **The UI is custom.** UI code taken from elsewhere is copied into this tree and edited here. Platform crates (`winit`, `wgpu`, `egui`) stay ordinary dependencies. The galaxy renderer started from a copy of an MIT or Apache-2.0 renderer built for a similar visualization.
- **Build tools are different from reused code.** A tool run at packaging time, with nothing linked into the product, does not need a license on the shipped-code list. The Windows installer builder is one ([decision 0061](0061-windows-msi-via-wixl.md)).

## Options rejected

- **Write everything from the design.** Full control and a small dependency tree, but it repeats solved problems.
- **Adopt one agent framework whole.** A framework that makes the provider calls itself breaks two rules. Every token must go through kGraf's accounting, and provider code must be checked against real servers. Parts are taken where there is no conflict.

## Consequences and limits

If a reused dependency goes unmaintained or changes license, the affected block is pinned, vendored with its notice, or replaced.
