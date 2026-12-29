// SPDX-License-Identifier: GPL-3.0-or-later
//! `ipcs` — show information on IPC facilities.
//!
//! Faithful port of util-linux 2.41.3 `sys-utils/ipcs.c` +
//! `sys-utils/ipcutils.c`.

#![forbid(unsafe_code)]

use sigmaos_ipcs as ip;
use std::env;
use std::os::unix::ffi::OsStrExt;
use std::sync::OnceLock;

static ARGV0: OnceLock<Vec<u8>> = OnceLock::new();
static PROG: OnceLock<Vec<u8>> = OnceLock::new();

fn argv0_raw() -> &'static [u8] {
    ARGV0.get().map(Vec::as_slice).unwrap_or(b"ipcs")
}
fn prog() -> &'static [u8] {
    PROG.get().map(Vec::as_slice).unwrap_or(b"ipcs")
}

fn basename(a0: &[u8]) -> Vec<u8> {
    match a0.iter().rposition(|&c| c == b'/') {
        Some(i) => a0[i + 1..].to_vec(),
        None => a0.to_vec(),
    }
}

fn usage() -> ! {
    // USAGE_HEADER + two prog-name lines + USAGE_SEPARATOR + body,
    // matching the C fputs/fprintf sequence byte for byte.
    let p = prog();
    let mut out = Vec::new();
    out.extend_from_slice(b"\nUsage:\n ");
    out.extend_from_slice(p);
    out.extend_from_slice(b" [resource-option...] [output-option]\n ");
    out.extend_from_slice(p);
    out.extend_from_slice(b" -m|-q|-s -i <id>\n\n");
    out.extend_from_slice(b"Show information on IPC facilities.\n\n");
    out.extend_from_slice(b"Options:\n");
    out.extend_from_slice(b" -i, --id <id>  print details on resource identified by <id>\n");
    out.extend_from_slice(b" -h, --help     display this help\n");
    out.extend_from_slice(b" -V, --version  display version\n\n");
    out.extend_from_slice(b"Resource options:\n");
    out.extend_from_slice(b" -m, --shmems      shared memory segments\n");
    out.extend_from_slice(b" -q, --queues      message queues\n");
    out.extend_from_slice(b" -s, --semaphores  semaphores\n");
    out.extend_from_slice(b" -a, --all         all (default)\n\n");
    out.extend_from_slice(b"Output options:\n");
    out.extend_from_slice(b" -t, --time        show attach, detach and change times\n");
    out.extend_from_slice(b" -p, --pid         show PIDs of creator and last operator\n");
    out.extend_from_slice(b" -c, --creator     show creator and owner\n");
    out.extend_from_slice(b" -l, --limits      show resource limits\n");
    out.extend_from_slice(b" -u, --summary     show status summary\n");
    out.extend_from_slice(b"     --human       show sizes in human-readable format\n");
    out.extend_from_slice(b" -b, --bytes       show sizes in bytes\n\n");
    out.extend_from_slice(b"For more details see ipcs(1).\n");
    ip::stdout_write_bytes(&out);
    ip::close_stdout_or_exit(0);
}

fn version() -> ! {
    ip::stdout_write("ipcs from util-linux 2.41.3\n");
    ip::close_stdout_or_exit(0);
}

/// glibc getopt diagnostic + Try-line then exit 1 (`errtryhelp`).
fn gopt_err(msg: &[u8]) -> ! {
    let mut b = Vec::with_capacity(argv0_raw().len() + msg.len() + 3);
    b.extend_from_slice(argv0_raw());
    b.extend_from_slice(b": ");
    b.extend_from_slice(msg);
    b.push(b'\n');
    ip::stderr_write_bytes(&b);
    let mut t = Vec::new();
    t.extend_from_slice(b"Try '");
    t.extend_from_slice(prog());
    t.extend_from_slice(b" --help' for more information.\n");
    ip::stderr_write_bytes(&t);
    ip::close_stdout_or_exit(1);
}

/// Short-option "invalid option" diagnostic.
fn gopt_invalid(c: u8) -> ! {
    let mut b = argv0_raw().to_vec();
    b.extend_from_slice(b": invalid option -- '");
    b.push(c);
    b.extend_from_slice(b"'\n");
    ip::stderr_write_bytes(&b);
    let mut t = Vec::new();
    t.extend_from_slice(b"Try '");
    t.extend_from_slice(prog());
    t.extend_from_slice(b" --help' for more information.\n");
    ip::stderr_write_bytes(&t);
    ip::close_stdout_or_exit(1);
}

