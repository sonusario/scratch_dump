//! txtjoin: put files made by txtsplit back together.

use std::process::ExitCode;
use txt_split_join::*;

const HELP: &str = "\
txtjoin - join the .txt files made by txtsplit back into one file

USAGE:
    txtjoin [OPTIONS] <BASE> [EXTENSION]

BASE is the name the parts share (report for report.part-001-of-003.txt),
optionally with a folder in front. A part's name or <base>.txt also works.
The parts are joined in order into <base>.<EXTENSION>; with a single
<base>.txt it is just renamed. With no EXTENSION the result is just <base>.

Before joining, txtjoin checks that every part from 1 to N is there and
that the sizes match what txtsplit writes.

OPTIONS:
    -e, --ext <EXT>   Same as giving EXTENSION (a leading dot is optional)
    -k, --keep        Keep the .txt files (copy instead of rename)
    -f, --force       Overwrite an existing output file
        --lenient     Join even if part sizes look wrong
    -n, --dry-run     Show what would happen, change nothing
    -h, --help        Show this help
    -V, --version     Show the version
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("txtjoin: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let (mut keep, mut force, mut lenient, mut dry) = (false, false, false, false);
    let mut ext_flag: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut args = std::env::args_os().skip(1);
    let mut only_positional = false;

    while let Some(arg) = args.next() {
        let text = match arg.to_str() {
            Some(t) => t.to_string(),
            None => return Err(Error(format!("argument {arg:?} is not valid UTF-8"))),
        };
        // A lone ".pdf" is an extension, not an option.
        if only_positional || !text.starts_with('-') || text == "-" {
            positional.push(text);
            continue;
        }
        let (flag, inline) = match text.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (text.clone(), None),
        };
        match flag.as_str() {
            "--" => only_positional = true,
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("txtjoin {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-e" | "--ext" => {
                ext_flag = match inline.or_else(|| args.next().map(|a| a.to_string_lossy().into_owned())) {
                    Some(v) => Some(v),
                    None => return Err(Error("--ext needs an extension".into())),
                }
            }
            "-k" | "--keep" => keep = true,
            "-f" | "--force" => force = true,
            "--lenient" => lenient = true,
            "-n" | "--dry-run" => dry = true,
            _ => return Err(Error(format!("unknown option '{text}' (try --help)"))),
        }
    }

    let (base, ext) = match (positional.as_slice(), ext_flag) {
        ([b], e) => (b.clone(), e.unwrap_or_default()),
        ([b, e], None) => (b.clone(), e.clone()),
        ([_, _], Some(_)) => return Err(Error("give the extension once, either as EXTENSION or --ext".into())),
        ([], _) => return Err(Error("no base name given (try --help)".into())),
        _ => return Err(Error("too many arguments: expected <BASE> [EXTENSION] (try --help)".into())),
    };

    let plan = plan_join(&base, &ext, JoinOptions { keep, force, lenient })?;
    let would = if dry { "would " } else { "" };
    match &plan {
        JoinPlan::AlreadyDone { path, .. } => println!("{} already has that name; nothing to do", path.display()),
        JoinPlan::Rename { from, to, size, keep } => {
            let verb = if *keep { "copy" } else { "rename" };
            println!("{} ({}): {would}{verb} to {}", from.display(), human(*size), to.display());
        }
        JoinPlan::Join { parts, to, size, keep } => {
            println!("{would}join {} parts into {} ({})", parts.len(), to.display(), human(*size));
            for (p, s) in parts {
                println!("  {}  {}", p.display(), human(*s));
            }
            if !keep {
                println!("  {would}remove the parts afterwards");
            }
        }
    }
    if !dry {
        run_join(&plan)?;
    }
    Ok(())
}
