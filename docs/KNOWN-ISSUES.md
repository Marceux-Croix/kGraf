# Known issues

kGraf is a work in progress. You will meet bugs and rough edges, and commands, settings and file
formats can change from one version to the next. This page lists the problems we know about, what you
will see, and what you can do. The [roadmap](../ROADMAP.md) lists features that are not finished.

If you meet a problem that is not here, please [report it](../CONTRIBUTING.md#before-you-start).

## Before you rely on it

- **Work on a branch, in a repository you have backed up.** kGraf collects its work on a separate
  branch and changes yours only when you say so. It is still young software.
- **Set a spending limit with your AI provider.** kGraf records what each call used but does not stop
  a run that gets expensive.
- **Read the changes before you land them.** Passing tests show only what your tests check.

A few words used below. The **orchestrator** is the AI model that plans a job. A **worker** is an AI
model that does one task of the plan. A **run** is one job, from your request to the result. A
**route** is one way to reach a model, such as `openai` or `ollama`.

## Not yet proven in real use

These parts are built and pass automated tests, but we have not yet tried them end to end the way you
would use them. Expect problems here first.

- **Starting a run by typing `/run` in the desktop app**, with a real AI provider. Runs from the
  command line have been tried with real providers.
- **Changing a run while it works**, sending a message to one worker, and the app's suggestion to land.
- **Scheduled runs** that start while the app waits in the menu bar or system tray, and closing the
  window to the tray.
- **The desktop app on a Linux desktop.** The Linux tests run without a screen.
- **Windows 11, Windows on ARM, and a Windows account without administrator rights.** The Windows
  tests ran on one hosted Windows Server 2025 machine.
- **Resolving merge conflicts.** A worker that does this exists, but has not yet met a real conflict.
- **Most AI providers.** Only the routes marked VERIFIED in [model support](MODEL-SUPPORT.md) have
  completed a call to the real service. Any other may fail on its first call.

## Runs and models

| What you may see | Why | What you can do |
|---|---|---|
| Planning takes minutes, above all on a local model. | The orchestrator writes the whole plan in one long answer. | Use a faster model for `--planner`. For a small change, add `--plan auto`, which can skip the planning call. |
| A worker on a local model stops without changing anything. | Some local models write their tool calls as plain text, which kGraf cannot run. | Choose a model that supports tool calls. See [what is known about Ollama](MODEL-SUPPORT.md#ollama). |
| In a large repository, the plan misses a folder that matters. | The orchestrator is shown only the first 400 file paths, in alphabetical order. It is not told that the list was cut. | Name the files or folders in your request. |
| With `--routing fitness`, most work goes to a local model or a model with no price, even if it often fails. | A local model counts as free and an unknown price can count as zero, so they look cheapest. | Use the default, `--routing rotation`, or give every model a price. |
| With an Anthropic or Bedrock route and `--reasoning low`, `medium` or `high`, the run starts, and then kGraf refuses every call before it is sent. | These routes do not accept a reasoning level yet. The check at the start only warns. | Leave the level unset for these routes. |
| A run stopped by `--time-limit` accepts work that nothing tested. | If your `--verify` command cannot fail, such as `true`, there is nothing to judge the unfinished files by. kGraf prints a notice. | Give a real test command. |
| A worker cannot connect to an MCP server (a program that gives workers extra tools) that needs you to sign in. | kGraf has no sign-in command for these servers yet. | If the server accepts a token, set `"oauth": false` and an `Authorization` header for it in `.kgraf/worker.json`. |
| `kgraf schedule run-now` behaves differently from the same schedule started by the app. | The command does not read the rate limits, permission rules, model choice and task checks set in `.kgraf/run.json`. | Start the run from the app, or use `kgraf orchestrate` with the flags you want. |

## Files and versions

| What you may see | Why | What you can do |
|---|---|---|
| After an update, kGraf cannot open or resume an older run, or an older version cannot open a newer run. | The format of saved runs still changes, and kGraf does not convert old ones. | Finish and land your runs before you update. |
| A new folder `docs/agent-comms/` appears on the run's branch. | When workers write to each other, kGraf saves the messages there. | Delete the folder after you land if you do not want it. |
| Every build says it is version 0.7.8. | The version number does not change with each build yet. | When you report a problem, give the git commit you built from. |
| `.kgraf/` grows large. | Finished runs, their conversations and reused build folders are kept. | When no run is active, you can delete `.kgraf/worktrees/.warm`. `kgraf clean <worktree>` removes one leftover worktree. |

## Desktop app

| What you may see | Why | What you can do |
|---|---|---|
| Names on the map disappear when many are close together. | A name is left out when it would cover another one. | Zoom in, or point at a dot to see its name. |
| The map looks too dark. | On a graphics card that supports only OpenGL, colors are not converted correctly. | Install a Vulkan driver for the card, if there is one. |
| The context details of a worker say "not measured". | kGraf cannot yet count the tokens of each part. The total is correct. | Nothing to do. |
| New code does not show on the map after the index was rebuilt while the app was open. | The app can miss the first changes after a rebuild. | Restart the app. |

## Security limits

The sandbox limits what a worker's commands can reach. It is not equally strong on every system.

- **macOS:** commands cannot use the network, and can write only in their own and temporary folders. They can read most
  files your user can read. Only known places for passwords and keys are closed to them.
- **Linux:** commands cannot use the network, and cannot read or write outside the project and the tools it
  needs. This depends on a kernel feature, user
  namespaces, that some distributions turn off. kGraf tells you if it is missing.
- **Windows without the one-time setup:** commands can use the network and read any file you can read.
- **Windows after setup:** commands can still look up internet names (DNS). A hostile command could
  hide data in such a lookup. Two dependency installs that run at the same time can write to each
  other's folders.
- **Dependency installs on Windows** can use the network freely, with or without setup.
- **Bypass mode** removes the questions that protect you. Text in a file or web page can trick an AI
  model into harmful commands. Use this mode only on a machine you can throw away.
- **Packages and updates are not signed.** macOS and Windows warn you when you open them. The update
  check can tell that a download is damaged, but not who made it.
- **Google Vertex AI sign-in** uses a library that still allows an older version of encryption
  (TLS 1.2). All other connections need TLS 1.3.

To report a security problem, follow the [security policy](../SECURITY.md).
