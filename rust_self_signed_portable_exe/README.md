# Building a self-signed, portable `.exe` on Windows from a hand-written byte array, with Rust

This tutorial walks through, end to end:

1. Writing the **bytes of a Windows PE executable by hand** (as a Rust `&[u8]`
   array) and understanding every field.
2. Having a small **Rust "builder" program emit those bytes to a `.exe`** on
   disk.
3. Making a *real* Rust program compile to a **portable** `.exe` (no installer,
   no runtime DLLs, runs from a USB stick).
4. **Self-signing** the result with a self-signed code-signing certificate and
   verifying the signature.

Everything here is for development, internal tooling, and learning how Windows
loads executables. A self-signed certificate is trusted only where *you* choose
to trust it (see the trust section) — it is not a way to make unknown software
look vendor-signed to the public, and it will not silence SmartScreen for other
people.

> **Audience / scope.** Windows 10/11 x64, a recent stable Rust toolchain with
> the MSVC target (`x86_64-pc-windows-msvc`), and the Windows SDK (for
> `signtool`). Commands are PowerShell.

---

## Part 0 — The two meanings of "from a byte array"

People mean one of two things by *"produce an exe from a manually written byte
array"*:

- **(A) The exe's own machine code / PE structure is authored by hand** — you
  literally spell out the DOS header, PE headers, a `.text` section of x64
  instructions, etc., as bytes, and dump them to a file. This teaches you what a
  PE *is*. Covered in Parts 1–2.
- **(B) A normal Rust program is compiled by the toolchain**, and you want it as
  a single portable file (optionally with some payload embedded as a `&[u8]`).
  This is what you actually ship. Covered in Parts 3–4.

Do **A** once to understand the format; do **B** for anything real.

---

## Part 1 — Anatomy of a minimal PE, as bytes

A Windows executable is a **PE (Portable Executable)** file. The absolute
minimum the loader needs:

```
+---------------------------+  offset 0
| DOS header ("MZ" + stub)  |   -> e_lfanew points to the PE header
+---------------------------+
| PE signature  "PE\0\0"    |
+---------------------------+
| COFF file header          |   machine, #sections, size of optional header
+---------------------------+
| Optional header (PE32+)   |   entry point, image base, alignments, subsystem,
|                           |   data directories
+---------------------------+
| Section headers           |   one per section (name, sizes, RVA, file offset,
|                           |   characteristics)
+---------------------------+
| Section data (.text ...)  |   your actual code / data, page-ish aligned
+---------------------------+
```

The fields that matter most for a loadable file:

| Field | Why it matters |
|-------|----------------|
| `e_lfanew` (DOS header @ 0x3C) | File offset of the `PE\0\0` signature. |
| `Machine` | `0x8664` for x64. |
| `NumberOfSections` | Must match the section headers you write. |
| `SizeOfOptionalHeader` | `0xF0` for PE32+. |
| `Characteristics` | Include `IMAGE_FILE_EXECUTABLE_IMAGE (0x0002)`. |
| `AddressOfEntryPoint` | RVA where execution starts. |
| `ImageBase` | Preferred load address (e.g. `0x140000000`). |
| `SectionAlignment` / `FileAlignment` | In-memory vs on-disk alignment (commonly `0x1000` / `0x200`). |
| `SizeOfImage` | Total in-memory size, rounded to `SectionAlignment`. |
| `SizeOfHeaders` | Bytes of headers, rounded to `FileAlignment`. |
| `Subsystem` | `3` = console, `2` = GUI. |
| `AddressOfEntryPoint` code | Needs at least `ExitProcess`, or the process crashes on return. |

### Reality check

A truly hand-built PE that *runs correctly on every Windows version* is fiddly:
Windows 10+ enforces minimum `SizeOfImage`, alignment, and a non-empty import
table in ways that older "tiny PE" demos ignored. Treat Parts 1–2 as a learning
exercise. The dependable way to obtain correct bytes is to let the linker build
a minimal exe once, read the file into a `&[u8]`, and then *that* is your
hand-holdable byte array (Part 2, option 2).

---

## Part 2 — Emitting the bytes with Rust

### Option 1 — Spell out a minimal PE and write it

See [`examples/handwritten_pe.rs`](examples/handwritten_pe.rs). It builds a
PE32+ image in a `Vec<u8>` field by field — DOS header, PE signature, COFF
header, optional header, one `.text` section — with the entry point calling
`ExitProcess(0)` via a tiny import table, and writes `handwritten.exe`.

Run it with the builder running on any OS (it only writes bytes):

```powershell
cargo run --example handwritten_pe
```

The file is annotated so you can open it in a PE viewer (CFF Explorer, PE-bear)
and match every byte to a field.

### Option 2 — Capture linker output as your byte array (recommended)

```powershell
# 1. Build a minimal real exe once.
cargo build --release
# 2. Read it into a byte array at build time of your "builder".
```

```rust
// build.rs or a const in your builder:
static EXE_IMAGE: &[u8] = include_bytes!("../target/release/payload.exe");

fn main() -> std::io::Result<()> {
    std::fs::write("out.exe", EXE_IMAGE)?;
    Ok(())
}
```

`include_bytes!` turns the file into a `&'static [u8]` baked into your program —
a correct, loadable byte array you did not have to hand-assemble. This is the
pattern behind self-extracting tools and single-file installers.

---

## Part 3 — A portable Rust exe

