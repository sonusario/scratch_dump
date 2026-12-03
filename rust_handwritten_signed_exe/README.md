# A self-signed, portable Windows exe from a hand-written byte array, using Rust

This tutorial builds a working 64-bit Windows program **without a compiler backend, assembler, or linker producing it**. You type every byte of the program yourself into a Rust array, a tiny Rust program writes those bytes to `hello.exe`, and then you sign that exe with a code-signing certificate you made yourself.

The finished `hello.exe` is 1,024 bytes before signing. It pops up a message box that says *Hello from a hand-written byte array!* and exits. It needs nothing but Windows itself (`KERNEL32.dll` and `USER32.dll` ship with every copy), so it is portable: copy it to any 64-bit Windows 10/11 PC and run it, with no installer and no runtime.

**How I read the request.** "Manually written byte array" is taken literally: Rust is the tool that holds and writes the bytes, and the exe's contents are the PE (Portable Executable) format typed out by hand, headers, machine code, and import tables included. The Rust program (`handmade-pe`) is built with the C runtime linked statically, so it is a portable exe too. If you meant something else, such as embedding an existing exe's bytes in a Rust program, or signing a normal `cargo build` output, [Part 6](#6-variations) covers both.

| File | What it is |
|---|---|
| [`src/main.rs`](src/main.rs) | The generator. `PIECES` is the hand-written byte array, with every field commented. |
| [`Cargo.toml`](Cargo.toml), [`.cargo/config.toml`](.cargo/config.toml) | No dependencies. Static CRT so the generator itself is portable. |
| [`scripts/sign.ps1`](scripts/sign.ps1) | Creates (or reuses) a self-signed code-signing cert, optionally trusts it, signs, and verifies. |
| [`scripts/remove-cert.ps1`](scripts/remove-cert.ps1) | Removes the cert from your stores when you are done. |

## Contents

1. [What you need](#1-what-you-need)
2. [Build and run the generator](#2-build-and-run-the-generator)
3. [Walk through the bytes](#3-walk-through-the-bytes)
4. [Self-sign it](#4-self-sign-it)
5. [What "self-signed" does and does not buy you](#5-what-self-signed-does-and-does-not-buy-you)
6. [Variations](#6-variations)
7. [Troubleshooting](#7-troubleshooting)
8. [How this was checked](#8-how-this-was-checked)

---

## 1. What you need

- **Windows 10 or 11, 64-bit**, to run and sign the result. (The generator runs anywhere Rust does, since it only writes bytes.)
- **Rust** from [rustup.rs](https://rustup.rs). On Windows, `rustup-init.exe` offers to install the Visual Studio C++ Build Tools, which Rust needs for linking its *own* programs. Accept that. (Our `hello.exe` never touches a linker; the generator does.)
- **PowerShell** 5.1 (built in) or 7+. Signing uses the built-in `New-SelfSignedCertificate` and `Set-AuthenticodeSignature` cmdlets, so the Windows SDK and `signtool.exe` are optional.

## 2. Build and run the generator

```powershell
cd rust_handwritten_signed_exe
cargo test                       # checks offsets and jump targets in the byte array
cargo run --release -- hello.exe # writes hello.exe (1024 bytes)
.\hello.exe                      # a message box appears
```

The generator is now also a standalone exe at `target\release\handmade-pe.exe`. Because `.cargo/config.toml` sets `+crt-static`, it does not need `VCRUNTIME140.dll`, so you can copy it to another PC and run `handmade-pe.exe out.exe` there.

Check the output is byte-for-byte what this tutorial describes:

```powershell
(Get-FileHash .\hello.exe -Algorithm SHA256).Hash
# AFAB2A8ECE481B7BF3C6FB2A9C36A8E3D379BDD365F09D946043C51A9F914D02
Format-Hex .\hello.exe | Select-Object -First 24
```

If you change any byte in `PIECES`, the hash changes too; that is expected.

## 3. Walk through the bytes

Open [`src/main.rs`](src/main.rs) next to this section. `PIECES` is a list of `(file offset, bytes)`. `build()` starts from 1,024 zero bytes and copies each piece in, refusing overlaps. Everything not listed stays zero, which is why long runs of reserved fields don't need typing.

Two kinds of address appear everywhere, and mixing them up is the classic mistake:

- **File offset**: where a byte sits in `hello.exe` on disk.
- **RVA** (relative virtual address): where it sits in memory, counted from the image base, once Windows has loaded the file. Windows maps the headers at RVA 0 and our one section at RVA `0x1000`. That section starts at file offset `0x200`, so inside it, **file offset = RVA − 0xE00**.

All numbers are little-endian: `0x1120` is written `20 11 00 00`.

### 3.1 The map

```
file     RVA      what
0x000    0x0000   DOS header: "MZ" ... e_lfanew = 0x40
0x040    0x0040   "PE\0\0"
0x044    0x0044   COFF header: x64, 1 section, optional header is 0xF0 bytes
0x058    0x0058   Optional header (PE32+): entry point, image base, sizes, subsystem
0x0C8    0x00C8     16 data directories (only Import [1] and IAT [12] are filled)
0x148    0x0148   Section header ".text"
0x200    0x1000   code
0x240    0x1040   "Hello from a hand-written byte array!"
0x280    0x1080   "handmade-pe"
0x300    0x1100   Import Address Table (IAT): the loader writes function addresses here
0x320    0x1120   Import directory: one 20-byte descriptor per DLL + an all-zero one
0x360    0x1160   Import lookup tables (ILT)
0x380    0x1180   hint/name: "ExitProcess", "MessageBoxA"
0x3A0    0x11A0   "KERNEL32.dll", "USER32.dll"
0x400             end of file (a signature will be appended here)
```

### 3.2 Headers

- **DOS header.** Only two fields matter on modern Windows: the `MZ` magic at offset 0 and `e_lfanew` at `0x3C`, which points to the PE signature. Real linkers put a 16-bit "This program cannot be run in DOS mode" stub here; we leave it out.
- **COFF header.** `Machine = 0x8664` (x86-64), one section, and `Characteristics = 0x0022` (it is an executable, and it is fine with addresses above 2 GB).
- **Optional header.** Despite the name, an exe must have it.
  - `Magic = 0x20B` says PE32+ (64-bit).
  - `AddressOfEntryPoint = 0x1000`: execution starts at the first byte of `.text`.
  - `ImageBase = 0x140000000`, the usual default for 64-bit exes.
  - `SectionAlignment = 0x1000` (a memory page) and `FileAlignment = 0x200` (a disk sector). Every section must start on these boundaries in memory and on disk respectively.
  - `SizeOfImage = 0x2000`: one page of headers + one page for `.text`.
  - `SizeOfHeaders = 0x200`: everything before the first section, rounded up to `FileAlignment`.
  - `CheckSum = 0`. Normal exes may leave it zero; the signing step fills it in anyway.
  - `Subsystem = 2` (Windows GUI), so no console window flashes up. Use `3` for a console app.
  - `DllCharacteristics = 0x8100`: NX compatible and Terminal Server aware. ASLR (`DYNAMIC_BASE`, `0x40`) is off to keep the file simple; see [Part 6](#6-variations).
  - **Data directory 4, Security, is left zero.** That is the slot the signing tool fills in. Signing only works because `NumberOfRvaAndSizes = 16` reserves room for it.
- **Section header.** One section named `.text` holding code, strings, and imports together. `Characteristics = 0xE0000060` means code + initialized data, readable, writable, executable. Real linkers split these into `.text`, `.rdata`, and `.idata` with tighter permissions; one RWX section keeps the byte count small. (Analysis tools will call RWX "suspicious". It is, a little.)

### 3.3 The machine code

Windows x64 functions take their first four arguments in `rcx`, `rdx`, `r8`, `r9`, and the caller must reserve 32 bytes of "shadow space" on the stack and keep `rsp` 16-byte aligned at each `call`. On entry `rsp` is 8 bytes off alignment (the return address was just pushed), so one `sub rsp, 0x28` (32 + 8) fixes both.

```
RVA   bytes                    instruction
1000  48 83 EC 28              sub  rsp, 0x28
1004  31 C9                    xor  ecx, ecx             ; hWnd    = NULL
1006  48 8D 15 33 00 00 00     lea  rdx, [rip+0x33]      ; lpText  = 0x1040
100D  4C 8D 05 6C 00 00 00     lea  r8,  [rip+0x6C]      ; lpCaption = 0x1080
1014  45 31 C9                 xor  r9d, r9d             ; uType   = MB_OK
1017  FF 15 F3 00 00 00        call [rip+0xF3]           ; MessageBoxA via IAT slot 0x1110
101D  31 C9                    xor  ecx, ecx             ; exit code 0
101F  FF 15 DB 00 00 00        call [rip+0xDB]           ; ExitProcess via IAT slot 0x1100
1025  CC                       int3                      ; never reached
```

`rip`-relative addresses are measured from the **next** instruction. For the first `lea`, the next instruction is at `0x100D` and the text is at `0x1040`, so the displacement is `0x1040 − 0x100D = 0x33`. The unit test `rip_relative_displacements_hit_their_targets` re-does this arithmetic for all four, so a typo fails `cargo test`.

`call [rip+X]` is an *indirect* call: it reads an 8-byte address from memory and jumps there. That memory is the IAT, which the Windows loader fills in at start-up. This is exactly how compiled programs call DLL functions.

### 3.4 The imports

The loader needs to know which DLLs and functions to resolve, and where to write their addresses:

- **Import directory** (`0x1120`, data directory 1): one 20-byte descriptor per DLL, ending with an all-zero descriptor. Each gives the RVA of the DLL's name, of its lookup table (ILT), and of its slots in the IAT.
- **ILT** (`0x1160`, `0x1170`): for each DLL, a zero-terminated list of 8-byte entries, each the RVA of a hint/name entry.
- **Hint/name** (`0x1180`, `0x1190`): a 2-byte hint (a guess at the function's index in the DLL's export table; 0 works) and the function name.
- **IAT** (`0x1100`, data directory 12): starts as a copy of the ILT. The loader overwrites each entry with the function's real address. Our `call [rip+...]` instructions point here.

### 3.5 Try a change

Edit the message (it has room for 63 characters plus the terminating zero before it would run into the caption at `0x280`), then:

```powershell
cargo run --release -- hello.exe; .\hello.exe
```

Changing the caption, adding `MB_ICONINFORMATION` (`0x40`, so `xor r9d, r9d` becomes `41 B9 40 00 00 00` = `mov r9d, 0x40`, which is 3 bytes longer and moves every following instruction and displacement), or importing a third function are good exercises. The overlap check in `build()` and the tests catch most slips.

## 4. Self-sign it

Authenticode signing hashes the file (skipping the `CheckSum` field, the Security directory entry, and the signature itself), signs that hash with your private key, and appends the result, a PKCS#7 blob, to the end of the file. It then writes that blob's **file offset** and size into data directory 4. Our 1,024-byte file grows to roughly 2.5 to 3 KB.

### 4.1 The quick way: the script

From the tutorial folder in PowerShell:

```powershell
# If scripts are blocked: Set-ExecutionPolicy -Scope Process Bypass
.\scripts\sign.ps1 -Exe .\hello.exe -Trust
```

`-Trust` adds the certificate to *your user's* Trusted Root and Trusted Publishers stores. Windows shows a security warning when a root is added; choose **Yes**. Leave `-Trust` off to sign without trusting.

You should end with:

```
Status        : Valid
StatusMessage : Signature verified.
Signer        : CN=Handmade PE Test
```

### 4.2 The same steps by hand

```powershell
# 1. Make a code-signing cert. The private key stays in your user's cert store.
$cert = New-SelfSignedCertificate -Type CodeSigningCert `
    -Subject "CN=Handmade PE Test" `
    -CertStoreLocation Cert:\CurrentUser\My `
    -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 `
    -NotAfter (Get-Date).AddYears(2)

# 2. Sign the exe.
Set-AuthenticodeSignature -FilePath .\hello.exe -Certificate $cert -HashAlgorithm SHA256

# 3. Look at the result.
Get-AuthenticodeSignature .\hello.exe | Format-List Status, StatusMessage
```

Before trusting, step 3 says `UnknownError` with *"A certificate chain processed, but terminated in a root certificate which is not trusted by the trust provider."* The file **is** signed; Windows just doesn't trust your homemade root yet. To trust it for your user:

```powershell
Export-Certificate -Cert $cert -FilePath .\handmade-pe.cer
Import-Certificate -FilePath .\handmade-pe.cer -CertStoreLocation Cert:\CurrentUser\Root
Import-Certificate -FilePath .\handmade-pe.cer -CertStoreLocation Cert:\CurrentUser\TrustedPublisher
Get-AuthenticodeSignature .\hello.exe | Format-List Status   # Valid
```

Right-click `hello.exe` → **Properties** → **Digital Signatures** to see it in Explorer.

### 4.3 Timestamping (optional)

Without a timestamp, the signature stops verifying when the certificate expires. A timestamp server countersigns "this signature existed at time T", so it stays valid afterwards. It works with self-signed certs too:

```powershell
.\scripts\sign.ps1 -Exe .\hello.exe -TimestampServer http://timestamp.digicert.com
```

This sends only the file's hash to the server, not the file.

### 4.4 With signtool instead

If you have the Windows SDK (`signtool.exe`), use the cert's thumbprint:

```powershell
signtool sign /fd SHA256 /sha1 $cert.Thumbprint /tr http://timestamp.digicert.com /td SHA256 hello.exe
signtool verify /pa /v hello.exe
```

### 4.5 Re-signing and cleanup

- Signing an already-signed file replaces the signature. If you rebuild `hello.exe`, sign the new file again.
- Changing any covered byte after signing breaks the signature (`HashMismatch`).
- To remove the certificate from all three stores: `.\scripts\remove-cert.ps1`.

To sign on another PC with the same identity, export the cert **with** its private key (`Export-PfxCertificate -Cert $cert -FilePath key.pfx -Password (Read-Host -AsSecureString)`), keep the `.pfx` out of git (`.gitignore` already excludes it), and import it there.

## 5. What "self-signed" does and does not buy you

- **It does** prove the file hasn't changed since you signed it, and that the signer held your private key. Your own PC (after `-Trust`) and any PC where you import the `.cer` treat it as a valid signature. This is the normal setup for internal tools, test machines, labs, and Windows Defender Application Control or AppLocker policies that allow "anything signed by this cert".
- **It does not** make SmartScreen, browsers, or antivirus on other people's PCs trust it. To them it looks the same as an unsigned file from an unknown publisher. Public trust needs a certificate from a CA that Windows trusts (or Azure Trusted Signing), and SmartScreen reputation builds on top of that.
- **Do not** add a self-signed cert to `LocalMachine\Root` on machines you don't control, and don't share the `.pfx`. Anyone with that private key can sign files your trusting PCs will accept.
- Tiny, hand-made exes with an RWX section look odd to antivirus heuristics. If Defender quarantines `hello.exe`, see [Troubleshooting](#7-troubleshooting).

## 6. Variations

- **Turn on ASLR.** Set `DllCharacteristics` to `0x8160` (adds `DYNAMIC_BASE` and `HIGH_ENTROPY_VA`). Our code only uses `rip`-relative addresses, so it works at any load address without relocations. Add an empty `.reloc` directory if a tool insists.
- **Console program.** Set `Subsystem` to `3`, then import `GetStdHandle` and `WriteFile` instead of `MessageBoxA` to print text.
- **Embed bytes in a Rust exe instead.** If you wanted a normal Rust program that *carries* a byte array (an exe, a resource) and writes or runs it, use `static PAYLOAD: [u8; N] = [ ... ];` or `include_bytes!("file.bin")`, build with `cargo build --release`, and sign `target\release\yourapp.exe` with the same `sign.ps1`. The signing part of this tutorial applies to any PE file.
- **Sign the generator too.** `.\scripts\sign.ps1 -Exe .\target\release\handmade-pe.exe`.
- **Generate on Linux or macOS.** `cargo run --release -- hello.exe` works there too. To sign without Windows, `osslsigncode` produces the same Authenticode signature from a PEM cert and key:

  ```sh
  openssl req -x509 -newkey rsa:3072 -nodes -keyout key.pem -out cert.pem -days 730 \
      -subj "/CN=Handmade PE Test" -addext "extendedKeyUsage=codeSigning" -addext "keyUsage=digitalSignature"
  osslsigncode sign -certs cert.pem -key key.pem -h sha256 -in hello.exe -out hello-signed.exe
  osslsigncode verify -CAfile cert.pem -in hello-signed.exe
  ```

## 7. Troubleshooting

| Symptom | Likely cause |
|---|---|
| "This app can't run on your PC" | A header field is wrong: usually `Machine`, `Magic`, `e_lfanew`, or `SizeOfOptionalHeader`. Run `cargo test`. |
| "The application was unable to start correctly (0xc000007b)" | Bad import tables or 32/64-bit mismatch. Check the RVAs in the import descriptors. |
| Crash right away (`0xc0000005`) | A wrong `rip`-relative displacement, or the stack not aligned before `call`. |
| Nothing happens, no box | `Subsystem` is 3 and the console closed, or the exe was quarantined (check Windows Security → Protection history). |
| Defender flags `hello.exe` | False positive on a tiny RWX exe. Sign it, trust the cert, and if needed add an exclusion for the tutorial folder. |
| `Set-AuthenticodeSignature`: `UnknownError` | Signed but not trusted. Use `-Trust` or import the `.cer` into `CurrentUser\Root`. |
| `HashMismatch` | The file changed after signing. Rebuild, then sign again. |
| `cargo` can't find `link.exe` | Install the Visual Studio C++ Build Tools (rustup-init offers this). |
| Script won't run | `Set-ExecutionPolicy -Scope Process Bypass`, then run it again in the same window. |

## 8. How this was checked

Done in a Linux sandbox, so **`hello.exe` has not been launched on real Windows yet**. What was checked:

- `cargo test` passes: the PE signature is where `e_lfanew` says, the entry point and data directories hold the documented RVAs, and all four `rip`-relative displacements land on their targets.
- `objdump` disassembles the code bytes to exactly the listing in [3.3](#33-the-machine-code).
- Python's `pefile` parses the file with no structural errors and resolves the imports as `KERNEL32.dll!ExitProcess` (IAT `0x140001100`) and `USER32.dll!MessageBoxA` (IAT `0x140001110`). Its only warnings are "mostly zeros" and "section is writable and executable", both expected.
- `osslsigncode` signed it with a self-signed SHA-256 code-signing cert and then verified the signature as OK. After signing, data directory 4 pointed at file offset `0x400` and the PE checksum was valid.
- Running it under Wine was attempted, but Wine itself would not start in the sandbox.

If it misbehaves on your PC, the table above is the place to start, and the byte map makes it quick to find the field at fault.
