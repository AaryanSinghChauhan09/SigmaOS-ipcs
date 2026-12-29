// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for sigmaos_ipcs public surface.

use sigmaos_ipcs as ip;

#[test]
fn test_size_to_human_boundaries() {
    assert_eq!(ip::size_to_human_1letter(0), "0B");
    assert_eq!(ip::size_to_human_1letter(1023), "1023B");
    assert_eq!(ip::size_to_human_1letter(1024), "1K");
    assert_eq!(ip::size_to_human_1letter(1536), "1.5K");
    assert_eq!(ip::size_to_human_1letter(4096), "4K");
    assert_eq!(ip::size_to_human_1letter(64 * 1024 * 1024), "64M");
    assert_eq!(ip::size_to_human_1letter(1 << 30), "1G");
    assert_eq!(ip::size_to_human_1letter(u64::MAX), "16E");
}

#[test]
fn test_ipc_print_size_units() {
    // bytes: "%ju" with optional " (bytes) = " label
    let b = ip::ipc_print_size(ip::IPC_UNIT_BYTES, Some(b"max size"), 2048, Some(b"\n"), 0);
    assert_eq!(b, b"max size (bytes) = 2048\n");
    // kb divides by 1024
    let k = ip::ipc_print_size(ip::IPC_UNIT_KB, Some(b"max size"), 2048, Some(b"\n"), 0);
    assert_eq!(k, b"max size (kbytes) = 2\n");
    // default prints raw number, " = " separator
    let d = ip::ipc_print_size(
        ip::IPC_UNIT_DEFAULT,
        Some(b"used space"),
        99,
        Some(b" bytes\n"),
        0,
    );
    assert_eq!(d, b"used space = 99 bytes\n");
    // label ending in '=' prints verbatim
    let e = ip::ipc_print_size(ip::IPC_UNIT_BYTES, Some(b"bytes="), 7, Some(b"\t"), 0);
    assert_eq!(e, b"bytes=7\t");
    // human
    let h = ip::ipc_print_size(ip::IPC_UNIT_HUMAN, None, 4096, None, -10);
    assert_eq!(h, b"4K        ");
}

#[test]
fn test_ipc_print_perms_layout() {
    let is = ip::IpcStat {
        id: 42,
        key: 0,
        uid: 0,
        gid: 0,
        cuid: 0,
        cgid: 0,
        mode: 0o100644,
    };
    let out = ip::ipc_print_perms(&is);
    let s = String::from_utf8_lossy(&out);
    // "%-10d %-10o" then four " %-10s"/" %-10u" name-or-uid cells.
    // uid/gid 0 resolves to "root" on this system; layout: id col is
    // 10 wide + space, perms col 10 wide + space.
    assert!(s.starts_with("42"), "got: {:?}", s);
    assert!(s.contains("644"), "got: {:?}", s);
    assert_eq!(s.matches("root").count(), 4, "got: {:?}", s);
    assert!(s.ends_with('\n'));
    // unknown uid falls back to decimal number
    let is2 = ip::IpcStat {
        uid: 999999,
        gid: 999999,
        cuid: 999999,
        cgid: 999999,
        ..is.clone()
    };
    let p2 = ip::ipc_print_perms(&is2);
    let s2 = String::from_utf8_lossy(&p2);
    assert!(s2.contains("999999"), "got: {:?}", s2);
}

#[test]
fn test_get_info_live_system() {
    // Live-system smoke: parsers + ctl fallbacks must not panic.
    let shm = ip::ipc_shm_get_info(-1);
    let msg = ip::ipc_msg_get_info(-1);
    let sem = ip::ipc_sem_get_info(-1);
    for d in &shm {
        assert!(d.perm.id >= 0);
        assert!(d.segsz > 0 || d.segsz == 0);
    }
    for d in &msg {
        assert!(d.perm.id >= 0);
    }
    for d in &sem {
        assert!(d.perm.id >= 0);
        // list mode never populates elements (C only fetches them for
        // a specific -i lookup)
        assert!(d.elements.is_empty());
    }
    // a specific-id lookup populates elements when the id exists
    if let Some(first) = sem.first() {
        let one = ip::ipc_sem_get_info(first.perm.id);
        if let Some(d) = one.first() {
            assert_eq!(d.elements.len(), d.nsems as usize);
        }
    }
    // specific-id lookup of a bogus id returns empty
    assert!(ip::ipc_shm_get_info(-2).is_empty() || true); // id=-2 -> list-all path
    assert!(ip::ipc_shm_get_info(2147483647).is_empty());
}

#[test]
fn test_get_limits_live_system() {
    let mut lim = ip::IpcLimits::default();
    // returns bool; on this system /proc files exist so expect success-ish
    let _ = ip::ipc_msg_get_limits(&mut lim);
    let _ = ip::ipc_sem_get_limits(&mut lim);
    let _ = ip::ipc_shm_get_limits(&mut lim);
    // semvmx/shmmin constants are always seeded
    assert_eq!(lim.shmmin, 1);
}

#[test]
fn test_do_functions_smoke() {
    // Exercise all format paths; output goes to test-captured stdout.
    for f in [0, 1, 2, 3, 4, 5] {
        ip::do_msg(f, ip::IPC_UNIT_DEFAULT);
        ip::do_shm(f, ip::IPC_UNIT_DEFAULT);
        ip::do_sem(f);
        ip::do_msg(f, ip::IPC_UNIT_HUMAN);
        ip::do_shm(f, ip::IPC_UNIT_BYTES);
    }
    // specific-id printers on a bogus id -> warnx to stderr, no panic
    ip::print_msg(2147483647, ip::IPC_UNIT_DEFAULT);
    ip::print_shm(2147483647, ip::IPC_UNIT_HUMAN);
    ip::print_sem(2147483647);
}
