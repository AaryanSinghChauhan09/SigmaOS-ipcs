// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-ipcrm engine — faithful port of util-linux 2.41.3
//! `sys-utils/ipcrm.c` (544 lines) plus `sys-utils/ipcutils.c`
//! posix_ipc_*_get_info helpers used by `remove_all`, and
//! lib/strutils.c (`str2num_or_err`/`ul_strtos64`/`ul_strtou64`) semantics.
//!
//! `unsafe` is used for the libc calls — no safe-std equivalent exists.

#![warn(missing_docs)]

use std::ffi::CStr;
use std::sync::OnceLock;

static PROG: OnceLock<Vec<u8>> = OnceLock::new();

/// Set the program name used in diagnostics (raw argv bytes).
pub fn set_prog(name: &[u8]) {
    let _ = PROG.set(name.to_vec());
}

fn prog() -> &'static [u8] {
    PROG.get().map(Vec::as_slice).unwrap_or(b"ipcs")
}

/// Write bytes to the real glibc `stdout` FILE.
pub fn stdout_write_bytes(b: &[u8]) {
    if b.is_empty() {
        return;
    }
    // SAFETY: stdout is a valid FILE*; fwrite on a plain buffer.
    unsafe {
        libc::fwrite(b.as_ptr() as *const libc::c_void, 1, b.len(), stdout);
    }
}

/// Write a string to stdout.
pub fn stdout_write(s: &str) {
    stdout_write_bytes(s.as_bytes());
}

extern "C" {
    /// The real glibc `stdout` global.
    static stdout: *mut libc::FILE;
}

/// Write bytes to stderr without panicking.
pub fn stderr_write_bytes(s: &[u8]) {
    use std::io::Write;
    let mut e = std::io::stderr().lock();
    let _ = e.write_all(s);
    let _ = e.flush();
}

/// Write a string to stderr without panicking.
pub fn stderr_write(s: &str) {
    stderr_write_bytes(s.as_bytes());
}

/// `warnx`: `<prog>: <msg>`.
pub fn warnx(msg: &str) {
    warnx_b(msg.as_bytes());
}

/// `warnx` on raw bytes — C `%s` writes bytes verbatim.
pub fn warnx_b(msg: &[u8]) {
    let mut b = Vec::with_capacity(prog().len() + msg.len() + 3);
    b.extend_from_slice(prog());
    b.extend_from_slice(b": ");
    b.extend_from_slice(msg);
    b.push(b'\n');
    stderr_write_bytes(&b);
}

/// `warn`: `<prog>: <msg>: <strerror(errno)>` with the given errno.
pub fn warn_errno(msg: &str, errno: i32) {
    warn_errno_b(msg.as_bytes(), errno);
}

/// `warn` on raw bytes.
pub fn warn_errno_b(msg: &[u8], errno: i32) {
    let mut b = Vec::with_capacity(prog().len() + msg.len() + 40);
    b.extend_from_slice(prog());
    b.extend_from_slice(b": ");
    b.extend_from_slice(msg);
    b.extend_from_slice(b": ");
    b.extend_from_slice(&errno_str_b(errno));
    b.push(b'\n');
    stderr_write_bytes(&b);
}

/// `errx`: `<prog>: <msg>` then exit `code`.
pub fn errx(code: i32, msg: &str) -> ! {
    errx_b(code, msg.as_bytes())
}

/// `errx` on raw bytes.
pub fn errx_b(code: i32, msg: &[u8]) -> ! {
    let mut b = Vec::with_capacity(prog().len() + msg.len() + 3);
    b.extend_from_slice(prog());
    b.extend_from_slice(b": ");
    b.extend_from_slice(msg);
    b.push(b'\n');
    stderr_write_bytes(&b);
    close_stdout_or_exit(code);
}

/// `err`: `<prog>: <msg>: <strerror(errno)>` then exit `code`.
pub fn err_errno(code: i32, msg: &str, errno: i32) -> ! {
    err_errno_b(code, msg.as_bytes(), errno)
}

/// `err` on raw bytes.
pub fn err_errno_b(code: i32, msg: &[u8], errno: i32) -> ! {
    let mut b = Vec::with_capacity(prog().len() + msg.len() + 40);
    b.extend_from_slice(prog());
    b.extend_from_slice(b": ");
    b.extend_from_slice(msg);
    b.extend_from_slice(b": ");
    b.extend_from_slice(&errno_str_b(errno));
    b.push(b'\n');
    stderr_write_bytes(&b);
    close_stdout_or_exit(code);
}

/// Bare `Try 'prog --help' ...` line then exit `code`.
pub fn tryhelp_exit(code: i32) -> ! {
    let mut b = Vec::new();
    b.extend_from_slice(b"Try '");
    b.extend_from_slice(prog());
    b.extend_from_slice(b" --help' for more information.\n");
    stderr_write_bytes(&b);
    close_stdout_or_exit(code);
}

/// `strerror(3)` text.
pub fn errno_str(e: i32) -> String {
    String::from_utf8_lossy(&errno_str_b(e)).into_owned()
}

/// `strerror(3)` raw bytes.
pub fn errno_str_b(e: i32) -> Vec<u8> {
    // SAFETY: strerror returns a pointer to a static/thread-local
    // buffer; contents are copied out immediately.
    unsafe {
        let p = libc::strerror(e);
        if p.is_null() {
            Vec::new()
        } else {
            CStr::from_ptr(p).to_bytes().to_vec()
        }
    }
}

fn errno_now() -> i32 {
    // SAFETY: thread-local errno.
    unsafe { *libc::__errno_location() }
}

/// Flush stdout; `Err(errno)` on pending write error (`close_stdout`).
pub fn flush_stdout() -> Result<(), i32> {
    // SAFETY: stdout is a valid FILE* for the process lifetime.
    // C's flush_standard_stream zeroes errno first: a pre-set ferror
    // flag returns EOF with errno == 0 → bare "write error".
    unsafe {
        *libc::__errno_location() = 0;
        if libc::ferror(stdout) != 0 {
            return Err(0);
        }
        libc::fflush(stdout);
        if libc::ferror(stdout) != 0 {
            return Err(errno_now());
        }
    }
    Ok(())
}

/// `close_stdout_atexit` behaviour — also the C `exit()` tail for every
/// diagnostic path (errx/err/errtryhelp all run atexit handlers).
/// Write failure prints `write error` and always exits 1, like C.
pub fn close_stdout_or_exit(code: i32) -> ! {
    if let Err(e) = flush_stdout() {
        if e == 0 {
            let mut b = Vec::new();
            b.extend_from_slice(prog());
            b.extend_from_slice(b": write error\n");
            stderr_write_bytes(&b);
        } else {
            let mut b = Vec::new();
            b.extend_from_slice(prog());
            b.extend_from_slice(b": write error: ");
            b.extend_from_slice(&errno_str_b(e));
            b.push(b'\n');
            stderr_write_bytes(&b);
        }
        std::process::exit(1);
    }
    std::process::exit(code);
}

/// Apply the locale from the environment.
pub fn init() {
    // SAFETY: setlocale is a plain libc call.
    unsafe {
        libc::setlocale(libc::LC_ALL, c"".as_ptr());
    }
}

// ---------------------------------------------------------------------------
// strutils.c number parsers — str2num_or_err / str2unum_or_err and the
// ul_strtos64 / ul_strtou64 cores they wrap.
// ---------------------------------------------------------------------------

fn cstr(s: &[u8]) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap_or_default()
}

/// Result of a strtoimax/strtoumax scan: value, consumed byte count,
/// errno as left by libc.
struct Scan {
    consumed: usize,
    errno: i32,
}

fn scan_i64(s: &[u8], base: i32) -> (i64, Scan) {
    let cs = cstr(s);
    // SAFETY: strtoimax parses a NUL-terminated buffer; endptr and errno
    // are read before `cs` is dropped.
    unsafe {
        let mut end: *mut libc::c_char = std::ptr::null_mut();
        *libc::__errno_location() = 0;
        // strtoimax ≡ strtoll on LP64 (glibc aliases them).
        let v = libc::strtoll(cs.as_ptr(), &mut end, base) as i64;
        let e = errno_now();
        let consumed = if end.is_null() {
            0
        } else {
            end.offset_from(cs.as_ptr()) as usize
        };
        (v, Scan { consumed, errno: e })
    }
}

fn scan_u64(s: &[u8], base: i32) -> (u64, Scan) {
    let cs = cstr(s);
    // SAFETY: strtoumax parses a NUL-terminated buffer.
    unsafe {
        let mut end: *mut libc::c_char = std::ptr::null_mut();
        *libc::__errno_location() = 0;
        // strtoumax ≡ strtoull on LP64.
        let v = libc::strtoull(cs.as_ptr(), &mut end, base) as u64;
        let e = errno_now();
        let consumed = if end.is_null() {
            0
        } else {
            end.offset_from(cs.as_ptr()) as usize
        };
        (v, Scan { consumed, errno: e })
    }
}

/// `ul_strtos64`: Ok(num) or Err(-errno).
fn ul_strtos64(s: &[u8], base: i32) -> Result<i64, i32> {
    if s.is_empty() {
        return Err(libc::EINVAL);
    }
    let (v, sc) = scan_i64(s, base);
    if sc.errno != 0 {
        return Err(-sc.errno);
    }
    if sc.consumed == 0 || sc.consumed < s.len() {
        // str == end || (end && *end)
        return Err(libc::EINVAL);
    }
    Ok(v)
}

