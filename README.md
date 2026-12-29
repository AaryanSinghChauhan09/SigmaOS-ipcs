# SigmaOS-SigmaOS-ipcs

`ipcs` — show information on System V and POSIX IPC facilities.
Faithful Rust port of util-linux `ipcs(8)` 2.41.3.

## Category / Kind / Language

IPC / system tool / Rust

## Usage

```sh
cargo build --release
./target/release/sigmaos-ipcs [options]
```

```text
ipcs [resource-option...] [output-option]
ipcs -m|-q|-s -i <id>
```

Resource options: `-m/--shmems`, `-q/--queues`, `-s/--semaphores`,
`-a/--all`. Output options: `-t/--time`, `-p/--pid`, `-c/--creator`,
`-l/--limits`, `-u/--summary`, `--human`, `-b/--bytes`,
`-i/--id <id>`, `-h/--help`, `-V/--version`.

Data comes from `/proc/sysvipc/{shm,sem,msg}` with `*_STAT`/`*_INFO`
ctl fallbacks — same sources and quirks as the reference tool.
