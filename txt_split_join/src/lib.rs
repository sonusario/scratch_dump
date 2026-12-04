//! Shared logic for `txtsplit` and `txtjoin`.
//!
//! Part files are named `<base>.part-<i>-of-<n>.txt`, with `i` and `n`
//! zero-padded to the same width (at least 3 digits), so they sort in order
//! and `txtjoin` can tell when one is missing.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};

pub const MB: u64 = 1_000_000;
pub const MIB: u64 = 1_048_576;
pub const DEFAULT_LIMIT_MB: &str = "24";

/// Error type: just a message, already phrased for the person at the terminal.
#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error(msg.into()))
}

fn io_err(what: &str, path: &Path, e: io::Error) -> Error {
    Error(format!("{what} {}: {e}", path.display()))
}

// ---------------------------------------------------------------- sizes

/// Turns "24", "0.5" or "1e3" (in MB or MiB) into a byte count.
pub fn parse_limit(text: &str, unit: u64) -> Result<u64> {
    let mb: f64 = match text.trim().parse() {
        Ok(v) => v,
        Err(_) => return err(format!("size limit '{text}' is not a number")),
    };
    if !mb.is_finite() || mb <= 0.0 {
        return err(format!("size limit '{text}' must be greater than 0"));
    }
    let bytes = (mb * unit as f64).floor();
    if bytes < 2.0 {
        return err(format!("size limit '{text}' is under 2 bytes"));
    }
    if bytes >= u64::MAX as f64 {
        return err(format!("size limit '{text}' is too large"));
    }
    Ok(bytes as u64)
}

/// "25165824" -> "25,165,824 bytes (25.17 MB)"
pub fn human(bytes: u64) -> String {
    let digits = bytes.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let unit = if bytes == 1 { "byte" } else { "bytes" };
    if bytes >= 10_000 {
        format!("{grouped} {unit} ({:.2} MB)", bytes as f64 / MB as f64)
    } else {
        format!("{grouped} {unit}")
    }
}

// ---------------------------------------------------------------- names

fn pad_width(total: u64) -> usize {
    total.to_string().len().max(3)
}

/// `report` + 2 of 14 -> `report.part-002-of-014.txt`
pub fn part_name(base: &str, index: u64, total: u64) -> String {
    let w = pad_width(total);
    format!("{base}.part-{index:0w$}-of-{total:0w$}.txt")
}

/// `report` -> `report.txt`
pub fn single_name(base: &str) -> String {
    format!("{base}.txt")
}

/// Reads `<base>.part-<i>-of-<n>.txt` back into (base, i, n). Only the exact
/// spelling `part_name` writes is accepted, so `part-1-of-3` and
/// `part-001-of-003` can never both count as part 1.
pub fn parse_part_name(name: &str) -> Option<(String, u64, u64)> {
    let stem = name.strip_suffix(".txt")?;
    let at = stem.rfind(".part-")?;
    let (base, rest) = (&stem[..at], &stem[at + ".part-".len()..]);
    let (i, n) = rest.split_once("-of-")?;
    if i.is_empty() || n.is_empty() || !i.bytes().all(|b| b.is_ascii_digit()) || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (i, n): (u64, u64) = (i.parse().ok()?, n.parse().ok()?);
    if base.is_empty() || i == 0 || n < 2 || i > n || part_name(base, i, n) != name {
        return None;
    }
    Some((base.to_string(), i, n))
}

/// The base name for a file being split: its name minus the last extension.
/// `report.pdf` -> `report`, `backup.tar.gz` -> `backup.tar`, `README` -> `README`.
pub fn base_of(path: &Path) -> Result<String> {
    let stem = path
        .file_stem()
        .ok_or_else(|| Error(format!("{} has no file name", path.display())))?;
    match stem.to_str() {
        Some(s) => Ok(s.to_string()),
        None => err(format!("{} is not a valid UTF-8 name", path.display())),
    }
}

fn dir_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::new(),
    }
}