/// `ul_strtou64`: Ok(num) or Err(-errno). Mirrors the C two-pass
/// strtoimax-then-strtoumax flow, including the `tmp < 0 → ERANGE`
/// shortcut that never calls strtoumax for negatives.
fn ul_strtou64(s: &[u8], base: i32) -> Result<u64, i32> {
    if s.is_empty() {
        return Err(libc::EINVAL);
    }
    // First pass: strtoimax into tmp (signed).
    let (tmp, sc1) = scan_i64(s, base);
    if tmp < 0 {
        return Err(-libc::ERANGE);
    }
    // errno was zeroed before strtoimax; C then zeroes it again before
    // strtoumax — a stale ERANGE from pass one is cleared.
    let (v, sc2) = scan_u64(s, base);
    if sc2.errno != 0 {
        return Err(-sc2.errno);
    }
    if sc2.consumed == 0 || sc2.consumed < s.len() {
        return Err(libc::EINVAL);
    }
    let _ = sc1;
    Ok(v)
}

/// `str2num_or_err(str, base, errmesg, low, up)` — exits on error.
/// Returns the parsed i64 (callers truncate to their target width).
pub fn str2num_or_err(s: &[u8], base: i32, errmesg: &[u8], low: i64, up: i64) -> i64 {
    let (num, rc) = match ul_strtos64(s, base) {
        Ok(v) => (v, 0),
        Err(e) => (0, e),
    };
    // C checks the global errno left by ul_strtos64 / the range check;
    // rc == -errno preserves that exactly.
    let erc = if rc == 0 && ((low != 0 && num < low) || (up != 0 && num > up)) {
        -libc::ERANGE
    } else {
        rc
    };
    if erc != 0 {
        let mut m = errmesg.to_vec();
        m.extend_from_slice(b": '");
        m.extend_from_slice(s);
        m.push(b'\'');
        if erc == -libc::ERANGE {
            err_errno_b(1, &m, libc::ERANGE);
        }
        errx_b(1, &m);
    }
    num
}

/// `str2unum_or_err(str, base, errmesg, up)`.
pub fn str2unum_or_err(s: &[u8], base: i32, errmesg: &[u8], up: u64) -> u64 {
    let (num, rc) = match ul_strtou64(s, base) {
        Ok(v) => (v, 0),
        Err(e) => (0, e),
    };
    let erc = if rc == 0 && up != 0 && num > up {
        -libc::ERANGE
    } else {
        rc
    };
    if erc != 0 {
        let mut m = errmesg.to_vec();
        m.extend_from_slice(b": '");
        m.extend_from_slice(s);
        m.push(b'\'');
        if erc == -libc::ERANGE {
            err_errno_b(1, &m, libc::ERANGE);
        }
        errx_b(1, &m);
    }
    num
}

/// `strtos32_or_err(s, errmesg)` = str2num_or_err base 10, i32 range.
pub fn strtos32_or_err(s: &[u8], errmesg: &[u8]) -> i32 {
    str2num_or_err(s, 10, errmesg, i32::MIN as i64, i32::MAX as i64) as i32
}

/// `strtou32_or_err(s, errmesg)` = str2unum_or_err base 10, u32 max.
pub fn strtou32_or_err(s: &[u8], errmesg: &[u8]) -> u32 {
    str2unum_or_err(s, 10, errmesg, u32::MAX as u64) as u32
}

// ---------------------------------------------------------------------------
// ipcs.c + sys-utils/ipcutils.c — IPC information display.
// ---------------------------------------------------------------------------

/// `enum { IPC_UNIT_DEFAULT, IPC_UNIT_BYTES, IPC_UNIT_KB, IPC_UNIT_HUMAN }`.
pub const IPC_UNIT_DEFAULT: i32 = 0;
/// Bytes unit.
pub const IPC_UNIT_BYTES: i32 = 1;
/// Kilobytes unit.
pub const IPC_UNIT_KB: i32 = 2;
/// Human-readable unit.
pub const IPC_UNIT_HUMAN: i32 = 3;

// Kernel-only defines absent from the libc crate.
const SHM_STAT: libc::c_int = 13;
const SHM_INFO: libc::c_int = 14;

const PATH_PROC_SYSV_SHM: &str = "/proc/sysvipc/shm";
const PATH_PROC_SYSV_SEM: &str = "/proc/sysvipc/sem";
const PATH_PROC_SYSV_MSG: &str = "/proc/sysvipc/msg";
const PATH_PROC_KERNEL_MSGMAX: &str = "/proc/sys/kernel/msgmax";
const PATH_PROC_KERNEL_MSGMNB: &str = "/proc/sys/kernel/msgmnb";
const PATH_PROC_KERNEL_MSGMNI: &str = "/proc/sys/kernel/msgmni";
const PATH_PROC_KERNEL_SEM: &str = "/proc/sys/kernel/sem";
const PATH_PROC_KERNEL_SHMALL: &str = "/proc/sys/kernel/shmall";
const PATH_PROC_KERNEL_SHMMAX: &str = "/proc/sys/kernel/shmmax";
const PATH_PROC_KERNEL_SHMMNI: &str = "/proc/sys/kernel/shmmni";
const PATH_PROC_POSIX_MSGMAX: &str = "/proc/sys/fs/mqueue/msgsize_max";
const PATH_PROC_POSIX_MSGMNB: &str = "/proc/sys/fs/mqueue/msg_max";
const PATH_PROC_POSIX_MSGMNI: &str = "/proc/sys/fs/mqueue/queues_max";

/// `struct ipc_stat` from ipcutils.h.
#[derive(Clone, Default)]
pub struct IpcStat {
    /// Kernel id.
    pub id: i32,
    /// `key_t` key (signed).
    pub key: i32,
    /// Current uid.
    pub uid: u32,
    /// Current gid.
    pub gid: u32,
    /// Creator uid.
    pub cuid: u32,
    /// Creator gid.
    pub cgid: u32,
    /// Mode incl. flag bits.
    pub mode: u32,
}

/// `struct shm_data` (list-node `next` flattened to Vec order).
#[derive(Clone, Default)]
pub struct ShmData {
    /// Permission block.
    pub perm: IpcStat,
    /// Attached segments.
    pub nattch: u64,
    /// Segment size.
    pub segsz: u64,
    /// Attach time (epoch, 0 = unset).
    pub atim: i64,
    /// Detach time.
    pub dtim: i64,
    /// Change time.
    pub ctim: i64,
    /// Creator pid.
    pub cprid: i32,
    /// Last-op pid.
    pub lprid: i32,
    /// Resident pages marker (0xdead when unknown).
    pub rss: u64,
    /// Swapped pages marker.
    pub swp: u64,
}

/// `struct sem_elem`.
#[derive(Clone, Default)]
pub struct SemElem {
    /// Semaphore value.
    pub semval: i32,
    /// Processes waiting for increase.
    pub ncount: i32,
    /// Processes waiting for zero.
    pub zcount: i32,
    /// Last semop pid.
    pub pid: i32,
}

/// `struct sem_data`.
#[derive(Clone, Default)]
pub struct SemData {
    /// Permission block.
    pub perm: IpcStat,
    /// Last change time.
    pub ctime: i64,
    /// Last op time.
    pub otime: i64,
    /// Number of semaphores.
    pub nsems: u64,
    /// Per-element values (only fetched for `-i` detail).
    pub elements: Vec<SemElem>,
}

/// `struct msg_data`.
#[derive(Clone, Default)]
pub struct MsgData {
    /// Permission block.
    pub perm: IpcStat,
    /// Last send time.
    pub stime: i64,
    /// Last receive time.
    pub rtime: i64,
    /// Change time.
    pub ctime: i64,
    /// Current bytes.
    pub cbytes: u64,
    /// Message count.
    pub qnum: u64,
    /// Queue byte limit.
    pub qbytes: u64,
    /// Last send pid.
    pub lspid: i32,
    /// Last receive pid.
    pub lrpid: i32,
}

/// `struct ipc_limits`.
#[derive(Clone, Default)]
pub struct IpcLimits {
    /// shm: max segments.
    pub shmmni: u64,
    /// shm: max segment size.
    pub shmmax: u64,
    /// shm: max total.
    pub shmall: u64,
    /// shm: min segment size.
    pub shmmin: u64,
    /// sem: max arrays.
    pub semmni: i32,
    /// sem: max per array.
    pub semmsl: i32,
    /// sem: max system wide.
    pub semmns: i32,
    /// sem: max ops per semop.
    pub semopm: i32,
    /// sem: max value.
    pub semvmx: u32,
    /// msg: max queues.
    pub msgmni: i32,
    /// msg: max message size.
    pub msgmax: u64,
    /// msg: default queue size.
    pub msgmnb: i32,
    /// posix msg limits (unused by ipcs output).
    pub msgmax_posix: u64,
    /// posix msgmni.
    pub msgmni_posix: u64,
    /// posix msgmnb.
    pub msgmnb_posix: u64,
}

// ---- scanf-cursor: faithful sscanf/fscanf conversion semantics ----

/// Byte cursor emulating the glibc scanf numeric conversions used by
/// ipcutils.c (`%d`, `%u`, `%o`, `%"SCNu64"`, `%"SCNi64"`).
struct ScanCur<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> ScanCur<'a> {
    fn new(s: &'a [u8]) -> Self {
        ScanCur { s, i: 0 }
    }

    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    /// One numeric conversion. Returns the value as i128 (exact for all
    /// fields here); `None` on matching failure. On failure the cursor
    /// is left at the offending byte so callers can force progress.
    fn num(&mut self, base: u32, signed: bool) -> Option<i128> {
        self.skip_ws();
        let start = self.i;
        if self.i >= self.s.len() {
            return None;
        }
        let mut neg = false;
        if self.s[self.i] == b'+' || self.s[self.i] == b'-' {
            neg = self.s[self.i] == b'-';
            self.i += 1;
        }
        let digits_start = self.i;
        let mut mag: u128 = 0;
        while self.i < self.s.len() {
            let d = match self.s[self.i] {
                c @ b'0'..=b'9' => (c - b'0') as u32,
                c @ b'a'..=b'z' => (c - b'a' + 10) as u32,
                c @ b'A'..=b'Z' => (c - b'A' + 10) as u32,
                _ => break,
            };
            if d >= base {
                break;
            }
            mag = mag.saturating_mul(base as u128).saturating_add(d as u128);
            self.i += 1;
        }
        if self.i == digits_start {
            // No digits: matching failure. scanf ungetc's the lookahead;
            // restore to just past whitespace so a caller looping on
            // failure still makes progress like glibc's buffered reads.
            self.i = start;
            return None;
        }
        if signed {
            if neg {
                Some(-(mag as i128))
            } else {
                Some(mag as i128)
            }
        } else if neg {
            // strtoul-style negation wraps modulo 2^64 upstream; keep the
            // signed magnitude and let the caller's `as` cast wrap.
            Some(-(mag as i128))
        } else {
            Some(mag as i128)
        }
    }

    /// Force progress past one non-ws byte (malformed-input guard).
    fn bump_bad(&mut self) {
        self.skip_ws();
        if self.i < self.s.len() {
            self.i += 1;
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip_ws();
        self.i >= self.s.len()
    }
}

