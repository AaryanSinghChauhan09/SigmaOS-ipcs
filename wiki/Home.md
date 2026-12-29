# SigmaOS-ipcs

`ipcs` — show information on System V and POSIX IPC facilities. Faithful
Rust port of util-linux `ipcs(8)` 2.41.3 (`sys-utils/ipcs.c` +
`sys-utils/ipcutils.c` + `lib/strutils.c`), verified byte-identical
against the system util-linux oracle — stdout, stderr, and exit codes.

## Usage

```sh
cargo build --release
./target/release/sigmaos-ipcs [options]
```

```text
ipcs [resource-option...] [output-option]
ipcs -m|-q|-s -i <id>
```

## Resource options

| Option | Effect |
| --- | --- |
| `-m`, `--shmems` | Shared memory segments |
| `-q`, `--queues` | Message queues |
| `-s`, `--semaphores` | Semaphore arrays |
| `-a`, `--all` | All resource types |

## Output options

| Option | Effect |
| --- | --- |
| `-t`, `--time` | Show attach/detach/change times |
| `-p`, `--pid` | Show creator/last-op PIDs |
| `-c`, `--creator` | Show creator user/group |
| `-l`, `--limits` | Show limits columns |
| `-u`, `--summary` | Summary totals |
| `--human` | Human-readable sizes |
| `-b`, `--bytes` | Raw byte counts |
| `-i`, `--id <id>` | Show a single object by id |
| `-h`, `-V` | Help / version |

## Data sources

Same sources and quirks as the reference tool: `/proc/sysvipc/{shm,sem,
msg}` with `*_STAT`/`*_INFO` `ctl` fallbacks for fields procfs does not
expose.

## Verification

- Differential harness: **61/61 CLI cases byte-identical** against
  `ipcs` 2.41.3-3ubuntu2.4, with fresh `ipcmk` SysV fixtures per case and
  post-run `ipcrm` cleanup.
- Populated-state sweep with ctypes `shmget`/`shmat` + `msgsnd` +
  `semop` fixtures verified against the oracle.
- `cargo test` green; clippy `-D warnings` and `cargo fmt --check`
  clean.

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-ipcs)
- [Component registry page](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki/Component-SigmaOS-ipcs)
- License: GPL-3.0-or-later