/// Long-only `--human` return value (CHAR_MAX + 1).
const OPT_HUMAN: i32 = 127;

/// longopts[] in declaration order: (name, val, has_arg).
/// arg: 0 none, 1 required.
const LONGOPTS: &[(&str, i32, u8)] = &[
    ("id", b'i' as i32, 1),
    ("queues", b'q' as i32, 0),
    ("shmems", b'm' as i32, 0),
    ("semaphores", b's' as i32, 0),
    ("all", b'a' as i32, 0),
    ("time", b't' as i32, 0),
    ("pid", b'p' as i32, 0),
    ("creator", b'c' as i32, 0),
    ("limits", b'l' as i32, 0),
    ("summary", b'u' as i32, 0),
    ("human", OPT_HUMAN, 0),
    ("bytes", b'b' as i32, 0),
    ("version", b'V' as i32, 0),
    ("help", b'h' as i32, 0),
];

/// `enum output_formats` — NOTSPECIFIED=0.
const F_NOTSPECIFIED: u8 = 0;
const F_LIMITS: u8 = 1;
const F_STATUS: u8 = 2;
const F_CREATOR: u8 = 3;
const F_TIME: u8 = 4;
const F_PID: u8 = 5;

struct State {
    msg: bool,
    shm: bool,
    sem: bool,
    id: i32,
    specific: bool,
    format: u8,
    unit: i32,
}

/// getopt_long("i:qmsatpclubVh") emulation — permuting;
/// `POSIXLY_CORRECT` stops at the first non-option. Non-option
/// operands are collected and ignored (C never checks optind).
fn getopt(args: &[Vec<u8>], st: &mut State) {
    let posix = env::var_os("POSIXLY_CORRECT").is_some();
    let mut i = 0usize;
    let mut boundary = false;
    while i < args.len() {
        let a = &args[i];
        if boundary {
            i += 1;
            continue;
        }
        let b = a.as_slice();
        if b == b"--" {
            boundary = true;
            i += 1;
            continue;
        }
        if b.len() <= 1 || b[0] != b'-' {
            if posix {
                break;
            }
            i += 1;
            continue;
        }
        if b[1] == b'-' {
            // long option
            let body = &b[2..];
            let eq = body.iter().position(|&c| c == b'=');
            let (name, attached) = match eq {
                Some(pp) => (&body[..pp], Some(&body[pp + 1..])),
                None => (body, None),
            };
            let mut cands: Vec<&'static str> = Vec::new();
            for (lname, _, _) in LONGOPTS {
                if lname.as_bytes().starts_with(name) {
                    cands.push(*lname);
                }
            }
            let chosen = if cands.len() == 1 {
                cands[0]
            } else if cands.iter().any(|l| l.as_bytes() == name) {
                *cands.iter().find(|l| l.as_bytes() == name).unwrap()
            } else if cands.is_empty() {
                let mut m = Vec::with_capacity(b.len() + 22);
                m.extend_from_slice(b"unrecognized option '");
                m.extend_from_slice(b);
                m.extend_from_slice(b"'");
                gopt_err(&m);
            } else {
                // ambiguous: glibc lists candidates in table order
                let mut m = Vec::new();
                m.extend_from_slice(b"option '");
                m.extend_from_slice(b);
                m.extend_from_slice(b"' is ambiguous; possibilities:");
                for l in &cands {
                    m.extend_from_slice(b" '--");
                    m.extend_from_slice(l.as_bytes());
                    m.push(b'\'');
                }
                gopt_err(&m);
            };
            let (_, val, kind) = LONGOPTS
                .iter()
                .find(|(l, _, _)| l.as_bytes() == chosen.as_bytes())
                .unwrap();
            let optarg: Option<Vec<u8>> = match (kind, attached) {
                (1, Some(v)) => Some(v.to_vec()),
                (1, None) => {
                    i += 1;
                    if i >= args.len() {
                        // canonical name of the chosen option
                        let mut m = b"option '--".to_vec();
                        m.extend_from_slice(chosen.as_bytes());
                        m.extend_from_slice(b"' requires an argument");
                        gopt_err(&m);
                    }
                    Some(args[i].clone())
                }
                (_, Some(_)) => {
                    let mut m = b"option '--".to_vec();
                    m.extend_from_slice(chosen.as_bytes());
                    m.extend_from_slice(b"' doesn't allow an argument");
                    gopt_err(&m);
                }
                _ => None,
            };
            apply(st, *val, optarg.as_deref());
            i += 1;
            continue;
        }
        // short cluster — getopt string "i:qmsatpclubVh"
        let mut j = 1usize;
        while j < b.len() {
            let c = b[j];
            let (val, need_arg) = match c {
                b'i' => (b'i' as i32, true),
                b'q' | b'm' | b's' | b'a' | b't' | b'p' | b'c' | b'l' | b'u' | b'b' | b'V'
                | b'h' => (c as i32, false),
                _ => gopt_invalid(c),
            };
            let optarg: Option<Vec<u8>> = if need_arg {
                if j + 1 < b.len() {
                    Some(b[j + 1..].to_vec())
                } else {
                    i += 1;
                    if i >= args.len() {
                        let mut m = Vec::with_capacity(40);
                        m.extend_from_slice(b"option requires an argument -- '");
                        m.push(c);
                        m.push(b'\'');
                        gopt_err(&m);
                    }
                    Some(args[i].clone())
                }
            } else {
                None
            };
            apply(st, val, optarg.as_deref());
            if need_arg || optarg.is_some() {
                j = b.len();
            }
            j += 1;
        }
        i += 1;
    }
}

