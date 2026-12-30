# Decision 0054: A native Rust shell that runs without a GPU

**Status:** Accepted
**Supersedes:** [decision 0002](0002-rust-tauri-local-desktop.md) (the shell choice), [decision 0010](0010-galaxy-ui-stack.md) (the renderer choice)
**Related:** [decision 0052](0052-scheduled-runs-are-in-scope-with-a-background-process.md), [decision 0055](0055-reuse-existing-code-before-writing-new-code.md) (where the galaxy renderer starts from)

## In short

The desktop app is one native Rust program. It contains no web browser component. Its main view, the "galaxy", draws your code as clusters of points. It uses the graphics card when there is one. When there is none, it draws on the processor and tells you.

Words used on this page:

- The **orchestrator** is the agent that plans your request and directs the others.
- An **adapter** is the code that speaks one provider's request format.

## Context

The app has to be light, have its own taskbar icon, run entirely locally, and work on machines with no GPU.

## Decision

- **Window and icon.** `winit` provides the window and taskbar icon. The `tray-icon` crate provides the tray presence that background runs need.
- **Panels.** `egui` draws the orchestrator box, transcripts, search and settings.
- **Galaxy.** A purpose-built instanced renderer draws the graph through `wgpu`, with a server-side, cached, anchored layout.
- **One language.** No web view, no TypeScript, no npm step.
- **GPU optional, and reported.** The app asks `wgpu` for a hardware adapter first, then takes the platform's software fallback. It shows which adapter it got, including when it is a CPU-based one.
- **CPU rendering budget.** In CPU mode the view draws fewer points, as flat dots with no glow. It does not animate when nothing changed. It draws links only for a selection, and groups nodes sooner.
- **Redraw on change only**, so an idle window costs nothing.

## Why

- **No GPU was the deciding factor.** A web view can fall back to drawing 3D on the processor without the app being able to tell. At least one common Linux engine hides the renderer's name. A common Linux workaround for its GPU failures copies every frame through the CPU. One published measurement put the interface process at about 14 percent CPU before and 53 percent after.
- **A web view is not light under a heavy page.** One issue report for a popular web-view framework measured shared memory too. Such an app then used about as much memory as an app that bundles a browser. Its durable advantage is install size.
- **One toolchain** removes drift between a Rust backend and a TypeScript front end.

## Options rejected

An embedded web view (Tauri), and a local server with a browser tab.

## Consequences and limits

- Text-heavy surfaces (rich selection, long markdown, code views) are weaker in `egui` and need extra crates.
- The galaxy renderer is maintained in this repository; web 3D libraries are not available.
- `wgpu` can be slow to start. Its maintainers report 1 to 7 seconds on some systems. An older graphics backend is available as a fallback.
- Software rendering is demonstrated on Linux. It is unverified on macOS and Windows.
- No side-by-side measurement against a web-view shell was run, so memory, install size, cold start and frame time are not compared. Cold-start, idle-CPU and software frame-time targets are not yet measured.
- A surface that `egui` cannot render well, such as rich document editing, could use a web view for that surface alone.