// ---- /proc/sysvipc parsers (primary path) ----

/// Parse one shm line. Returns the entry when >=14 of the 16 scanf
/// conversions succeed; rss/swp default to 0xdead when absent.
fn parse_shm_line(line: &[u8]) -> Option<ShmData> {
    let mut sc = ScanCur::new(line);
    let mut vals: Vec<Option<i128>> = Vec::with_capacity(16);
    // key id mode segsz cprid lprid nattch uid gid cuid cgid atim dtim ctim rss swp
    let specs = [
        (10, true),
        (10, true),
        (8, false),
        (10, false),
        (10, false),
        (10, false),
        (10, false),
        (10, false),
        (10, false),
        (10, false),
        (10, false),
        (10, true),
        (10, true),
        (10, true),
        (10, false),
        (10, false),
    ];
    for &(base, sgn) in &specs {
        vals.push(sc.num(base, sgn));
    }
    let n = vals.iter().take_while(|v| v.is_some()).count();
    if n < 14 {
        return None;
    }
    let g = |i: usize| vals[i].unwrap();
    Some(ShmData {
        perm: IpcStat {
            key: g(0) as i32,
            id: g(1) as i32,
            mode: g(2) as u32,
            uid: g(7) as u32,
            gid: g(8) as u32,
            cuid: g(9) as u32,
            cgid: g(10) as u32,
        },
        segsz: g(3) as u64,
        cprid: g(4) as i32,
        lprid: g(5) as i32,
        nattch: g(6) as u64,
        atim: g(11) as i64,
        dtim: g(12) as i64,
        ctim: g(13) as i64,
        rss: if n > 14 { g(14) as u64 } else { 0xdead },
        swp: if n > 15 { g(15) as u64 } else { 0xdead },
    })
}

/// Parse one msg line — all 14 conversions required.
fn parse_msg_line(line: &[u8]) -> Option<MsgData> {
    let mut sc = ScanCur::new(line);
    let mut p = MsgData::default();
    macro_rules! fld {
        ($base:expr, $sgn:expr, $dst:expr) => {
            match sc.num($base, $sgn) {
                Some(v) => $dst = v as _,
                None => return None,
            }
        };
    }
    fld!(10, true, p.perm.key);
    fld!(10, true, p.perm.id);
    fld!(8, false, p.perm.mode);
    fld!(10, false, p.cbytes);
    fld!(10, false, p.qnum);
    fld!(10, false, p.lspid);
    fld!(10, false, p.lrpid);
    fld!(10, false, p.perm.uid);
    fld!(10, false, p.perm.gid);
    fld!(10, false, p.perm.cuid);
    fld!(10, false, p.perm.cgid);
    fld!(10, true, p.stime);
    fld!(10, true, p.rtime);
    fld!(10, true, p.ctime);
    Some(p)
}

/// `ipc_shm_get_info(id, ...)` — /proc/sysvipc/shm primary, shmctl
/// SHM_STAT fallback. `id < 0` lists all; `id >= 0` matches one.
pub fn ipc_shm_get_info(id: i32) -> Vec<ShmData> {
    // Primary: /proc/sysvipc/shm
    if let Ok(content) = std::fs::read(PATH_PROC_SYSV_SHM) {
        let mut out = Vec::new();
        let mut lines = content.split(|&c| c == b'\n');
        lines.next(); // skip header (C: fgetc to '\n')
        for line in lines {
            if let Some(p) = parse_shm_line(line) {
                if id > -1 {
                    if id == p.perm.id {
                        return vec![p];
                    }
                    continue;
                }
                out.push(p);
            }
        }
        return out;
    }
    // Fallback: SHM_INFO + SHM_STAT index scan.
    shm_fallback(id)
}

fn shm_fallback(id: i32) -> Vec<ShmData> {
    // SAFETY: kernel fills a shmid_ds-sized buffer for SHM_INFO/SHM_STAT.
    unsafe {
        let mut dummy: libc::shmid_ds = std::mem::zeroed();
        let maxid = libc::shmctl(0, SHM_INFO, &mut dummy);
        let mut out = Vec::new();
        if maxid < 0 {
            return out;
        }
        for j in 0..=maxid {
            let mut seg: libc::shmid_ds = std::mem::zeroed();
            let shmid = libc::shmctl(j, SHM_STAT, &mut seg);
            if shmid < 0 || (id > -1 && shmid != id) {
                continue;
            }
            let ipcp = &seg.shm_perm;
            out.push(ShmData {
                perm: IpcStat {
                    key: ipcp.__key,
                    id: shmid,
                    mode: ipcp.mode as u32,
                    uid: ipcp.uid,
                    gid: ipcp.gid,
                    // faithful upstream quirk: cgid <- cuid
                    cuid: ipcp.cuid,
                    cgid: ipcp.cuid,
                },
                segsz: seg.shm_segsz as u64,
                cprid: seg.shm_cpid,
                lprid: seg.shm_lpid,
                nattch: seg.shm_nattch as u64,
                atim: seg.shm_atime as i64,
                dtim: seg.shm_dtime as i64,
                ctim: seg.shm_ctime as i64,
                rss: 0xdead,
                swp: 0xdead,
            });
            if id >= 0 {
                break;
            }
        }
        out
    }
}

/// `ipc_msg_get_info(id, ...)`.
pub fn ipc_msg_get_info(id: i32) -> Vec<MsgData> {
    if let Ok(content) = std::fs::read(PATH_PROC_SYSV_MSG) {
        let mut out = Vec::new();
        let mut lines = content.split(|&c| c == b'\n');
        lines.next();
        for line in lines {
            if let Some(mut p) = parse_msg_line(line) {
                if id > -1 {
                    if id == p.perm.id {
                        // C: msgctl IPC_STAT fills q_qbytes (absent in /proc).
                        // SAFETY: msgctl IPC_STAT into a zeroed msqid_ds.
                        unsafe {
                            let mut seg: libc::msqid_ds = std::mem::zeroed();
                            if libc::msgctl(id, libc::IPC_STAT, &mut seg) != -1 {
                                p.qbytes = seg.msg_qbytes as u64;
                            }
                        }
                        return vec![p];
                    }
                    continue;
                }
                out.push(p);
            }
        }
        return out;
    }
    msg_fallback(id)
}

fn msg_fallback(id: i32) -> Vec<MsgData> {
    // SAFETY: kernel fills msqid_ds for MSG_INFO/MSG_STAT.
    unsafe {
        let mut dummy: libc::msqid_ds = std::mem::zeroed();
        let maxid = libc::msgctl(0, libc::MSG_INFO, &mut dummy);
        let mut out = Vec::new();
        if maxid < 0 {
            return out;
        }
        for j in 0..=maxid {
            let mut seg: libc::msqid_ds = std::mem::zeroed();
            let msgid = libc::msgctl(j, libc::MSG_STAT, &mut seg);
            if msgid < 0 || (id > -1 && msgid != id) {
                continue;
            }
            let ipcp = &seg.msg_perm;
            out.push(MsgData {
                perm: IpcStat {
                    key: ipcp.__key,
                    id: msgid,
                    mode: ipcp.mode as u32,
                    uid: ipcp.uid,
                    gid: ipcp.gid,
                    cuid: ipcp.cuid,
                    cgid: ipcp.cgid,
                },
                cbytes: seg.__msg_cbytes as u64,
                qnum: seg.msg_qnum as u64,
                lspid: seg.msg_lspid,
                lrpid: seg.msg_lrpid,
                stime: seg.msg_stime as i64,
                rtime: seg.msg_rtime as i64,
                ctime: seg.msg_ctime as i64,
                qbytes: seg.msg_qbytes as u64,
            });
            if id >= 0 {
                break;
            }
        }
        out
    }
}

/// One sem record parsed from the whole-file fscanf stream (whitespace,
/// including newlines, is skipped between conversions).
fn parse_sem_record(sc: &mut ScanCur) -> Option<SemData> {
    let mut p = SemData::default();
    macro_rules! fld {
        ($base:expr, $sgn:expr, $dst:expr) => {
            match sc.num($base, $sgn) {
                Some(v) => $dst = v as _,
                None => return None,
            }
        };
    }
    fld!(10, true, p.perm.key);
    fld!(10, true, p.perm.id);
    fld!(8, false, p.perm.mode);
    fld!(10, false, p.nsems);
    fld!(10, false, p.perm.uid);
    fld!(10, false, p.perm.gid);
    fld!(10, false, p.perm.cuid);
    fld!(10, false, p.perm.cgid);
    fld!(10, true, p.otime);
    fld!(10, true, p.ctime);
    Some(p)
}