/// `dir_of` leaves the current folder empty so messages read `big.txt`,
/// not `./big.txt`; this turns it back into something `read_dir` accepts.
fn listable(dir: &Path) -> &Path {
    if dir.as_os_str().is_empty() { Path::new(".") } else { dir }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Every file in `dir` that `txtjoin <base>` would pick up: `<base>.txt` and
/// any `<base>.part-*-of-*.txt` as (index, total, path), sorted.
type Found = (Option<PathBuf>, Vec<(u64, u64, PathBuf)>);

fn existing_outputs(dir: &Path, base: &str) -> Result<Found> {
    let mut single = None;
    let mut parts = Vec::new();
    let entries = fs::read_dir(listable(dir)).map_err(|e| io_err("could not list", listable(dir), e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io_err("could not list", listable(dir), e))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name == single_name(base) {
            single = Some(dir.join(name));
        } else if let Some((b, i, n)) = parse_part_name(name) {
            if b == base {
                parts.push((i, n, dir.join(name)));
            }
        }
    }
    parts.sort();
    Ok((single, parts))
}

// ---------------------------------------------------------------- split

#[derive(Debug, Clone, Copy)]
pub struct SplitOptions {
    /// Largest size a file may have and still be renamed rather than split.
    /// Parts come out strictly smaller than this.
    pub limit: u64,
    /// Leave the original in place (copy instead of rename, or keep it after splitting).
    pub keep: bool,
    /// Replace an existing `<base>.txt` or `<base>.part-*` set.
    pub force: bool,
}

#[derive(Debug)]
pub enum SplitPlan {
    /// Already `<base>.txt` and small enough: nothing to do.
    AlreadyDone { path: PathBuf, size: u64 },
    /// Small enough: rename (or copy) to `<base>.txt`.
    Rename { from: PathBuf, to: PathBuf, size: u64, keep: bool },
    /// Too big: write these parts, in order, with these sizes.
    Split { from: PathBuf, size: u64, parts: Vec<(PathBuf, u64)>, keep: bool },
}

/// Size of each part when `size` bytes go into the fewest parts that are all
/// strictly under `limit`. Sizes differ by at most one byte, larger ones first.
pub fn part_sizes(size: u64, limit: u64) -> Vec<u64> {
    let max_part = limit - 1;
    let count = size.div_ceil(max_part);
    let (each, extra) = (size / count, size % count);
    (0..count).map(|i| each + u64::from(i < extra)).collect()
}

pub fn plan_split(path: &Path, opts: SplitOptions) -> Result<SplitPlan> {
    let meta = fs::metadata(path).map_err(|e| io_err("cannot read", path, e))?;
    if !meta.is_file() {
        return err(format!("{} is not a regular file", path.display()));
    }
    let size = meta.len();
    let base = base_of(path)?;
    let dir = dir_of(path);
    let (single, parts) = existing_outputs(&dir, &base)?;

    // Anything already there that a later `txtjoin` would mix in with ours.
    let mut clashes: Vec<PathBuf> = single.into_iter().chain(parts.into_iter().map(|(_, _, p)| p)).collect();
    clashes.retain(|p| !same_file(p, path));

    if size <= opts.limit {
        let to = dir.join(single_name(&base));
        if same_file(&to, path) {
            return Ok(SplitPlan::AlreadyDone { path: path.to_path_buf(), size });
        }
        if !clashes.is_empty() && !opts.force {
            return err(clash_message(&clashes));
        }
        return Ok(SplitPlan::Rename { from: path.to_path_buf(), to, size, keep: opts.keep });
    }

    if !clashes.is_empty() && !opts.force {
        return err(clash_message(&clashes));
    }
    let sizes = part_sizes(size, opts.limit);
    let total = sizes.len() as u64;
    let parts = sizes
        .into_iter()
        .enumerate()
        .map(|(i, s)| (dir.join(part_name(&base, i as u64 + 1, total)), s))
        .collect();
    Ok(SplitPlan::Split { from: path.to_path_buf(), size, parts, keep: opts.keep })
}

fn clash_message(clashes: &[PathBuf]) -> String {
    let list: Vec<String> = clashes.iter().map(|p| format!("  {}", p.display())).collect();
    format!(
        "these files already use that base name, and txtjoin would mix them up:\n{}\nmove or delete them, or pass --force to replace them",
        list.join("\n")
    )
}

/// Carries out a plan from `plan_split`. With `force`, files that clashed are
/// removed first so a later `txtjoin` only sees this set.
pub fn run_split(plan: &SplitPlan, force: bool) -> Result<()> {
    match plan {
        SplitPlan::AlreadyDone { .. } => Ok(()),
        SplitPlan::Rename { from, to, keep, .. } => {
            if force {
                remove_clashes(from)?;
            }
            if *keep {
                fs::copy(from, to).map_err(|e| io_err("could not copy to", to, e))?;
            } else {
                fs::rename(from, to).map_err(|e| io_err("could not rename to", to, e))?;
            }
            Ok(())
        }
        SplitPlan::Split { from, size, parts, keep } => {
            if force {
                remove_clashes(from)?;
            }
            let file = File::open(from).map_err(|e| io_err("cannot open", from, e))?;
            let mut reader = BufReader::with_capacity(1 << 20, file);
            let mut written: Vec<&Path> = Vec::new();
            let result = (|| -> Result<()> {
                for (part, want) in parts {
                    let out = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(part)
                        .map_err(|e| io_err("could not create", part, e))?;
                    written.push(part);
                    let mut out = BufWriter::with_capacity(1 << 20, out);
                    let got = io::copy(&mut (&mut reader).take(*want), &mut out)
                        .map_err(|e| io_err("could not write", part, e))?;
                    if got != *want {
                        return err(format!(
                            "{} shrank while it was being split (got {got} of {want} bytes for {})",
                            from.display(),
                            part.display()
                        ));
                    }
                    let out = out.into_inner().map_err(|e| io_err("could not write", part, e.into_error()))?;
                    out.sync_all().map_err(|e| io_err("could not save", part, e))?;
                }
                let mut probe = [0u8; 1];
                if reader.read(&mut probe).map_err(|e| io_err("cannot read", from, e))? != 0 {
                    return err(format!("{} grew past {size} bytes while it was being split", from.display()));
                }
                Ok(())
            })();
            if let Err(e) = result {
                for p in written {
                    let _ = fs::remove_file(p);
                }
                return Err(e);
            }
            drop(reader);
            if !keep {
                fs::remove_file(from).map_err(|e| io_err("parts are written, but could not remove", from, e))?;
            }
            Ok(())
        }
    }
}

fn remove_clashes(input: &Path) -> Result<()> {
    let base = base_of(input)?;
    let (single, parts) = existing_outputs(&dir_of(input), &base)?;
    for p in single.into_iter().chain(parts.into_iter().map(|(_, _, p)| p)) {
        if !same_file(&p, input) {
            fs::remove_file(&p).map_err(|e| io_err("could not remove", &p, e))?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- join

#[derive(Debug, Clone, Copy)]
pub struct JoinOptions {
    /// Leave the .txt files in place.
    pub keep: bool,
    /// Overwrite an existing output file.
    pub force: bool,
    /// Join even if part sizes do not look like `txtsplit` wrote them.
    pub lenient: bool,
}

#[derive(Debug)]
pub enum JoinPlan {
    /// `<base>.txt` already is the output: nothing to do.
    AlreadyDone { path: PathBuf, size: u64 },
    /// Single `<base>.txt`: rename (or copy) it to the output name.
    Rename { from: PathBuf, to: PathBuf, size: u64, keep: bool },
    /// Parts: concatenate them, in order, into the output.
    Join { parts: Vec<(PathBuf, u64)>, to: PathBuf, size: u64, keep: bool },
}

/// Accepts `report`, `report.txt`, or any part name such as
/// `report.part-001-of-004.txt`, with or without a directory in front.
pub fn normalize_base(arg: &str) -> Result<(PathBuf, String)> {
    let path = Path::new(arg);
    let name = match path.file_name().and_then(|n| n.to_str()) {
        Some(n) => n,
        None => return err(format!("'{arg}' does not name a file")),
    };
    let base = if let Some((b, _, _)) = parse_part_name(name) {
        b
    } else if let Some(b) = name.strip_suffix(".txt").filter(|b| !b.is_empty()) {
        b.to_string()
    } else {
        name.to_string()
    };
    Ok((dir_of(path), base))
}

/// `pdf`, `.pdf` -> `.pdf`; `` -> `` (no extension).
pub fn normalize_ext(ext: &str) -> Result<String> {
    let ext = ext.trim().trim_start_matches('.');
    if ext.contains(['/', '\\']) {
        return err(format!("extension '{ext}' cannot contain a slash"));
    }
    Ok(if ext.is_empty() { String::new() } else { format!(".{ext}") })
}

pub fn plan_join(base_arg: &str, ext: &str, opts: JoinOptions) -> Result<JoinPlan> {
    let (dir, base) = normalize_base(base_arg)?;
    let ext = normalize_ext(ext)?;
    let to = dir.join(format!("{base}{ext}"));
    let (single, parts) = existing_outputs(&dir, &base)?;
    let size_of = |p: &Path| fs::metadata(p).map(|m| m.len()).map_err(|e| io_err("cannot read", p, e));

    if single.is_some() && !parts.is_empty() {
        return err(format!(
            "found both {} and {} part file(s) for '{base}' in {}; remove whichever set is stale",
            single_name(&base),
            parts.len(),
            listable(&dir).display()
        ));
    }

    if let Some(from) = single {
        let size = size_of(&from)?;
        if same_file(&from, &to) {
            return Ok(JoinPlan::AlreadyDone { path: from, size });
        }
        refuse_overwrite(&to, opts.force)?;
        return Ok(JoinPlan::Rename { from, to, size, keep: opts.keep });
    }

    if parts.is_empty() {
        return err(format!(
            "no {} or {base}.part-*-of-*.txt files found in {}",
            single_name(&base),
            listable(&dir).display()
        ));
    }

    let totals: Vec<u64> = {
        let mut t: Vec<u64> = parts.iter().map(|(_, n, _)| *n).collect();
        t.dedup();
        t
    };
    if totals.len() > 1 {
        return err(format!(
            "parts for '{base}' come from different splits (totals {:?}); remove the stale ones",
            totals
        ));
    }
    let total = totals[0];
    let missing: Vec<String> = (1..=total)
        .filter(|i| !parts.iter().any(|(j, _, _)| j == i))
        .map(|i| part_name(&base, i, total))
        .collect();
    if !missing.is_empty() {
        return err(format!("missing {} of {total} parts:\n  {}", missing.len(), missing.join("\n  ")));
    }

    let mut sized = Vec::with_capacity(parts.len());
    for (_, _, p) in parts {
        let s = size_of(&p)?;
        sized.push((p, s));
    }
    if !opts.lenient {
        check_part_sizes(&sized)?;
    }
    refuse_overwrite(&to, opts.force)?;
    let size = sized.iter().map(|(_, s)| s).sum();
    Ok(JoinPlan::Join { parts: sized, to, size, keep: opts.keep })
}

/// `txtsplit` writes parts whose sizes differ by at most one byte, larger
/// first. Anything else usually means a part was cut short or swapped.
fn check_part_sizes(parts: &[(PathBuf, u64)]) -> Result<()> {
    let max = parts.iter().map(|(_, s)| *s).max().unwrap_or(0);
    let bad: Vec<String> = parts
        .iter()
        .enumerate()
        .filter(|(i, (_, s))| *s + 1 < max || *s > max || (*i > 0 && *s > parts[i - 1].1))
        .map(|(_, (p, s))| format!("  {} is {}", p.display(), human(*s)))
        .collect();
    if bad.is_empty() {
        return Ok(());
    }
    err(format!(
        "these parts are not the size txtsplit would have made (about {} each, larger ones first):\n{}\na part may be incomplete; pass --lenient to join anyway",
        human(max),
        bad.join("\n")
    ))
}

fn refuse_overwrite(to: &Path, force: bool) -> Result<()> {
    if to.exists() && !force {
        return err(format!("{} already exists; pass --force to overwrite it", to.display()));
    }
    Ok(())
}

pub fn run_join(plan: &JoinPlan) -> Result<()> {
    match plan {
        JoinPlan::AlreadyDone { .. } => Ok(()),
        JoinPlan::Rename { from, to, keep, .. } => {
            if *keep {
                fs::copy(from, to).map_err(|e| io_err("could not copy to", to, e))?;
            } else {
                replace_with(from, to)?;
            }
            Ok(())
        }
        JoinPlan::Join { parts, to, size, keep } => {
            // Build next to the output, then move into place, so a failed join
            // never leaves a half-written file under the real name.
            let name = to.file_name().and_then(|n| n.to_str()).unwrap_or("joined");
            let tmp = dir_of(to).join(format!(".{name}.joining"));
            let result = (|| -> Result<()> {
                let out = File::create(&tmp).map_err(|e| io_err("could not create", &tmp, e))?;
                let mut out = BufWriter::with_capacity(1 << 20, out);
                let mut total = 0u64;
                for (part, want) in parts {
                    let f = File::open(part).map_err(|e| io_err("cannot open", part, e))?;
                    let got = io::copy(&mut BufReader::with_capacity(1 << 20, f), &mut out)
                        .map_err(|e| io_err("could not copy", part, e))?;
                    if got != *want {
                        return err(format!("{} changed size during the join", part.display()));
                    }
                    total += got;
                }
                let out = out.into_inner().map_err(|e| io_err("could not write", &tmp, e.into_error()))?;
                out.sync_all().map_err(|e| io_err("could not save", &tmp, e))?;
                if total != *size {
                    return err(format!("wrote {total} bytes but expected {size}"));
                }
                Ok(())
            })();
            if let Err(e) = result {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            if let Err(e) = replace_with(&tmp, to) {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            if !keep {
                for (part, _) in parts {
                    fs::remove_file(part).map_err(|e| io_err("joined, but could not remove", part, e))?;
                }
            }
            Ok(())
        }
    }
}

/// Rename that also works when `to` exists (the caller already checked --force).
fn replace_with(from: &Path, to: &Path) -> Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) if to.is_file() => {
            fs::remove_file(to).map_err(|e| io_err("could not replace", to, e))?;
            fs::rename(from, to).map_err(|e| io_err("could not rename to", to, e))
        }
        Err(e) => Err(io_err("could not rename to", to, e)),
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_even_and_under_limit() {
        for size in [11u64, 20, 21, 99, 100, 101, 1000, 12345] {
            for limit in [2u64, 3, 10, 11, 50, 99] {
                if size <= limit {
                    continue;
                }
                let s = part_sizes(size, limit);
                assert_eq!(s.iter().sum::<u64>(), size);
                assert!(s.iter().all(|&p| p < limit), "{size}/{limit}: {s:?}");
                assert!(s.iter().max().unwrap() - s.iter().min().unwrap() <= 1);
                assert!(s.windows(2).all(|w| w[0] >= w[1]));
                // fewest parts: one fewer would not fit
                let n = s.len() as u64;
                assert!(n == 1 || size.div_ceil(n - 1) >= limit);
            }
        }
    }

    #[test]
    fn default_limit() {
        let limit = parse_limit(DEFAULT_LIMIT_MB, MB).unwrap();
        assert_eq!(limit, 24_000_000);
        // 100 MB -> 5 parts of 20 MB
        assert_eq!(part_sizes(100_000_000, limit), vec![20_000_000; 5]);
        // exactly 48 MB needs 3 parts because each must be strictly under 24 MB
        assert_eq!(part_sizes(48_000_000, limit), vec![16_000_000; 3]);
        assert_eq!(parse_limit("24", MIB).unwrap(), 25_165_824);
    }

    #[test]
    fn names_round_trip() {
        assert_eq!(part_name("a", 2, 14), "a.part-002-of-014.txt");
        assert_eq!(part_name("a", 7, 1200), "a.part-0007-of-1200.txt");
        assert_eq!(parse_part_name("my.file.part-002-of-014.txt"), Some(("my.file".into(), 2, 14)));
        assert_eq!(parse_part_name("a.part-2-of-14.txt"), None);
        assert_eq!(parse_part_name("a.part-015-of-014.txt"), None);
        assert_eq!(parse_part_name("a.part-000-of-014.txt"), None);
        assert_eq!(parse_part_name(".part-001-of-002.txt"), None);
    }

    #[test]
    fn base_arguments() {
        let b = |s: &str| normalize_base(s).unwrap().1;
        assert_eq!(b("report"), "report");
        assert_eq!(b("report.txt"), "report");
        assert_eq!(b("dir/report.part-003-of-009.txt"), "report");
        assert_eq!(normalize_ext(".pdf").unwrap(), ".pdf");
        assert_eq!(normalize_ext("tar.gz").unwrap(), ".tar.gz");
        assert_eq!(normalize_ext("").unwrap(), "");
    }

    #[test]
    fn limits() {
        assert!(parse_limit("0", MB).is_err());
        assert!(parse_limit("-3", MB).is_err());
        assert!(parse_limit("abc", MB).is_err());
        assert!(parse_limit("0.000001", MB).is_err());
        assert_eq!(parse_limit("0.5", MB).unwrap(), 500_000);
    }
}