"Portable" = one file, no installer, no side-by-side runtime, runs from any
folder or a USB stick. Three things get you there:

### 3a. Statically link the C runtime

By default an MSVC-target Rust exe needs the VC++ redistributable DLLs. Link the
CRT statically so it doesn't:

`.cargo/config.toml`
```toml
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

### 3b. Shrink it (optional but nice for a portable tool)

`Cargo.toml`
```toml
[profile.release]
opt-level = "z"     # optimize for size
lto = true
codegen-units = 1
panic = "abort"     # drop unwinding tables
strip = true        # strip symbols
```

### 3c. Avoid runtime file dependencies

- Don't load config from a fixed install path; read from next to the exe
  (`std::env::current_exe()`), or embed defaults with `include_str!` /
  `include_bytes!`.
- If you need assets, embed them (`include_bytes!`) rather than shipping a
  folder.

Build:

```powershell
cargo build --release
# target\release\payload.exe  -- a single, dependency-free file.
```

Confirm it has no surprising imports:

```powershell
dumpbin /dependents .\target\release\payload.exe
```

You should see only `kernel32.dll` / `ntdll.dll`-level system DLLs — nothing
from a redistributable.

---

## Part 4 — Self-signing the exe

Code signing proves *who* produced the file and that it hasn't been altered
since. A **self-signed** certificate is one you issue yourself; it is trusted
only where you install it.

### 4a. Create a self-signed code-signing certificate

```powershell
$cert = New-SelfSignedCertificate `
  -Type CodeSigningCert `
  -Subject "CN=My Dev Code Signing" `
  -KeyAlgorithm RSA -KeyLength 2048 `
  -HashAlgorithm SHA256 `
  -CertStoreLocation Cert:\CurrentUser\My `
  -NotAfter (Get-Date).AddYears(3)

$cert.Thumbprint   # note this
```

This lands in your personal certificate store (`certmgr.msc` → Personal).

### 4b. Sign the exe

```powershell
# Find signtool (adjust the SDK version/path as needed):
$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" |
            Select-Object -Last 1 -ExpandProperty FullName

& $signtool sign `
  /sha1 $cert.Thumbprint `
  /fd SHA256 `
  /tr http://timestamp.digicert.com /td SHA256 `
  .\target\release\payload.exe
```

- `/fd SHA256` — file digest algorithm.
- `/tr` + `/td` — RFC 3161 timestamp, so the signature stays valid after the
  certificate expires. (Any public timestamp authority works; the DigiCert URL
  is just an example.)

### 4c. Verify

```powershell
& $signtool verify /pa /v .\target\release\payload.exe
Get-AuthenticodeSignature .\target\release\payload.exe | Format-List
```

`verify /pa` checks against the default (Authenticode) policy. On a machine that
doesn't trust your cert yet, verification reports an untrusted root — expected
for self-signed.

### 4d. Make the signature *trusted* (only where you intend)

For the signature to show as **valid/trusted**, the signing certificate must
chain to a trusted root on that machine. For a self-signed cert you do that by
installing it:

```powershell
# Export the public cert (no private key):
Export-Certificate -Cert $cert -FilePath .\MyDevCodeSigning.cer

# On each machine that should trust it (admin), add to LocalMachine roots and
# the Trusted Publishers store:
Import-Certificate -FilePath .\MyDevCodeSigning.cer -CertStoreLocation Cert:\LocalMachine\Root
Import-Certificate -FilePath .\MyDevCodeSigning.cer -CertStoreLocation Cert:\LocalMachine\TrustedPublisher
```

> **This is a deliberate trust decision, per machine.** Installing a root
> certificate means that machine will trust *anything* you sign with its private
> key. Only do this on machines you administer, for your own internal builds,
> and protect the private key. It does **not** make the exe trusted on anyone
> else's computer, and it does not and should not bypass SmartScreen for the
> public — public trust requires a certificate from a recognized CA.

---

## Full flow, condensed

```powershell
# Build a portable, dependency-free exe
cargo build --release

# Make a self-signed code-signing cert (once)
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=My Dev Code Signing" `
        -KeyAlgorithm RSA -KeyLength 2048 -HashAlgorithm SHA256 `
        -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddYears(3)

# Sign + timestamp
$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" |
            Select-Object -Last 1 -ExpandProperty FullName
& $signtool sign /sha1 $cert.Thumbprint /fd SHA256 `
    /tr http://timestamp.digicert.com /td SHA256 .\target\release\payload.exe

# Verify
& $signtool verify /pa /v .\target\release\payload.exe
```

A ready-to-edit version of these steps is in
[`examples/sign.ps1`](examples/sign.ps1).

---

## Files

| File | Purpose |
|------|---------|
| `examples/handwritten_pe.rs` | Builds a minimal PE32+ image byte-by-byte and writes `handwritten.exe`; heavily annotated. |
| `examples/payload.rs` | A small, genuinely portable program to compile and sign. |
| `examples/sign.ps1` | Create-cert + sign + timestamp + verify, parameterized. |
| `examples/config.toml` | Drop-in `.cargo/config.toml` for static CRT. |

## Further reading

- Microsoft **PE Format** specification (the authoritative field reference).
- `signtool.exe` documentation (sign/verify/timestamp options).
- `New-SelfSignedCertificate` documentation.
- Matt Pietrek, *Peering Inside the PE* — the classic walkthrough of the layout.