/// `get_sem_elements(p)` — per-element semctl GETVAL/GETNCNT/GETZCNT/
/// GETPID; exits on failure like C `err()`.
fn get_sem_elements(p: &mut SemData) {
    if p.nsems == 0 || p.perm.id < 0 {
        return;
    }
    p.elements = Vec::with_capacity(p.nsems as usize);
    for _ in 0..p.nsems {
        // SAFETY: semctl with a zeroed semun.val arg.
        let (semval, ncount, zcount, pid) = unsafe {
            let mut arg: libc::c_int = 0;
            let id = p.perm.id;
            let semval = libc::semctl(id, p.elements.len() as i32, libc::GETVAL, &mut arg);
            if semval < 0 {
                err_errno_b(1, b"semctl(GETVAL) failed", errno_now());
            }
            let ncount = libc::semctl(id, p.elements.len() as i32, libc::GETNCNT, &mut arg);
            if ncount < 0 {
                err_errno_b(1, b"semctl(GETNCNT) failed", errno_now());
            }
            let zcount = libc::semctl(id, p.elements.len() as i32, libc::GETZCNT, &mut arg);
            if zcount < 0 {
                err_errno_b(1, b"semctl(GETZCNT) failed", errno_now());
            }
            let pid = libc::semctl(id, p.elements.len() as i32, libc::GETPID, &mut arg);
            if pid < 0 {
                err_errno_b(1, b"semctl(GETPID) failed", errno_now());
            }
            (semval, ncount, zcount, pid)
        };
        p.elements.push(SemElem {
            semval,
            ncount,
            zcount,
            pid,
        });
    }
}

/// `ipc_sem_get_info(id, ...)`.
pub fn ipc_sem_get_info(id: i32) -> Vec<SemData> {
    if let Ok(content) = std::fs::read(PATH_PROC_SYSV_SEM) {
        // C skips the header line, then fscanf's the REST OF THE FILE as
        // one whitespace-insensitive stream (newlines are just ws).
        let mut sc = ScanCur::new(&content);
        // skip header: fgetc to '\n'
        while sc.i < sc.s.len() && sc.s[sc.i] != b'\n' {
            sc.i += 1;
        }
        if sc.i < sc.s.len() {
            sc.i += 1; // consume the '\n'
        }
        let mut out = Vec::new();
        loop {
            // while (feof(f) == 0): attempt one record; EOF during the
            // attempt ends the loop like C's feof flag.
            if sc.at_end() {
                break;
            }
            match parse_sem_record(&mut sc) {
                Some(mut p) => {
                    if id > -1 {
                        if id == p.perm.id {
                            get_sem_elements(&mut p);
                            return vec![p];
                        }
                        continue;
                    }
                    out.push(p);
                }
                None => {
                    // fscanf consumed what it could; if nothing was
                    // consumed at all force progress to mirror glibc's
                    // buffered read-ahead.
                    sc.bump_bad();
                }
            }
        }
        return out;
    }
    sem_fallback(id)
}

fn sem_fallback(id: i32) -> Vec<SemData> {
    // SAFETY: semctl SEM_INFO/SEM_STAT with semun union buffers.
    unsafe {
        #[repr(C)]
        union SemunArg {
            val: libc::c_int,
            buf: *mut libc::c_void,
            array: *mut libc::c_ushort,
        }
        let mut dummy = [0u64; 16];
        let arg = SemunArg {
            array: dummy.as_mut_ptr() as *mut libc::c_ushort,
        };
        let maxid = libc::semctl(0, 0, libc::SEM_INFO, arg);
        let mut out = Vec::new();
        if maxid < 0 {
            return out;
        }
        for j in 0..=maxid {
            let mut semary: libc::semid_ds = std::mem::zeroed();
            let arg2 = SemunArg {
                buf: &mut semary as *mut _ as *mut libc::c_void,
            };
            let semid = libc::semctl(j, 0, libc::SEM_STAT, arg2);
            if semid < 0 || (id > -1 && semid != id) {
                continue;
            }
            let ipcp = &semary.sem_perm;
            let mut p = SemData {
                perm: IpcStat {
                    key: ipcp.__key,
                    id: semid,
                    mode: ipcp.mode as u32,
                    uid: ipcp.uid,
                    gid: ipcp.gid,
                    // faithful upstream quirk: cgid <- cuid
                    cuid: ipcp.cuid,
                    cgid: ipcp.cuid,
                },
                nsems: semary.sem_nsems as u64,
                otime: semary.sem_otime as i64,
                ctime: semary.sem_ctime as i64,
                ..Default::default()
            };
            if id < 0 {
                out.push(p);
                // upstream increments the count twice here; only the
                // sign of the return matters to callers.
            } else {
                get_sem_elements(&mut p);
                out.push(p);
                break;
            }
        }
        out
    }
}

// ---- ipcutils.c limits readers ----

/// `ul_path_read_u64` equivalent: read a sysctl file, parse leading u64.
fn path_read_u64(path: &str) -> Option<u64> {
    let content = std::fs::read(path).ok()?;
    let mut sc = ScanCur::new(&content);
    sc.num(10, false).map(|v| v as u64)
}

/// `ul_path_read_s32` equivalent.
fn path_read_s32(path: &str) -> Option<i32> {
    let content = std::fs::read(path).ok()?;
    let mut sc = ScanCur::new(&content);
    sc.num(10, true).map(|v| v as i32)
}

fn path_exists(path: &str) -> bool {
    // access(path, F_OK)
    // SAFETY: plain access(2).
    unsafe { libc::access(cstr(path.as_bytes()).as_ptr(), libc::F_OK) == 0 }
}

/// `ipc_msg_get_limits(lim)` — /proc/sys/kernel/msg* primary, msgctl
/// IPC_INFO fallback; POSIX mqueue limits always attempted.
pub fn ipc_msg_get_limits(lim: &mut IpcLimits) -> bool {
    *lim = IpcLimits::default();
    if path_exists(PATH_PROC_KERNEL_MSGMNI)
        && path_exists(PATH_PROC_KERNEL_MSGMNB)
        && path_exists(PATH_PROC_KERNEL_MSGMAX)
    {
        match (
            path_read_s32(PATH_PROC_KERNEL_MSGMNI),
            path_read_s32(PATH_PROC_KERNEL_MSGMNB),
            path_read_u64(PATH_PROC_KERNEL_MSGMAX),
        ) {
            (Some(a), Some(b), Some(c)) => {
                lim.msgmni = a;
                lim.msgmnb = b;
                lim.msgmax = c;
            }
            _ => return true,
        }
    } else {
        // SAFETY: msgctl IPC_INFO writes a msginfo into the buffer.
        unsafe {
            let mut mi = [0u64; 8];
            if libc::msgctl(0, libc::IPC_INFO, mi.as_mut_ptr() as *mut libc::msqid_ds) < 0 {
                return true;
            }
            let iv = mi.as_ptr() as *const i32;
            lim.msgmni = *iv.add(4);
            lim.msgmnb = *iv.add(3);
            lim.msgmax = *iv.add(2) as u64;
        }
    }
    // POSIX mqueue limits — fscanf "%"SCNu64, failure -> 0.
    lim.msgmni_posix = path_read_u64(PATH_PROC_POSIX_MSGMNI).unwrap_or(0);
    lim.msgmnb_posix = path_read_u64(PATH_PROC_POSIX_MSGMNB).unwrap_or(0);
    lim.msgmax_posix = path_read_u64(PATH_PROC_POSIX_MSGMAX).unwrap_or(0);
    false
}

/// `ipc_sem_get_limits(lim)` — /proc/sys/kernel/sem fscanf primary,
/// semctl IPC_INFO fallback.
pub fn ipc_sem_get_limits(lim: &mut IpcLimits) -> bool {
    lim.semvmx = 32767; // SEMVMX
    if let Ok(content) = std::fs::read(PATH_PROC_KERNEL_SEM) {
        let mut sc = ScanCur::new(&content);
        let vals: Vec<Option<i128>> = (0..4).map(|_| sc.num(10, true)).collect();
        if vals.iter().all(|v| v.is_some()) {
            lim.semmns = vals[1].unwrap() as i32;
            lim.semopm = vals[2].unwrap() as i32;
            // fscanf order: semmsl semmns semopm semmni (file column order).
            lim.semmni = vals[3].unwrap() as i32;
            lim.semmsl = vals[0].unwrap() as i32;
            return false;
        }
    }
    // fallback: semctl(0,0,IPC_INFO)
    // SAFETY: semun array arg into a seminfo-sized buffer.
    unsafe {
        #[repr(C)]
        union SemunArg {
            val: libc::c_int,
            buf: *mut libc::c_void,
            array: *mut libc::c_ushort,
        }
        // glibc struct seminfo: semmap,semmni,semmns,semmnu,semmsl,semopm,
        // semume,semusz,semvmx,semaem (10 x i32).
        let mut si = [0i32; 10];
        let arg = SemunArg {
            array: si.as_mut_ptr() as *mut libc::c_ushort,
        };
        if libc::semctl(0, 0, libc::IPC_INFO, arg) < 0 {
            return true;
        }
        lim.semmni = si[1];
        lim.semmsl = si[4];
        lim.semmns = si[2];
        lim.semopm = si[5];
    }
    false
}

/// `ipc_shm_get_limits(lim)` — /proc/sys/kernel/shm* primary, shmctl
/// IPC_INFO (shminfo) fallback. Read errors are ignored like C.
pub fn ipc_shm_get_limits(lim: &mut IpcLimits) -> bool {
    lim.shmmin = 1; // SHMMIN
    if path_exists(PATH_PROC_KERNEL_SHMALL)
        && path_exists(PATH_PROC_KERNEL_SHMMAX)
        && path_exists(PATH_PROC_KERNEL_SHMMNI)
    {
        if let Some(v) = path_read_u64(PATH_PROC_KERNEL_SHMALL) {
            lim.shmall = v;
        }
        if let Some(v) = path_read_u64(PATH_PROC_KERNEL_SHMMAX) {
            lim.shmmax = v;
        }
        if let Some(v) = path_read_u64(PATH_PROC_KERNEL_SHMMNI) {
            lim.shmmni = v;
        }
    } else {
        // SAFETY: shmctl IPC_INFO writes struct shminfo (5 x i32:
        // shmmax, shmmin, shmmni, shmseg, shmall).
        unsafe {
            let mut buf = [0i32; 8];
            if libc::shmctl(0, libc::IPC_INFO, buf.as_mut_ptr() as *mut libc::shmid_ds) < 0 {
                return true;
            }
            lim.shmmni = buf[2] as u64;
            lim.shmall = buf[4] as u64;
            lim.shmmax = buf[0] as u64;
        }
    }
    false
}

