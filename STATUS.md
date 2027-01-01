# STATUS — SigmaOS-ipcs

Faithful Rust port of util-linux `ipcs(8)` 2.41.3
(`sys-utils/ipcs.c` + `sys-utils/ipcutils.c` + `lib/strutils.c`).

## Verification

- Differential harness `/tmp/ipcstest/diff.py`: **61/61 CLI cases
  byte-identical** (stdout+stderr+rc) against system `ipcs`
  (util-linux 2.41.3-3ubuntu2.4), with fresh `ipcmk` SysV fixtures
  per case and post-run `ipcrm` cleanup.
- Populated-state sweep (ctypes shmget/shmat + msgsnd + semop):
  **19/19 identical** — real nattch, stime/rtime/otime, sem element
  values/pids all match.
- `--help`/`--version` byte-identical; getopt abbreviation,
  ambiguity, requires-arg, invalid-option, `POSIXLY_CORRECT`,
  non-UTF8 argv, argv[0] variants verified.
- `/dev/full`: bare `write error` on data paths, ENOSPC-suffixed on
  `--help` — matches C stdio semantics.
- `cargo test`: 6 integration tests green; clippy `-D warnings` and
  `cargo fmt --check` clean.

## Coverage

- All resource selectors (`-m/-q/-s/-a`), all output formats
  (`-l/-u/-t/-p/-c` + default listing), units (`-b/--human`),
  specific-id `-i` for all three types.
- SysV shm/msg/sem via `/proc/sysvipc/*` + ctl fallbacks.
- POSIX limits (`/proc/sys/fs/mqueue/*`) inside `-l`.

## Not covered

- POSIX shm/mqueue/semaphore *listing* — upstream `ipcs` only reads
  SysV objects (the `posix_ipc_*_get_info` helpers exist in
  ipcutils.c for `ipcrm`, not `ipcs`).

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `stable`
- Regression-watch: keep parity audits green, respond to fleet issues, and document behavior changes in `wiki/`.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->
