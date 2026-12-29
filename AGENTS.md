# AGENTS.md — SigmaOS-ipcs

## Build & Test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Rules

- No unsafe code in `main.rs` (`#![forbid(unsafe_code)]`); libc FFI lives in `lib.rs`.
- No hardcoded secrets — env vars or secret manager only.
- GPL-3.0-or-later. SigmaOS identity only; no upstream project references.
- Single `main` branch; tests follow AAA pattern.
- Component manifest: `COMPONENT.toml`. Interconnect: `tools-sigmaos.sh`.
- NO DEMO & NO STUB — real working code only.

## Component notes

- Faithful port of util-linux `ipcs(8)` 2.41.3 — `sys-utils/ipcs.c` +
  `sys-utils/ipcutils.c` + `lib/strutils.c` (`size_to_human_string`).
- Data source order per object type: `/proc/sysvipc/{shm,sem,msg}`
  sscanf/fscanf parsing first, `*_STAT`/`*_INFO` ctl fallback when the
  proc file is unreadable. Sem uses whole-file fscanf stream semantics
  (newlines are whitespace); shm/msg parse per line.
- Faithful upstream quirks replicated:
  - `cgid = cuid` copy-paste bug in the shm/sem STAT fallbacks.
  - `sem_nsems` counted twice in the sem fallback (return value only).
  - `q_qbytes` only populated via `msgctl IPC_STAT` on the `-i` path.
  - `get_sem_elements` runs only for specific-id lookups; list mode
    leaves `elements` empty.
  - `shm_atim/dtim` print `Not set` when 0; `ctime` fields unconditional.
  - `-s -p` (sem PID format) prints nothing — C `case PID: break`.
- `format` is the C `enum output_formats` char: NOTSPECIFIED(0) falls
  to the `default:` listing in every `do_*`; LIMITS=1 STATUS=2
  CREATOR=3 TIME=4 PID=5.
- `unit` IPC_UNIT_*: DEFAULT=0 (raw number), BYTES=1, KB=2, HUMAN=3.
  Sem ignores `unit` entirely (`do_sem` has no unit param).
- `ctime64` replicates the single static buffer: a failed `ctime_r`
  leaves previous contents; callers use full ctime (`%-26.24s`) or
  `ctime+4` (`%-20.16s`/`%-26.24s`) for the shm/msg TIME columns.
- `0777` octal masks are written `0o777` — Rust has no `0NNN` literals.
- `ipc_print_perms` uses `%-10s`/`%-10u` (no precision truncation);
  row owner cells use `%-10.10s`/`%-10u`.
- All stdout goes through buffered `stdout_write_bytes`; every exit
  routes `close_stdout_or_exit` so `/dev/full` surfaces `write error`
  like C stdio's `close_stdout_atexit`.
- Permuting `getopt_long("i:qmsatpclubVh")` replica: `--human` is
  long-only (CHAR_MAX+1), typed element in ambiguous/unrecognized
  messages, canonical names in requires-argument messages,
  `POSIXLY_CORRECT` stops at first non-option; non-option operands are
  ignored entirely.
- `-i` uses `strtos32_or_err` (base 10, range INT32); `4294967295`
  wraps via `as i32` like C.
- Byte-oriented diagnostics: non-UTF8 argv prints raw bytes.

## Repository Skill

- Read `.agents/skills/sigmaos-ipcs-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.