// ---- strutils.c: size_to_human_string (SIZE_SUFFIX_1LETTER path) ----

/// `get_exp(n)` — exponent (2^x = n) in range KiB..EiB.
fn get_exp(n: u64) -> u32 {
    let mut shft = 10u32;
    while shft <= 60 {
        if n < (1u64 << shft) {
            break;
        }
        shft += 10;
    }
    shft - 10
}

/// `size_to_human_string(SIZE_SUFFIX_1LETTER, bytes)` — 1-letter suffix,
/// one fractional digit, C-locale decimal point.
pub fn size_to_human_1letter(bytes: u64) -> String {
    let letters = b"BKMGTPE";
    let exp = get_exp(bytes);
    let c = letters[(if exp != 0 { exp / 10 } else { 0 }) as usize] as char;
    let dec = if exp != 0 {
        bytes / (1u64 << exp)
    } else {
        bytes
    };
    let mut frac = if exp != 0 { bytes % (1u64 << exp) } else { 0 };
    let mut dec_out = dec;

    // round to 1 digit after the decimal point (SIZE_DECIMAL_2DIGITS off)
    if frac != 0 {
        // u64 multiply wraps in C; wrapping_mul matches.
        frac = if frac >= u64::MAX / 1000 {
            frac.wrapping_div(1024).wrapping_mul(1000) / (1u64 << (exp - 10))
        } else {
            frac.wrapping_mul(1000) / (1u64 << exp)
        };
        frac = ((frac + 50) / 100) * 10;
        if frac == 100 {
            dec_out = dec_out.wrapping_add(1);
            frac = 0;
        }
    }
    let suffix = c.to_string();
    if frac != 0 {
        // frac is a nonzero multiple of 10 in 10..=90; C prints "%02u"
        // then strips one trailing '0' -> a single digit 1-9.
        format!("{}.{}{}", dec_out, frac / 10, suffix)
    } else {
        format!("{}{}", dec_out, suffix)
    }
}

// ---- misc libc helpers ----

/// getpwuid -> pw_name bytes (None when no passwd entry).
fn user_name(uid: u32) -> Option<Vec<u8>> {
    // SAFETY: getpwuid returns a static passwd or NULL.
    unsafe {
        let p = libc::getpwuid(uid as libc::uid_t);
        if p.is_null() {
            return None;
        }
        let s = (*p).pw_name;
        if s.is_null() {
            return None;
        }
        let mut v = Vec::new();
        let mut q = s;
        while *q != 0 {
            v.push(*q as u8);
            q = q.add(1);
        }
        Some(v)
    }
}

/// getgrgid -> gr_name bytes.
fn group_name(gid: u32) -> Option<Vec<u8>> {
    // SAFETY: getgrgid returns a static group or NULL.
    unsafe {
        let g = libc::getgrgid(gid as libc::gid_t);
        if g.is_null() {
            return None;
        }
        let s = (*g).gr_name;
        if s.is_null() {
            return None;
        }
        let mut v = Vec::new();
        let mut q = s;
        while *q != 0 {
            v.push(*q as u8);
            q = q.add(1);
        }
        Some(v)
    }
}

/// getpagesize().
fn page_size() -> u64 {
    // SAFETY: sysconf is always safe.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as u64 }
}

// ---- output helpers ----

/// Right-justified pad (C `%Ns`).
fn pad_left(data: &[u8], width: usize, prec: Option<usize>) -> Vec<u8> {
    let mut v: Vec<u8> = match prec {
        Some(p) => data.iter().take(p).cloned().collect(),
        None => data.to_vec(),
    };
    if v.len() < width {
        let mut out = vec![b' '; width - v.len()];
        out.append(&mut v);
        return out;
    }
    v
}

/// Left-justified pad (C `%-Ns`).
fn pad_right(data: &[u8], width: usize, prec: Option<usize>) -> Vec<u8> {
    let mut v: Vec<u8> = match prec {
        Some(p) => data.iter().take(p).cloned().collect(),
        None => data.to_vec(),
    };
    if v.len() < width {
        v.resize(width, b' ');
    }
    v
}

fn push_num(out: &mut Vec<u8>, n: i64, width: i32, left: bool, base: u32) {
    let s = match base {
        8 => format!("{:o}", n as u64),
        16 => format!("{:x}", n as u64),
        _ => format!("{}", n),
    };
    let w = width.unsigned_abs() as usize;
    if left {
        out.extend_from_slice(&pad_right(s.as_bytes(), w, None));
    } else {
        out.extend_from_slice(&pad_left(s.as_bytes(), w, None));
    }
}

fn push_unum(out: &mut Vec<u8>, n: u64, width: i32, left: bool) {
    let s = format!("{}", n);
    let w = width.unsigned_abs() as usize;
    if left {
        out.extend_from_slice(&pad_right(s.as_bytes(), w, None));
    } else {
        out.extend_from_slice(&pad_left(s.as_bytes(), w, None));
    }
}

/// `ipc_print_perms` owner cell: `%-10s` name or `%-10u` uid — NO
/// precision truncation (long names overflow the column, faithfully).
fn perm_name_cell(name: Option<Vec<u8>>, num: u32) -> Vec<u8> {
    match name {
        Some(n) => pad_right(&n, 10, None),
        None => pad_right(format!("{}", num).as_bytes(), 10, None),
    }
}

fn perm_user_cell(uid: u32) -> Vec<u8> {
    perm_name_cell(user_name(uid), uid)
}

fn perm_group_cell(gid: u32) -> Vec<u8> {
    perm_name_cell(group_name(gid), gid)
}

/// `ipc_print_perms(f, is)` — id, mode&0777, cuid, cgid, uid, gid.
pub fn ipc_print_perms(is: &IpcStat) -> Vec<u8> {
    let mut out = Vec::new();
    push_num(&mut out, is.id as i64, -10, true, 10);
    out.push(b' ');
    push_num(&mut out, (is.mode & 0o777) as i64, -10, true, 8);
    out.push(b' ');
    out.extend_from_slice(&perm_user_cell(is.cuid));
    out.push(b' ');
    out.extend_from_slice(&perm_group_cell(is.cgid));
    out.push(b' ');
    out.extend_from_slice(&perm_user_cell(is.uid));
    out.push(b' ');
    out.extend_from_slice(&perm_group_cell(is.gid));
    out.push(b'\n');
    out
}

/// `ipc_print_size(unit, msg, size, end, width)` — builds the bytes C
/// would printf. `msg` None => no label.
pub fn ipc_print_size(
    unit: i32,
    msg: Option<&[u8]>,
    size: u64,
    end: Option<&[u8]>,
    width: i32,
) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(m) = msg {
        if m.last() == Some(&b'=') {
            out.extend_from_slice(m);
        } else {
            out.extend_from_slice(m);
            match unit {
                IPC_UNIT_BYTES => out.extend_from_slice(b" (bytes) = "),
                IPC_UNIT_KB => out.extend_from_slice(b" (kbytes) = "),
                _ => out.extend_from_slice(b" = "),
            }
        }
    }
    let w = width.unsigned_abs() as usize;
    let left = width < 0;
    match unit {
        IPC_UNIT_DEFAULT | IPC_UNIT_BYTES => push_unum(&mut out, size, width, left),
        IPC_UNIT_KB => push_unum(&mut out, size / 1024, width, left),
        IPC_UNIT_HUMAN => {
            let h = size_to_human_1letter(size);
            if left {
                out.extend_from_slice(&pad_right(h.as_bytes(), w, None));
            } else {
                out.extend_from_slice(&pad_left(h.as_bytes(), w, None));
            }
        }
        _ => unreachable!(),
    }
    if let Some(e) = end {
        out.extend_from_slice(e);
    }
    out
}

// ---- ctime64: static-buffer semantics ----

