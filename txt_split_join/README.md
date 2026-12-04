# txt_split_join

Two small command line tools, written in Rust with no dependencies:

- **`txtsplit`** takes a file. If it is over a size limit (24 MB unless you say otherwise), it splits it into the fewest equal parts that are each under the limit, saved as plain `.txt` files. If it is at or under the limit, it just renames it to `.txt`.
- **`txtjoin`** takes the base name the parts share and puts them back together, byte for byte, under that base name with whatever extension you give it.

The parts are raw slices of the original bytes, so this works for any file (video, zip, exe, PDF). The `.txt` extension is only a label: a binary file's parts will look like gibberish if you open them in an editor, and they should be moved around as files, not copied and pasted as text.

## Build

Install Rust from [rustup.rs](https://rustup.rs), then from this folder:

```
cargo build --release
```

The two programs land in `target/release/` (`txtsplit.exe` and `txtjoin.exe` on Windows). Copy them anywhere on your `PATH`, or run them by full path. `cargo install --path .` also works and puts them in `~/.cargo/bin`.

## Splitting

```
txtsplit video.mp4
```

```
video.mp4 is 60,000,001 bytes (60.00 MB) (limit 24,000,000 bytes (24.00 MB)): split into 3 parts
  video.part-001-of-003.txt  20,000,001 bytes (20.00 MB)
  video.part-002-of-003.txt  20,000,000 bytes (20.00 MB)
  video.part-003-of-003.txt  20,000,000 bytes (20.00 MB)
  remove video.mp4 afterwards
```

- **Base name.** The base is the file name minus its last extension: `video.mp4` becomes `video`, `backup.tar.gz` becomes `backup.tar`. Parts go in the same folder as the file.
- **Evenly.** It uses the fewest parts that fit, and their sizes differ by at most one byte (any extra bytes go on the first parts). A 100 MB file at the default limit becomes 5 parts of 20 MB, not 4 parts of 24 MB and a 4 MB leftover.
- **Under the limit.** Every part is strictly smaller than the limit. A file of exactly 48 MB becomes 3 parts of 16 MB, because two parts of exactly 24 MB would not be under 24 MB.
- **At or under the limit.** The file is renamed to `<base>.txt`: `notes.docx` of 3 MB becomes `notes.txt`. A file that is already `<base>.txt` and small enough is left alone.
- **Part names** carry their number and the total (`-of-003`), padded so they sort correctly, and so `txtjoin` can tell if one is missing.
- **The original is removed** once every part is written and saved (a rename already does that in the small case). Pass `--keep` to keep it.

Options:

| Option | What it does |
| --- | --- |
| `-s`, `--size <MB>` | The limit in megabytes. Decimals are fine (`--size 9.5`). Default `24`. |
| `--mib` | Read `--size` as mebibytes. See the note below. |
| `-k`, `--keep` | Keep the original (copy instead of rename). |
| `-f`, `--force` | Replace a `<base>.txt` or `<base>.part-*` set that is already in the folder. |
| `-n`, `--dry-run` | Print the plan and change nothing. |

You can give several files at once: `txtsplit a.zip b.iso c.mp4`.

**MB or MiB?** `--size 24` means 24,000,000 bytes. Some upload limits count a megabyte as 1,048,576 bytes (a "MiB"), which makes 24 of them 25,165,824 bytes. Because 24,000,000 is the smaller of the two, the default stays under a "24 MB" limit either way. Add `--mib` if you know the limit is in MiB and want slightly bigger parts.

## Joining

```
txtjoin video mp4
```

```
join 3 parts into video.mp4 (60,000,001 bytes (60.00 MB))
  video.part-001-of-003.txt  20,000,001 bytes (20.00 MB)
  video.part-002-of-003.txt  20,000,000 bytes (20.00 MB)
  video.part-003-of-003.txt  20,000,000 bytes (20.00 MB)
  remove the parts afterwards
```

- **The base** can be `video`, `video.txt`, or any part's name (handy for tab-completion), with a folder in front if the parts are elsewhere: `txtjoin downloads/video mp4`. The result goes in that same folder.
- **The extension** can be written `mp4` or `.mp4`, or with `--ext mp4`. Leave it out and the result is named just `video`. Multi-part extensions work too: `txtjoin backup tar.gz`.
- **A single `<base>.txt`** (a file that was small enough not to split) is simply renamed: `txtjoin notes docx` turns `notes.txt` into `notes.docx`.
- **Checks before joining:** every part from 1 to N must be there, they must all come from the same split, and their sizes must match what `txtsplit` writes. A part that was cut short by a bad download fails that check instead of quietly producing a broken file.
- **Safe on failure:** the joined file is built under a temporary name and only renamed into place once every byte is written, so a failed join never leaves a half-file under the real name. The parts are removed only after that. Pass `--keep` to keep them.
- **Will not overwrite** an existing output file unless you pass `--force`.

Options:

| Option | What it does |
| --- | --- |
| `-e`, `--ext <EXT>` | The extension, instead of giving it as the second argument. |
| `-k`, `--keep` | Keep the `.txt` files (copy instead of rename). |
| `-f`, `--force` | Overwrite an existing output file. |
| `--lenient` | Join even if the part sizes look wrong. |
| `-n`, `--dry-run` | Print the plan and change nothing. |

## Things to know

- `txtjoin` does not remember the original extension; you supply it. If you are sending parts to someone, tell them what it was (or put it in the base name, like `report_pdf.part-001-of-002.txt`).
- The size check catches truncated or swapped parts, not a part whose bytes were changed in place. If that matters, compare a hash before and after, for example `Get-FileHash video.mp4` in PowerShell or `sha256sum video.mp4` elsewhere.
- Files are streamed in 1 MB chunks, so splitting or joining a file of many gigabytes uses very little memory.
- Exit code is 0 on success and 1 on any error, with the reason on stderr, so the tools work in scripts and `.bat` files.

## Tests

```
cargo test
```

The tests run both programs on throwaway files: a 60 MB binary round trip at the default limit, the rename path at exactly the limit, one byte over, 1,372 parts, `--keep` and `--dry-run`, missing and truncated parts, refusing to mix with an older set of parts, `.txt` inputs, empty files, files in a subfolder, and bad arguments. They also check that part sizes are even and under the limit for a grid of sizes and limits.