const C_I: i32 = b'i' as i32;
const C_A: i32 = b'a' as i32;
const C_Q: i32 = b'q' as i32;
const C_M: i32 = b'm' as i32;
const C_S: i32 = b's' as i32;
const C_T: i32 = b't' as i32;
const C_C: i32 = b'c' as i32;
const C_P: i32 = b'p' as i32;
const C_L: i32 = b'l' as i32;
const C_U: i32 = b'u' as i32;
const C_B: i32 = b'b' as i32;
const C_H: i32 = b'h' as i32;
const C_V: i32 = b'V' as i32;

/// The C switch body.
fn apply(st: &mut State, val: i32, arg: Option<&[u8]>) {
    let a = arg.unwrap_or(b"");
    match val {
        C_I => {
            st.id = ip::strtos32_or_err(a, b"failed to parse id argument");
            st.specific = true;
        }
        C_A => {
            st.msg = true;
            st.shm = true;
            st.sem = true;
        }
        C_Q => st.msg = true,
        C_M => st.shm = true,
        C_S => st.sem = true,
        C_T => st.format = F_TIME,
        C_C => st.format = F_CREATOR,
        C_P => st.format = F_PID,
        C_L => st.format = F_LIMITS,
        C_U => st.format = F_STATUS,
        OPT_HUMAN => st.unit = ip::IPC_UNIT_HUMAN,
        C_B => st.unit = ip::IPC_UNIT_BYTES,
        C_H => usage(),
        C_V => version(),
        _ => unreachable!(),
    }
}

fn main() {
    let args: Vec<Vec<u8>> = env::args_os()
        .map(|a| a.as_os_str().as_bytes().to_vec())
        .collect();
    if let Some(a0) = args.first() {
        let _ = ARGV0.set(a0.clone());
        let _ = PROG.set(basename(a0));
    }
    ip::set_prog(prog());
    ip::init();

    // getopt argv = args[1..]
    let optargs: Vec<Vec<u8>> = args.iter().skip(1).cloned().collect();
    let mut st = State {
        msg: false,
        shm: false,
        sem: false,
        id: 0,
        specific: false,
        format: F_NOTSPECIFIED,
        unit: ip::IPC_UNIT_DEFAULT,
    };
    getopt(&optargs, &mut st);

    let nres = st.msg as i32 + st.shm as i32 + st.sem as i32;
    if st.specific && nres != 1 {
        ip::errx_b(1, b"when using an ID, a single resource must be specified");
    }
    if st.specific {
        if st.msg {
            ip::print_msg(st.id, st.unit);
        }
        if st.shm {
            ip::print_shm(st.id, st.unit);
        }
        if st.sem {
            ip::print_sem(st.id);
        }
    } else {
        if !st.msg && !st.shm && !st.sem {
            st.msg = true;
            st.shm = true;
            st.sem = true;
        }
        ip::stdout_write("\n");
        if st.msg {
            ip::do_msg(st.format as i32, st.unit);
            ip::stdout_write("\n");
        }
        if st.shm {
            ip::do_shm(st.format as i32, st.unit);
            ip::stdout_write("\n");
        }
        if st.sem {
            ip::do_sem(st.format as i32);
            ip::stdout_write("\n");
        }
    }
    ip::close_stdout_or_exit(0);
}