thread_local! {
    /// C `ctime64` uses one static buffer shared by every call; a failed
    /// ctime_r leaves the previous contents in place.
    static CTIME_BUF: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `ctime64(&t)` — returns the buffer contents (full ctime string incl.
/// trailing newline). `skip4` mirrors C's `ctime64(...) + 4`.
fn ctime_field(t: i64, skip4: bool) -> Vec<u8> {
    CTIME_BUF.with(|cell| {
        let mut buf = cell.borrow_mut();
        // SAFETY: ctime_r writes at most 26 bytes into a 64-byte buf.
        unsafe {
            let mut raw = [0u8; 64];
            let tt = t as libc::time_t;
            let r = libc::ctime_r(&tt, raw.as_mut_ptr() as *mut libc::c_char);
            if !r.is_null() {
                let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                *buf = raw[..end].to_vec();
            }
            // on NULL return C keeps stale buffer contents — buf unchanged
        }
        let mut v = buf.clone();
        if skip4 && v.len() >= 4 {
            v.drain(..4);
        }
        v
    })
}

/// `%-N.Ms` / `%-Ns` left-justified field from raw bytes.
fn fld_left(data: &[u8], width: usize, prec: Option<usize>) -> Vec<u8> {
    let mut v: Vec<u8> = match prec {
        Some(p) => data.iter().take(p).cloned().collect(),
        None => data.to_vec(),
    };
    if v.len() < width {
        v.resize(width, b' ');
    }
    v
}

/// `%-N.Ms` time field: ctime bytes truncated to `prec`, padded to `width`.
fn time_fld(t: i64, skip4: bool, width: usize, prec: usize) -> Vec<u8> {
    fld_left(&ctime_field(t, skip4), width, Some(prec))
}

/// Literal "Not set" field (same pad rules).
fn notset_fld(width: usize, prec: usize) -> Vec<u8> {
    fld_left(b"Not set", width, Some(prec))
}

/// `%-Nd` signed decimal, left-justified.
fn i32_l(v: i32, w: usize) -> Vec<u8> {
    fld_left(format!("{}", v).as_bytes(), w, None)
}

/// `%-8d` style signed decimal.
fn i32_l8(v: i32) -> Vec<u8> {
    i32_l(v, 8)
}

/// `%-Nu` unsigned decimal (pid_t reinterpreted), left-justified.
fn u32_l(v: u32, w: usize) -> Vec<u8> {
    fld_left(format!("{}", v).as_bytes(), w, None)
}

/// `%5d` right-justified signed.
fn i32_r(v: i32, w: usize) -> Vec<u8> {
    let s = format!("{}", v);
    pad_left(s.as_bytes(), w, None)
}

/// `%-Nju` u64 decimal left-justified.
fn u64_l(v: u64, w: usize) -> Vec<u8> {
    fld_left(format!("{}", v).as_bytes(), w, None)
}

/// `%-No` octal left-justified.
fn oct_l(v: u32, w: usize) -> Vec<u8> {
    fld_left(format!("{:o}", v).as_bytes(), w, None)
}

/// `%#o` — octal with leading 0 when nonzero.
fn hash_oct(v: u32) -> Vec<u8> {
    if v == 0 {
        b"0".to_vec()
    } else {
        let mut o = format!("{:o}", v).into_bytes();
        o.insert(0, b'0');
        o
    }
}

/// `0x%08x` of a signed key (two's-complement hex).
fn key_hex(k: i32) -> Vec<u8> {
    format!("0x{:08x} ", k as u32).into_bytes()
}

/// Status cell pair for shm default rows: `%-6s %-6s` of dest/locked.
fn shm_status_cells(mode: u32) -> (Vec<u8>, Vec<u8>) {
    const SHM_DEST: u32 = 0o1000;
    const SHM_LOCKED: u32 = 0o2000;
    (
        fld_left(if mode & SHM_DEST != 0 { b"dest" } else { b" " }, 6, None),
        fld_left(
            if mode & SHM_LOCKED != 0 {
                b"locked"
            } else {
                b" "
            },
            6,
            None,
        ),
    )
}

// ---- do_shm ----

/// `do_shm(format, unit)`.
pub fn do_shm(format: i32, unit: i32) {
    let mut out: Vec<u8> = Vec::new();
    const LIMITS: i32 = 1;
    const STATUS: i32 = 2;
    const CREATOR: i32 = 3;
    const TIME: i32 = 4;
    const PID: i32 = 5;

    match format {
        LIMITS => {
            let mut lim = IpcLimits::default();
            if ipc_shm_get_limits(&mut lim) {
                out.extend_from_slice(b"unable to fetch shared memory limits\n");
                stdout_write_bytes(&out);
                return;
            }
            out.extend_from_slice(b"------ Shared Memory Limits --------\n");
            out.extend_from_slice(format!("max number of segments = {}\n", lim.shmmni).as_bytes());
            let u = if unit == IPC_UNIT_DEFAULT {
                IPC_UNIT_KB
            } else {
                unit
            };
            out.extend_from_slice(&ipc_print_size(
                u,
                Some(b"max seg size"),
                lim.shmmax,
                Some(b"\n"),
                0,
            ));
            let pgsz = page_size();
            if unit == IPC_UNIT_KB || unit == IPC_UNIT_DEFAULT {
                let mut tmp = lim.shmall.wrapping_mul(pgsz / 1024);
                if lim.shmall != 0 && tmp / lim.shmall != pgsz / 1024 {
                    tmp = u64::MAX - (u64::MAX % (pgsz / 1024));
                }
                out.extend_from_slice(&ipc_print_size(
                    IPC_UNIT_DEFAULT,
                    Some(b"max total shared memory (kbytes)"),
                    tmp,
                    Some(b"\n"),
                    0,
                ));
            } else {
                let mut tmp = lim.shmall.wrapping_mul(pgsz);
                if lim.shmall != 0 && tmp / lim.shmall != pgsz {
                    tmp = u64::MAX - (u64::MAX % pgsz);
                }
                out.extend_from_slice(&ipc_print_size(
                    unit,
                    Some(b"max total shared memory"),
                    tmp,
                    Some(b"\n"),
                    0,
                ));
            }
            let u2 = if unit == IPC_UNIT_DEFAULT {
                IPC_UNIT_BYTES
            } else {
                unit
            };
            out.extend_from_slice(&ipc_print_size(
                u2,
                Some(b"min seg size"),
                lim.shmmin,
                Some(b"\n"),
                0,
            ));
            stdout_write_bytes(&out);
            return;
        }
        STATUS => {
            // SAFETY: SHM_INFO writes struct shm_info into the buffer head.
            let info = unsafe {
                #[repr(C)]
                struct ShmInfo {
                    used_ids: i32,
                    _pad: i32,
                    shm_tot: i64,
                    shm_rss: i64,
                    shm_swp: i64,
                    swap_attempts: i64,
                    swap_successes: i64,
                }
                let mut ds: libc::shmid_ds = std::mem::zeroed();
                if libc::shmctl(0, SHM_INFO, &mut ds) < 0 {
                    out.extend_from_slice(b"kernel not configured for shared memory\n");
                    stdout_write_bytes(&out);
                    return;
                }
                let si = &*(&ds as *const libc::shmid_ds as *const ShmInfo);
                (
                    si.used_ids,
                    si.shm_tot,
                    si.shm_rss,
                    si.shm_swp,
                    si.swap_attempts,
                    si.swap_successes,
                )
            };
            out.extend_from_slice(b"------ Shared Memory Status --------\n");
            out.extend_from_slice(
                format!(
                    "segments allocated {}\npages allocated {}\npages resident  {}\npages swapped   {}\nSwap performance: {} attempts\t {} successes\n",
                    info.0, info.1, info.2, info.3, info.4, info.5
                )
                .as_bytes(),
            );
            stdout_write_bytes(&out);
            return;
        }
        _ => {}
    }
    match format {
        CREATOR => {
            out.extend_from_slice(b"------ Shared Memory Segment Creators/Owners --------\n");
            hdr6(
                &mut out,
                &[b"shmid", b"perms", b"cuid", b"cgid", b"uid", b"gid"],
                10,
            );
        }
        TIME => {
            out.extend_from_slice(b"------ Shared Memory Attach/Detach/Change Times --------\n");
            hdr5w(
                &mut out,
                &[b"shmid", b"owner", b"attached", b"detached", b"changed"],
                &[10, 10, 20, 20, 20],
            );
        }
        PID => {
            out.extend_from_slice(b"------ Shared Memory Creator/Last-op PIDs --------\n");
            hdr4(&mut out, &[b"shmid", b"owner", b"cpid", b"lpid"], 10);
        }
        _ => {
            out.extend_from_slice(b"------ Shared Memory Segments --------\n");
            let sizecol: &[u8] = if unit == IPC_UNIT_HUMAN {
                b"size"
            } else {
                b"bytes"
            };
            let mut h = Vec::new();
            for (i, c) in [
                b"key".as_slice(),
                b"shmid".as_slice(),
                b"owner".as_slice(),
                b"perms".as_slice(),
                sizecol,
                b"nattch".as_slice(),
            ]
            .iter()
            .enumerate()
            {
                let _ = i;
                h.extend_from_slice(&fld_left(c, 10, None));
                h.push(b' ');
            }
            h.extend_from_slice(&fld_left(b"status", 12, None));
            h.push(b'\n');
            out.extend_from_slice(&h);
        }
    }

    let list = ipc_shm_get_info(-1);
    if list.is_empty() {
        stdout_write_bytes(&out);
        return;
    }
    for d in &list {
        if format == CREATOR {
            out.extend_from_slice(&ipc_print_perms(&d.perm));
            continue;
        }
        let pw = user_name(d.perm.uid);
        match format {
            TIME => {
                out.extend_from_slice(&i32_l(d.perm.id, 10));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.push(b' ');
                out.extend_from_slice(&opt_time(d.atim, 20, 16));
                out.push(b' ');
                out.extend_from_slice(&opt_time(d.dtim, 20, 16));
                out.push(b' ');
                out.extend_from_slice(&opt_time_always(d.ctim, 20, 16));
                out.push(b'\n');
            }
            PID => {
                out.extend_from_slice(&i32_l(d.perm.id, 10));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.extend_from_slice(b" ");
                out.extend_from_slice(&u32_l(d.cprid as u32, 10));
                out.push(b' ');
                out.extend_from_slice(&u32_l(d.lprid as u32, 10));
                out.push(b'\n');
            }
            _ => {
                out.extend_from_slice(&key_hex(d.perm.key));
                out.extend_from_slice(&i32_l(d.perm.id, 10));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.push(b' ');
                out.extend_from_slice(&oct_l(d.perm.mode & 0o777, 10));
                out.push(b' ');
                if unit == IPC_UNIT_HUMAN {
                    out.extend_from_slice(&ipc_print_size(unit, None, d.segsz, Some(b"    "), 6));
                } else {
                    out.extend_from_slice(&ipc_print_size(unit, None, d.segsz, None, -10));
                }
                out.push(b' ');
                out.extend_from_slice(&u64_l(d.nattch, 10));
                out.push(b' ');
                let (a, b) = shm_status_cells(d.perm.mode);
                out.extend_from_slice(&a);
                out.push(b' ');
                out.extend_from_slice(&b);
                out.push(b'\n');
            }
        }
    }
    stdout_write_bytes(&out);
}

/// `%-10.10s` owner or `%-10u` fallback using a prefetched pw_name.
fn owner_field_uid(uid: u32, pw: Option<Vec<u8>>) -> Vec<u8> {
    match pw {
        Some(n) => pad_right(&n, 10, Some(10)),
        None => pad_right(format!("{}", uid).as_bytes(), 10, None),
    }
}

/// TIME cell: `t ? ctime64(&t)+4 : "Not set"` at `%-width.prec`.
fn opt_time(t: i64, w: usize, p: usize) -> Vec<u8> {
    if t != 0 {
        time_fld(t, true, w, p)
    } else {
        notset_fld(w, p)
    }
}

/// Unconditional ctime cell (shm ctim) — `%-width.prec` of ctime+4.
fn opt_time_always(t: i64, w: usize, p: usize) -> Vec<u8> {
    time_fld(t, true, w, p)
}

fn hdr6(out: &mut Vec<u8>, cols: &[&[u8]], w: usize) {
    let mut h = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        if i > 0 {
            h.push(b' ');
        }
        h.extend_from_slice(&fld_left(c, w, None));
    }
    h.push(b'\n');
    out.extend_from_slice(&h);
}

fn hdr4(out: &mut Vec<u8>, cols: &[&[u8]], w: usize) {
    hdr6(out, cols, w);
}

fn hdr5w(out: &mut Vec<u8>, cols: &[&[u8]], ws: &[usize]) {
    let mut h = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        if i > 0 {
            h.push(b' ');
        }
        h.extend_from_slice(&fld_left(c, ws[i], None));
    }
    h.push(b'\n');
    out.extend_from_slice(&h);
}

