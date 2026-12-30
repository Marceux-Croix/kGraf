# kGraf on Linux: sandbox requirements and self-test

kGraf runs AI coding workers on your code, and each worker's commands run in a **sandbox**. The sandbox
limits what they can write and whether they can use the network. This page is for Linux users
who need to know what the sandbox requires, and for contributors who want to run the Linux
self-test. You get the one setup step some distributions need, then how to run the test and read
its report.

## What the sandbox needs

The sandbox relies on unprivileged **user namespaces**, a Linux kernel feature that lets an
ordinary program create an isolated environment. Without them, kGraf refuses sandboxed
dependency installs and hidden folders inside a writable tree, and says so.

Ubuntu 23.10 and later block user namespaces for ordinary programs
(`kernel.apparmor_restrict_unprivileged_userns=1`) unless an **AppArmor** profile (a Linux
security rule file) grants the `userns` permission to that program. The kGraf `.deb` installs
and loads such a profile. For a tarball install, run this from the unpacked folder:

```
sudo install -m 644 share/apparmor/kgraf /etc/apparmor.d/kgraf
sudo apparmor_parser -r -W /etc/apparmor.d/kgraf
```

`kgraf sandbox selfcheck` (not listed in `--help`) tells you whether it works. It runs
`/bin/sh` in the sandbox and checks four things: the command can write in its folder; it cannot
write in a hidden folder inside it; it reaches an allowed local address through kGraf's
**egress proxy** (the only network route a sandboxed install has); and a direct connection to
the same address fails. It needs `curl`.

## Run the self-test in GitHub Actions

The `linuxtest.yml` workflow tests this on a real Ubuntu 24.04 machine.

```
gh workflow run linuxtest.yml
gh run watch
gh run download <run id> -n kgraf-linux-selftest
```

The workflow has a manual trigger only. It takes about 30 minutes, most of it the release
build of the package, and stops after 60. The repository is public, so standard runners
cost nothing. The artifact is kept for 14 days.

Two optional inputs:

- `-f apparmor_profile=NAME`: the profile name to look for in `aa-status`. By default the
  script reads the name from the profile file in the package (`dpkg -L kgraf`), and falls
  back to the file name.
- `-f selfcheck_bin=PATH`: the installed program that runs the check. Default
  `/usr/bin/kgraf`.

### What it runs

| Step | What it does | Why |
| --- | --- | --- |
| Build | Builds the `.deb` with `KGRAF_LINUX_NATIVE=1 scripts/package-linux.sh` and the test binaries of `kgraf-sandbox` and `kgraf-host`. | The package is the thing a user installs. |
| Facts | Records the kernel, the kernel setting that restricts user namespaces, `aa-status --enabled`, the AppArmor version, and whether `unshare -Ur true` works for the runner user, before any change. | The result depends on the image. Without the facts a pass or fail cannot be read. |
| Part A | Makes an ordinary user, `kgtest`, with no sudo. Sets the restriction off. Runs the `egress`, `escape_linux`, `workspace`, `merge` and `line_endings` test binaries of `kgraf-sandbox`, and the `deps::install::tests::` tests of `kgraf-host`, as `kgtest`. | These tests use user namespaces as an ordinary user. A test run as root in a container never does. |
| Part B | Sets the restriction on. Installs the `.deb` with `dpkg -i`. Checks that the profile is loaded (`aa-status`). Runs `kgraf sandbox selfcheck` as `kgtest`. It must pass. | The state of a user on Ubuntu 23.10 or later who installed the package. |
| Part C | Unloads the profile with `apparmor_parser -R`. Runs the same check. It must fail, and the message must name the fix. Reloads the profile. | A machine where the profile is missing must get a clear refusal, not a weaker sandbox. |

Part A runs the test binaries from the build folder, not from a copy. A test binary holds
the absolute path of its source folder, and its tests read fixtures there. The script makes
the folders above the checkout searchable and the checkout readable for `kgtest` instead.
Each test runs with a clean environment (`env -i`), `HOME` and `TMPDIR` in the home folder
of `kgtest`, and `--test-threads=2`.

### Read the report

The artifact holds `report.md` and a `logs/` folder. The same report appears in the run
summary. `report.md` has these sections:

1. Facts. Read the restriction value first. It shows whether the image restricts user
   namespaces before the job changes anything. Parts A and B set it themselves.
2. Setup. The ordinary user and its sudo rights (none).
3. Part A to Part C. Each test group shows the command, the exit code, PASS or FAIL, the
   summary lines of Rust's test runner (`test result: ...`), and the last 4 KB of output when it failed.

Rules for reading it:

- A group is PASS when its exit code is 0. A test that printed `skipped:` passed without
  testing anything, for example when user namespaces were unavailable. The report lists
  each such line under a WARNING. Treat a group with a WARNING in Part A as a failure.
- Part B passes when the installed program prints `sandbox selfcheck: ok`. If the report
  says `loaded in the kernel: NO`, the package installed no loaded profile, and the
  failure is in the package.
- Part C passes when the exit code is not 0 and the output mentions user namespaces. The
  line `the message names AppArmor, the sysctl or the profile as the fix` must read `yes`.
  If it reads `no`, the refusal does not tell the user what to do.
- The comparison line `unshare -Ur true` as `kgtest` in Part B should show a non-zero exit
  when the restriction is on. It proves the restriction is active, so that Part B passes
  because of the profile and not by accident.

The job fails only when the build fails or when no report is written. A failing part is a
result in the report. It does not fail the job.

### What the self-test does not cover

- The desktop app window and tray icon. The runner has no desktop session.
- Other distributions and other AppArmor versions. It runs on Ubuntu 24.04 only. Debian,
  Fedora and Arch have no such restriction by default, and SELinux is not tested.
- A machine without Node.js, npm, Git or curl. The runner image has them.
- A machine with its own AppArmor profiles for other programs.
- An ARM machine. The runner is x86_64.
- The runner account is not a real user: it is created by the image and may differ from a
  user's account in groups and limits. `kgtest` is a plain account made for the test.

The job changes a kernel setting, installs a package and unloads a profile. That is safe on a CI
machine that is thrown away after the job. Do not run `scripts/linuxtest.sh` on a machine you use.
