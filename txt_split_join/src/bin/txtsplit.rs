//! txtsplit: turn a file into one or more .txt files, each under a size limit.

use std::path::PathBuf;
use std::process::ExitCode;
use txt_split_join::*;

const HELP: &str = "\
txtsplit - split a file into evenly sized .txt parts under a size limit

USAGE:
    txtsplit [OPTIONS] <FILE>...

If FILE is at or under the limit it is just renamed to <base>.txt.
If it is over, it is split into the fewest equal parts that are each
strictly under the limit, named <base>.part-001-of-003.txt and so on.
<base> is the file name without its last extension (report.pdf -> report).
Rejoin with: txtjoin <base> <extension>

OPTIONS:
    -s, --size <MB>   Size limit in megabytes (1 MB = 1,000,000 bytes).
                      Decimals are fine. Default: 24
        --mib         Read --size as mebibytes (1 MiB = 1,048,576 bytes)
    -k, --keep        Keep the original file (copy instead of rename)
    -f, --force       Replace an existing <base>.txt or <base>.part-* set
    -n, --dry-run     Show what would happen, change nothing
    -h, --help        Show this help
    -V, --version     Show the version
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("txtsplit: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut size_text = DEFAULT_LIMIT_MB.to_string();
    let (mut mib, mut keep, mut force, mut dry) = (false, false, false, false);
    let mut files: Vec<PathBuf> = Vec::new();
    let mut args = std::env::args_os().skip(1);
    let mut only_files = false;

    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        if only_files || !text.starts_with('-') || text == "-" {
            files.push(PathBuf::from(arg));
            continue;
        }
        let (flag, inline) = match text.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (text.clone(), None),
        };
        match flag.as_str() {
            "--" => only_files = true,
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("txtsplit {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-s" | "--size" => {
                size_text = match inline.or_else(|| args.next().map(|a| a.to_string_lossy().into_owned())) {
                    Some(v) => v,
                    None => return Err(Error("--size needs a number of MB".into())),
                }
            }
            "--mib" => mib = true,
            "-k" | "--keep" => keep = true,
            "-f" | "--force" => force = true,
            "-n" | "--dry-run" => dry = true,
            _ => return Err(Error(format!("unknown option '{text}' (try --help)"))),
        }
    }
    if files.is_empty() {
        return Err(Error("no file given (try --help)".into()));
    }

    let unit = if mib { MIB } else { MB };
    let limit = parse_limit(&size_text, unit)?;
    let opts = SplitOptions { limit, keep, force };
    let mut failed = 0;

    for file in &files {
        let outcome = plan_split(file, opts).and_then(|plan| {
            report(&plan, limit, dry);
            if dry { Ok(()) } else { run_split(&plan, force) }
        });
        if let Err(e) = outcome {
            eprintln!("txtsplit: {}: {e}", file.display());
            failed += 1;
        }
    }
    if failed > 0 {
        return Err(Error(format!("{failed} of {} file(s) failed", files.len())));
    }
    Ok(())
}

fn report(plan: &SplitPlan, limit: u64, dry: bool) {
    let would = if dry { "would " } else { "" };
    match plan {
        SplitPlan::AlreadyDone { path, size } => {
            println!("{} is already a .txt at {}, under the {} limit; nothing to do", path.display(), human(*size), human(limit));
        }
        SplitPlan::Rename { from, to, size, keep } => {
            let verb = if *keep { "copy" } else { "rename" };
            println!("{} is {} (limit {}): {would}{verb} to {}", from.display(), human(*size), human(limit), to.display());
        }
        SplitPlan::Split { from, size, parts, keep } => {
            println!(
                "{} is {} (limit {}): {would}split into {} parts",
                from.display(),
                human(*size),
                human(limit),
                parts.len()
            );
            for (p, s) in parts {
                println!("  {}  {}", p.display(), human(*s));
            }
            if !keep {
                println!("  {would}remove {} afterwards", from.display());
            }
        }
    }
}