// ---- do_sem ----

/// `do_sem(format)` — no unit parameter (sem ignores -b/--human).
pub fn do_sem(format: i32) {
    let mut out: Vec<u8> = Vec::new();
    const LIMITS: i32 = 1;
    const STATUS: i32 = 2;
    const CREATOR: i32 = 3;
    const TIME: i32 = 4;
    // PID falls through with no header and empty rows, like C.

    match format {
        LIMITS => {
            let mut lim = IpcLimits::default();
            if ipc_sem_get_limits(&mut lim) {
                out.extend_from_slice(b"unable to fetch semaphore limits\n");
                stdout_write_bytes(&out);
                return;
            }
            out.extend_from_slice(b"------ Semaphore Limits --------\n");
            out.extend_from_slice(format!("max number of arrays = {}\n", lim.semmni).as_bytes());
            out.extend_from_slice(
                format!("max semaphores per array = {}\n", lim.semmsl).as_bytes(),
            );
            out.extend_from_slice(
                format!("max semaphores system wide = {}\n", lim.semmns).as_bytes(),
            );
            out.extend_from_slice(format!("max ops per semop call = {}\n", lim.semopm).as_bytes());
            out.extend_from_slice(format!("semaphore max value = {}\n", lim.semvmx).as_bytes());
            stdout_write_bytes(&out);
            return;
        }
        STATUS => {
            // SAFETY: SEM_INFO fills a glibc-layout seminfo (10 x i32).
            let (usz, aem) = unsafe {
                let mut si: libc::seminfo = std::mem::zeroed();
                let rc = libc::semctl(
                    0,
                    0,
                    libc::SEM_INFO,
                    &mut si as *mut libc::seminfo as *mut libc::c_ushort,
                );
                if rc < 0 {
                    (None, None)
                } else {
                    (Some(si.semusz), Some(si.semaem))
                }
            };
            match (usz, aem) {
                (Some(u), Some(a)) => {
                    out.extend_from_slice(b"------ Semaphore Status --------\n");
                    out.extend_from_slice(format!("used arrays = {}\n", u).as_bytes());
                    out.extend_from_slice(format!("allocated semaphores = {}\n", a).as_bytes());
                }
                _ => out.extend_from_slice(b"kernel not configured for semaphores\n"),
            }
            stdout_write_bytes(&out);
            return;
        }
        CREATOR => {
            out.extend_from_slice(b"------ Semaphore Arrays Creators/Owners --------\n");
            hdr6(
                &mut out,
                &[b"semid", b"perms", b"cuid", b"cgid", b"uid", b"gid"],
                10,
            );
        }
        TIME => {
            out.extend_from_slice(b"------ Semaphore Operation/Change Times --------\n");
            hdr5w(
                &mut out,
                &[b"semid", b"owner", b"last-op", b"last-changed"],
                &[8, 10, 26, 26],
            );
        }
        5 => {} // PID: C `break` — no header
        _ => {
            out.extend_from_slice(b"------ Semaphore Arrays --------\n");
            hdr5(
                &mut out,
                &[b"key", b"semid", b"owner", b"perms", b"nsems"],
                10,
            );
        }
    }

    let list = ipc_sem_get_info(-1);
    if list.is_empty() {
        stdout_write_bytes(&out);
        return;
    }
    for d in &list {
        if format == CREATOR {
            out.extend_from_slice(&ipc_print_perms(&d.perm));
            continue;
        }
        let pw = user_name(d.perm.uid);
        match format {
            TIME => {
                out.extend_from_slice(&i32_l8(d.perm.id));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.push(b' ');
                out.push(b' ');
                out.extend_from_slice(&time_or_notset(d.otime, 26, 24, false));
                out.push(b' ');
                out.extend_from_slice(&time_or_notset_always(d.ctime, 26, 24, false));
                out.push(b'\n');
            }
            5 => {} // PID: C `break` — row prints nothing
            _ => {
                out.extend_from_slice(&key_hex(d.perm.key));
                out.extend_from_slice(&i32_l(d.perm.id, 10));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.push(b' ');
                out.extend_from_slice(&oct_l(d.perm.mode & 0o777, 10));
                out.push(b' ');
                out.extend_from_slice(&u64_l(d.nsems, 10));
                out.push(b'\n');
            }
        }
    }
    stdout_write_bytes(&out);
}

fn hdr5(out: &mut Vec<u8>, cols: &[&[u8]], w: usize) {
    let mut h = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        if i > 0 {
            h.push(b' ');
        }
        h.extend_from_slice(&fld_left(c, w, None));
    }
    h.push(b'\n');
    out.extend_from_slice(&h);
}

/// `t ? ctime64(&t) : "Not set"` at `%-w.p` — `skip4` selects the +4 form.
fn time_or_notset(t: i64, w: usize, p: usize, skip4: bool) -> Vec<u8> {
    if t != 0 {
        time_fld(t, skip4, w, p)
    } else {
        notset_fld(w, p)
    }
}

fn time_or_notset_always(t: i64, w: usize, p: usize, skip4: bool) -> Vec<u8> {
    time_fld(t, skip4, w, p)
}

// ---- do_msg ----

/// `do_msg(format, unit)`.
pub fn do_msg(format: i32, unit: i32) {
    let mut out: Vec<u8> = Vec::new();
    const LIMITS: i32 = 1;
    const STATUS: i32 = 2;
    const CREATOR: i32 = 3;
    const TIME: i32 = 4;
    const PID: i32 = 5;

    match format {
        LIMITS => {
            let mut lim = IpcLimits::default();
            if ipc_msg_get_limits(&mut lim) {
                out.extend_from_slice(b"unable to fetch message limits\n");
                stdout_write_bytes(&out);
                return;
            }
            out.extend_from_slice(b"------ Messages Limits --------\n");
            out.extend_from_slice(format!("max queues system wide = {}\n", lim.msgmni).as_bytes());
            let u = if unit == IPC_UNIT_DEFAULT {
                IPC_UNIT_BYTES
            } else {
                unit
            };
            out.extend_from_slice(&ipc_print_size(
                u,
                Some(b"max size of message"),
                lim.msgmax,
                Some(b"\n"),
                0,
            ));
            out.extend_from_slice(&ipc_print_size(
                u,
                Some(b"default max size of queue"),
                lim.msgmnb as u64,
                Some(b"\n"),
                0,
            ));
            stdout_write_bytes(&out);
            return;
        }
        STATUS => {
            // SAFETY: MSG_INFO writes a msginfo at the head of the buffer.
            let rc_info = unsafe {
                let mut ds: libc::msqid_ds = std::mem::zeroed();
                let rc = libc::msgctl(0, libc::MSG_INFO, &mut ds);
                if rc < 0 {
                    None
                } else {
                    let mi = &*(&ds as *const libc::msqid_ds as *const libc::msginfo);
                    Some((mi.msgpool, mi.msgmap, mi.msgtql))
                }
            };
            match rc_info {
                Some((pool, map, tql)) => {
                    out.extend_from_slice(b"------ Messages Status --------\n");
                    out.extend_from_slice(format!("allocated queues = {}\n", pool).as_bytes());
                    out.extend_from_slice(format!("used headers = {}\n", map).as_bytes());
                    let end: &[u8] = if unit == IPC_UNIT_DEFAULT {
                        b" bytes\n"
                    } else {
                        b"\n"
                    };
                    out.extend_from_slice(&ipc_print_size(
                        unit,
                        Some(b"used space"),
                        tql as i64 as u64,
                        Some(end),
                        0,
                    ));
                }
                None => out.extend_from_slice(b"kernel not configured for message queues\n"),
            }
            stdout_write_bytes(&out);
            return;
        }
        CREATOR => {
            out.extend_from_slice(b"------ Message Queues Creators/Owners --------\n");
            hdr6(
                &mut out,
                &[b"msqid", b"perms", b"cuid", b"cgid", b"uid", b"gid"],
                10,
            );
        }
        TIME => {
            out.extend_from_slice(b"------ Message Queues Send/Recv/Change Times --------\n");
            hdr5w(
                &mut out,
                &[b"msqid", b"owner", b"send", b"recv", b"change"],
                &[8, 10, 20, 20, 20],
            );
        }
        PID => {
            out.extend_from_slice(b"------ Message Queues PIDs --------\n");
            hdr4(&mut out, &[b"msqid", b"owner", b"lspid", b"lrpid"], 10);
        }
        _ => {
            out.extend_from_slice(b"------ Message Queues --------\n");
            let sizecol: &[u8] = if unit == IPC_UNIT_HUMAN {
                b"size"
            } else {
                b"used-bytes"
            };
            let mut h = Vec::new();
            for c in [
                b"key".as_slice(),
                b"msqid".as_slice(),
                b"owner".as_slice(),
                b"perms".as_slice(),
            ] {
                h.extend_from_slice(&fld_left(c, 10, None));
                h.push(b' ');
            }
            h.extend_from_slice(&fld_left(sizecol, 12, None));
            h.push(b' ');
            h.extend_from_slice(&fld_left(b"messages", 12, None));
            h.push(b'\n');
            out.extend_from_slice(&h);
        }
    }

    let list = ipc_msg_get_info(-1);
    if list.is_empty() {
        stdout_write_bytes(&out);
        return;
    }
    for d in &list {
        if format == CREATOR {
            out.extend_from_slice(&ipc_print_perms(&d.perm));
            continue;
        }
        let pw = user_name(d.perm.uid);
        match format {
            TIME => {
                out.extend_from_slice(&i32_l8(d.perm.id));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.push(b' ');
                out.extend_from_slice(&opt_time(d.stime, 20, 16));
                out.push(b' ');
                out.extend_from_slice(&opt_time(d.rtime, 20, 16));
                out.push(b' ');
                out.extend_from_slice(&opt_time_always(d.ctime, 20, 16));
                out.push(b'\n');
            }
            PID => {
                out.extend_from_slice(&i32_l8(d.perm.id));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.extend_from_slice(b"  ");
                out.extend_from_slice(&i32_r(d.lspid, 5));
                out.extend_from_slice(b"     ");
                out.extend_from_slice(&i32_r(d.lrpid, 5));
                out.push(b'\n');
            }
            _ => {
                out.extend_from_slice(&key_hex(d.perm.key));
                out.extend_from_slice(&i32_l(d.perm.id, 10));
                out.push(b' ');
                out.extend_from_slice(&owner_field_uid(d.perm.uid, pw.clone()));
                out.push(b' ');
                out.extend_from_slice(&oct_l(d.perm.mode & 0o777, 10));
                out.push(b' ');
                if unit == IPC_UNIT_HUMAN {
                    out.extend_from_slice(&ipc_print_size(
                        unit,
                        None,
                        d.cbytes,
                        Some(b"      "),
                        6,
                    ));
                } else {
                    out.extend_from_slice(&ipc_print_size(unit, None, d.cbytes, None, -12));
                }
                out.push(b' ');
                out.extend_from_slice(&u64_l(d.qnum, 12));
                out.push(b'\n');
            }
        }
    }
    stdout_write_bytes(&out);
}

