//! End-to-end tests: run the real binaries in a scratch folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "txt_split_join_test_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn run(bin: &str, dir: &Path, args: &[&str]) -> Output {
    let exe = match bin {
        "txtsplit" => env!("CARGO_BIN_EXE_txtsplit"),
        _ => env!("CARGO_BIN_EXE_txtjoin"),
    };
    Command::new(exe).args(args).current_dir(dir).output().unwrap()
}

fn ok(o: &Output) {
    assert!(o.status.success(), "stdout:\n{}\nstderr:\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}

fn fail(o: &Output) -> String {
    assert!(!o.status.success(), "expected failure, got:\n{}", String::from_utf8_lossy(&o.stdout));
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Every byte value, in a pattern that does not repeat on part boundaries.
fn binary(len: usize) -> Vec<u8> {
    let mut x: u32 = 0x1234_5678;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 11) as u8
        })
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[test]
fn binary_round_trip_with_default_limit() {
    let d = scratch();
    // 60,000,001 bytes at the default 24 MB -> 3 parts of 20,000,001 / 20,000,000 / 20,000,000
    let data = binary(60_000_001);
    fs::write(d.join("video.mp4"), &data).unwrap();
    ok(&run("txtsplit", &d, &["video.mp4"]));
    assert_eq!(
        names(&d),
        ["video.part-001-of-003.txt", "video.part-002-of-003.txt", "video.part-003-of-003.txt"]
    );
    let sizes: Vec<u64> = names(&d).iter().map(|n| fs::metadata(d.join(n)).unwrap().len()).collect();
    assert_eq!(sizes, [20_000_001, 20_000_000, 20_000_000]);
    assert!(sizes.iter().all(|&s| s < 24_000_000));

    ok(&run("txtjoin", &d, &["video", "mp4"]));
    assert_eq!(names(&d), ["video.mp4"]);
    assert!(fs::read(d.join("video.mp4")).unwrap() == data, "joined bytes differ");
}

#[test]
fn small_file_is_renamed_and_back() {
    let d = scratch();
    let data = binary(1000);
    fs::write(d.join("notes.docx"), &data).unwrap();
    ok(&run("txtsplit", &d, &["--size", "0.001", "notes.docx"])); // limit 1000 bytes: at the limit -> rename
    assert_eq!(names(&d), ["notes.txt"]);
    ok(&run("txtjoin", &d, &["notes", ".docx"]));
    assert_eq!(names(&d), ["notes.docx"]);
    assert_eq!(fs::read(d.join("notes.docx")).unwrap(), data);
}

#[test]
fn one_byte_over_splits_in_two() {
    let d = scratch();
    fs::write(d.join("a.bin"), binary(1001)).unwrap();
    ok(&run("txtsplit", &d, &["-s", "0.001", "a.bin"]));
    assert_eq!(names(&d), ["a.part-001-of-002.txt", "a.part-002-of-002.txt"]);
    assert_eq!(fs::metadata(d.join("a.part-001-of-002.txt")).unwrap().len(), 501);
}

#[test]
fn many_parts_pad_and_sort() {
    let d = scratch();
    let data = binary(12_345);
    fs::write(d.join("x.dat"), &data).unwrap();
    ok(&run("txtsplit", &d, &["--size=0.00001", "x.dat"])); // 10-byte limit -> 9-byte parts
    let n = names(&d);
    assert_eq!(n.len(), 1372);
    assert_eq!(n[0], "x.part-0001-of-1372.txt");
    ok(&run("txtjoin", &d, &["x.part-0500-of-1372.txt", "dat"])); // any part name works as BASE
    assert_eq!(fs::read(d.join("x.dat")).unwrap(), data);
}

#[test]
fn keep_and_dry_run() {
    let d = scratch();
    let data = binary(5000);
    fs::write(d.join("k.zip"), &data).unwrap();
    let o = run("txtsplit", &d, &["-n", "-s", "0.002", "k.zip"]);
    ok(&o);
    assert!(String::from_utf8_lossy(&o.stdout).contains("would split into 3 parts"));
    assert_eq!(names(&d), ["k.zip"]);

    ok(&run("txtsplit", &d, &["-k", "-s", "0.002", "k.zip"]));
    assert_eq!(names(&d).len(), 4);
    assert!(fail(&run("txtjoin", &d, &["k", "zip"])).contains("already exists"));
    ok(&run("txtjoin", &d, &["-k", "-e", "zip2", "k"]));
    assert_eq!(fs::read(d.join("k.zip2")).unwrap(), data);
    assert_eq!(names(&d).len(), 5);
}

#[test]
fn missing_and_damaged_parts_are_caught() {
    let d = scratch();
    fs::write(d.join("m.bin"), binary(3000)).unwrap();
    ok(&run("txtsplit", &d, &["-s", "0.001", "m.bin"])); // 4 parts of 750
    fs::remove_file(d.join("m.part-003-of-004.txt")).unwrap();
    assert!(fail(&run("txtjoin", &d, &["m", "bin"])).contains("missing 1 of 4"));

    fs::write(d.join("m.part-003-of-004.txt"), binary(700)).unwrap(); // short
    assert!(fail(&run("txtjoin", &d, &["m", "bin"])).contains("--lenient"));
    ok(&run("txtjoin", &d, &["--lenient", "m", "bin"]));
    assert_eq!(fs::metadata(d.join("m.bin")).unwrap().len(), 2950);
}

#[test]
fn refuses_to_mix_with_existing_parts() {
    let d = scratch();
    fs::write(d.join("r.pdf"), binary(3000)).unwrap();
    fs::write(d.join("r.part-001-of-002.txt"), b"old").unwrap();
    assert!(fail(&run("txtsplit", &d, &["-s", "0.001", "r.pdf"])).contains("--force"));
    ok(&run("txtsplit", &d, &["-f", "-s", "0.001", "r.pdf"]));
    assert_eq!(names(&d).len(), 4);
    assert!(names(&d).iter().all(|n| n.ends_with("-of-004.txt")));
}

#[test]
fn txt_input_and_no_extension() {
    let d = scratch();
    let data = binary(2500);
    fs::write(d.join("log.txt"), &data).unwrap();
    // already .txt and small enough
    let o = run("txtsplit", &d, &["log.txt"]);
    ok(&o);
    assert!(String::from_utf8_lossy(&o.stdout).contains("nothing to do"));
    // too big: parts replace it
    ok(&run("txtsplit", &d, &["-s", "0.001", "log.txt"]));
    assert_eq!(names(&d).len(), 3);
    ok(&run("txtjoin", &d, &["log"]));
    assert_eq!(names(&d), ["log"]);
    assert_eq!(fs::read(d.join("log")).unwrap(), data);
}

#[test]
fn empty_file_and_subfolder() {
    let d = scratch();
    fs::create_dir(d.join("sub")).unwrap();
    fs::write(d.join("sub/e.iso"), b"").unwrap();
    ok(&run("txtsplit", &d, &["sub/e.iso"]));
    assert_eq!(names(&d.join("sub")), ["e.txt"]);
    ok(&run("txtjoin", &d, &["sub/e", "iso"]));
    assert_eq!(names(&d.join("sub")), ["e.iso"]);
}

#[test]
fn bad_arguments() {
    let d = scratch();
    assert!(fail(&run("txtsplit", &d, &[])).contains("no file"));
    assert!(fail(&run("txtsplit", &d, &["-s", "0", "x"])).contains("greater than 0"));
    assert!(fail(&run("txtsplit", &d, &["nope.bin"])).contains("cannot read"));
    assert!(fail(&run("txtjoin", &d, &["nope", "bin"])).contains("no nope.txt"));
    assert!(fail(&run("txtjoin", &d, &["a", "b", "c"])).contains("too many"));
    ok(&run("txtsplit", &d, &["--help"]));
    ok(&run("txtjoin", &d, &["-V"]));
}