// ---- print_* (specific id) ----

/// `print_shm(shmid, unit)`.
pub fn print_shm(shmid: i32, unit: i32) {
    let mut out: Vec<u8> = Vec::new();
    let list = ipc_shm_get_info(shmid);
    if list.is_empty() {
        warnx_b(format!("id {} not found", shmid).as_bytes());
        return;
    }
    let d = &list[0];
    out.extend_from_slice(format!("\nShared memory Segment shmid={}\n", shmid).as_bytes());
    out.extend_from_slice(
        format!(
            "uid={}\tgid={}\tcuid={}\tcgid={}\n",
            d.perm.uid, d.perm.gid, d.perm.cuid, d.perm.cgid
        )
        .as_bytes(),
    );
    out.extend_from_slice(
        format!(
            "mode={:#o}\taccess_perms={:#o}\n",
            d.perm.mode,
            d.perm.mode & 0o777
        )
        .as_bytes(),
    );
    // %#o without Rust's 0o prefix — rebuild manually
    let mode_s = hash_oct(d.perm.mode);
    let acc_s = hash_oct(d.perm.mode & 0o777);
    // (the format! above used Rust {:#o} which prints 0o — fix by
    //  rebuilding this line)
    out.truncate(
        out.len()
            - format!(
                "mode={:#o}\taccess_perms={:#o}\n",
                d.perm.mode,
                d.perm.mode & 0o777
            )
            .len(),
    );
    out.extend_from_slice(b"mode=");
    out.extend_from_slice(&mode_s);
    out.extend_from_slice(b"\taccess_perms=");
    out.extend_from_slice(&acc_s);
    out.push(b'\n');
    let label: &[u8] = if unit == IPC_UNIT_HUMAN {
        b"size="
    } else {
        b"bytes="
    };
    out.extend_from_slice(&ipc_print_size(unit, Some(label), d.segsz, Some(b"\t"), 0));
    out.extend_from_slice(
        format!(
            "lpid={}\tcpid={}\tnattch={}\n",
            d.lprid as u32, d.cprid as u32, d.nattch as i64
        )
        .as_bytes(),
    );
    out.extend_from_slice(b"att_time=");
    out.extend_from_slice(&opt_time_full(d.atim, 26, 24));
    out.push(b'\n');
    out.extend_from_slice(b"det_time=");
    out.extend_from_slice(&opt_time_full(d.dtim, 26, 24));
    out.push(b'\n');
    out.extend_from_slice(b"change_time=");
    out.extend_from_slice(&time_fld(d.ctim, false, 26, 24));
    out.push(b'\n');
    out.push(b'\n');
    stdout_write_bytes(&out);
}

/// `%-26.24s` of `t ? ctime64(&t) : "Not set"` — full ctime, no +4.
fn opt_time_full(t: i64, w: usize, p: usize) -> Vec<u8> {
    if t != 0 {
        time_fld(t, false, w, p)
    } else {
        notset_fld(w, p)
    }
}

/// `print_msg(msgid, unit)`.
pub fn print_msg(msgid: i32, unit: i32) {
    let mut out: Vec<u8> = Vec::new();
    let list = ipc_msg_get_info(msgid);
    if list.is_empty() {
        warnx_b(format!("id {} not found", msgid).as_bytes());
        return;
    }
    let d = &list[0];
    out.extend_from_slice(format!("\nMessage Queue msqid={}\n", msgid).as_bytes());
    out.extend_from_slice(
        format!(
            "uid={}\tgid={}\tcuid={}\tcgid={}\tmode={}\n",
            d.perm.uid,
            d.perm.gid,
            d.perm.cuid,
            d.perm.cgid,
            hash_oct_str(d.perm.mode)
        )
        .as_bytes(),
    );
    let lc: &[u8] = if unit == IPC_UNIT_HUMAN {
        b"csize="
    } else {
        b"cbytes="
    };
    out.extend_from_slice(&ipc_print_size(unit, Some(lc), d.cbytes, Some(b"\t"), 0));
    let lq: &[u8] = if unit == IPC_UNIT_HUMAN {
        b"qsize="
    } else {
        b"qbytes="
    };
    out.extend_from_slice(&ipc_print_size(unit, Some(lq), d.qbytes, Some(b"\t"), 0));
    out.extend_from_slice(
        format!(
            "qnum={}\tlspid={}\tlrpid={}\n",
            d.qnum as i64, d.lspid, d.lrpid
        )
        .as_bytes(),
    );
    out.extend_from_slice(b"send_time=");
    out.extend_from_slice(&opt_time_full(d.stime, 26, 24));
    out.push(b'\n');
    out.extend_from_slice(b"rcv_time=");
    out.extend_from_slice(&opt_time_full(d.rtime, 26, 24));
    out.push(b'\n');
    out.extend_from_slice(b"change_time=");
    out.extend_from_slice(&time_fld(d.ctime, false, 26, 24));
    out.push(b'\n');
    out.push(b'\n');
    stdout_write_bytes(&out);
}

fn hash_oct_str(v: u32) -> String {
    String::from_utf8(hash_oct(v)).unwrap()
}

/// `print_sem(semid)`.
pub fn print_sem(semid: i32) {
    let mut out: Vec<u8> = Vec::new();
    let list = ipc_sem_get_info(semid);
    if list.is_empty() {
        warnx_b(format!("id {} not found", semid).as_bytes());
        return;
    }
    let d = &list[0];
    out.extend_from_slice(format!("\nSemaphore Array semid={}\n", semid).as_bytes());
    out.extend_from_slice(
        format!(
            "uid={}\t gid={}\t cuid={}\t cgid={}\n",
            d.perm.uid, d.perm.gid, d.perm.cuid, d.perm.cgid
        )
        .as_bytes(),
    );
    out.extend_from_slice(
        format!(
            "mode={}, access_perms={}\n",
            hash_oct_str(d.perm.mode),
            hash_oct_str(d.perm.mode & 0o777)
        )
        .as_bytes(),
    );
    out.extend_from_slice(format!("nsems = {}\n", d.nsems).as_bytes());
    out.extend_from_slice(b"otime = ");
    out.extend_from_slice(&opt_time_full(d.otime, 26, 24));
    out.push(b'\n');
    out.extend_from_slice(b"ctime = ");
    out.extend_from_slice(&time_fld(d.ctime, false, 26, 24));
    out.push(b'\n');
    hdr5(
        &mut out,
        &[b"semnum", b"value", b"ncount", b"zcount", b"pid"],
        10,
    );
    for (i, e) in d.elements.iter().enumerate() {
        out.extend_from_slice(&fld_left(format!("{}", i).as_bytes(), 10, None));
        out.push(b' ');
        out.extend_from_slice(&i32_l(e.semval, 10));
        out.push(b' ');
        out.extend_from_slice(&i32_l(e.ncount, 10));
        out.push(b' ');
        out.extend_from_slice(&i32_l(e.zcount, 10));
        out.push(b' ');
        out.extend_from_slice(&i32_l(e.pid, 10));
        out.push(b'\n');
    }
    out.push(b'\n');
    stdout_write_bytes(&out);
}
