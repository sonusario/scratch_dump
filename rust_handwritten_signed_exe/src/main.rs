//! handmade-pe: writes a complete 64-bit Windows program from bytes typed by hand.
//!
//! There is no assembler, linker, or PE crate here. Every non-zero byte of the
//! output file appears literally in `PIECES` below, next to the offset it lives
//! at. The program only copies those pieces into a zero-filled 1024-byte buffer
//! and writes it to disk.
//!
//! The resulting exe shows a message box and exits. It imports two functions:
//!   KERNEL32.dll!ExitProcess and USER32.dll!MessageBoxA
//!
//! File layout (1024 bytes, FileAlignment 0x200, SectionAlignment 0x1000):
//!
//!   file 0x000  DOS header ("MZ" + pointer to the PE header)
//!   file 0x040  "PE\0\0" signature
//!   file 0x044  COFF file header (20 bytes)
//!   file 0x058  PE32+ optional header (240 bytes, incl. 16 data directories)
//!   file 0x148  one section header: .text
//!   file 0x170  zero padding up to 0x200 (SizeOfHeaders)
//!   file 0x200  .text section = RVA 0x1000 in memory  (file = RVA - 0xE00)
//!     RVA 0x1000  machine code
//!     RVA 0x1040  message text
//!     RVA 0x1080  window caption
//!     RVA 0x1100  import address table (IAT), patched by the loader
//!     RVA 0x1120  import directory (2 descriptors + 1 all-zero terminator)
//!     RVA 0x1160  import lookup tables (ILT), one per DLL
//!     RVA 0x1180  hint/name entries for the two functions
//!     RVA 0x11A0  DLL names
//!   file 0x400  end of file. A code signature gets appended after this.

use std::{env, fs, process};

/// Size of the finished exe: 0x200 bytes of headers + one 0x200-byte section.
const FILE_SIZE: usize = 0x400;

/// (file offset, bytes). All multi-byte numbers are little-endian.
const PIECES: &[(usize, &[u8])] = &[
    // ---------------------------------------------------------------- DOS header
    // e_magic = "MZ". Windows checks this and e_lfanew; the rest may be zero.
    (0x000, b"MZ"),
    // e_lfanew at 0x3C: the PE header starts at file offset 0x40.
    (0x03C, &[0x40, 0x00, 0x00, 0x00]),

    // ---------------------------------------------------------- PE signature
    (0x040, b"PE\0\0"),

    // ------------------------------------------------------ COFF file header
    (0x044, &[
        0x64, 0x86,             // Machine = 0x8664 (x86-64)
        0x01, 0x00,             // NumberOfSections = 1
        0x00, 0x00, 0x00, 0x00, // TimeDateStamp = 0 (keeps builds reproducible)
        0x00, 0x00, 0x00, 0x00, // PointerToSymbolTable = 0
        0x00, 0x00, 0x00, 0x00, // NumberOfSymbols = 0
        0xF0, 0x00,             // SizeOfOptionalHeader = 0xF0 (PE32+ with 16 dirs)
        0x22, 0x00,             // Characteristics = EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE
    ]),

    // ---------------------------------------------- PE32+ optional header
    (0x058, &[
        0x0B, 0x02,             // Magic = 0x20B (PE32+, i.e. 64-bit)
        0x0E, 0x00,             // Major/MinorLinkerVersion = 14.0 (cosmetic)
        0x00, 0x02, 0x00, 0x00, // SizeOfCode = 0x200
        0x00, 0x00, 0x00, 0x00, // SizeOfInitializedData = 0
        0x00, 0x00, 0x00, 0x00, // SizeOfUninitializedData = 0
        0x00, 0x10, 0x00, 0x00, // AddressOfEntryPoint = RVA 0x1000
        0x00, 0x10, 0x00, 0x00, // BaseOfCode = RVA 0x1000
        0x00, 0x00, 0x00, 0x40, 0x01, 0x00, 0x00, 0x00, // ImageBase = 0x1_4000_0000
        0x00, 0x10, 0x00, 0x00, // SectionAlignment = 0x1000 (one page)
        0x00, 0x02, 0x00, 0x00, // FileAlignment = 0x200
        0x06, 0x00, 0x00, 0x00, // OperatingSystemVersion = 6.0 (Vista+)
        0x00, 0x00, 0x00, 0x00, // ImageVersion = 0.0
        0x06, 0x00, 0x00, 0x00, // SubsystemVersion = 6.0
        0x00, 0x00, 0x00, 0x00, // Win32VersionValue = 0 (reserved)
        0x00, 0x20, 0x00, 0x00, // SizeOfImage = 0x2000 (headers page + .text page)
        0x00, 0x02, 0x00, 0x00, // SizeOfHeaders = 0x200
        0x00, 0x00, 0x00, 0x00, // CheckSum = 0 (the signing tool fills it in)
        0x02, 0x00,             // Subsystem = 2 (Windows GUI: no console window)
        0x00, 0x81,             // DllCharacteristics = NX_COMPAT | TERMINAL_SERVER_AWARE
        0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, // SizeOfStackReserve = 1 MiB
        0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // SizeOfStackCommit = 4 KiB
        0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, // SizeOfHeapReserve = 1 MiB
        0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // SizeOfHeapCommit = 4 KiB
        0x00, 0x00, 0x00, 0x00, // LoaderFlags = 0
        0x10, 0x00, 0x00, 0x00, // NumberOfRvaAndSizes = 16
    ]),
    // Data directories start at 0xC8, 8 bytes each (RVA, Size).
    // [0] Export     at 0xC8: unused (zero)
    // [1] Import     at 0xD0:
    (0x0D0, &[0x20, 0x11, 0x00, 0x00, 0x3C, 0x00, 0x00, 0x00]), // RVA 0x1120, 60 bytes
    // [4] Security   at 0xE8: left zero. signtool / Set-AuthenticodeSignature fill
    //     it in with the FILE OFFSET and size of the signature they append.
    // [12] IAT       at 0x128:
    (0x128, &[0x00, 0x11, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00]), // RVA 0x1100, 32 bytes

    // ------------------------------------------------------- section header
    (0x148, &[
        b'.', b't', b'e', b'x', b't', 0x00, 0x00, 0x00, // Name = ".text"
        0xC0, 0x01, 0x00, 0x00, // VirtualSize = 0x1C0 (bytes actually used)
        0x00, 0x10, 0x00, 0x00, // VirtualAddress = RVA 0x1000
        0x00, 0x02, 0x00, 0x00, // SizeOfRawData = 0x200
        0x00, 0x02, 0x00, 0x00, // PointerToRawData = file 0x200
        0x00, 0x00, 0x00, 0x00, // PointerToRelocations = 0
        0x00, 0x00, 0x00, 0x00, // PointerToLinenumbers = 0
        0x00, 0x00,             // NumberOfRelocations = 0
        0x00, 0x00,             // NumberOfLinenumbers = 0
        0x60, 0x00, 0x00, 0xE0, // Characteristics = CODE | INITIALIZED_DATA
                                //   | EXECUTE | READ | WRITE (the loader writes the IAT)
    ]),

    // ======================================================= .text section
    // ---------------------------------------- machine code, RVA 0x1000
    // Windows x64 calling convention: args in rcx, rdx, r8, r9, plus 32 bytes
    // of "shadow space" reserved by the caller. At entry rsp is 8 mod 16, so
    // subtracting 0x28 both reserves shadow space and re-aligns the stack.
    // rip-relative displacement = target RVA - RVA of the NEXT instruction.
    (0x200, &[
        0x48, 0x83, 0xEC, 0x28,             // 1000 sub  rsp, 0x28
        0x31, 0xC9,                         // 1004 xor  ecx, ecx            ; hWnd = NULL
        0x48, 0x8D, 0x15, 0x33, 0x00, 0x00, 0x00, // 1006 lea rdx, [rip+0x33] ; -> 0x1040 text
        0x4C, 0x8D, 0x05, 0x6C, 0x00, 0x00, 0x00, // 100D lea r8,  [rip+0x6C] ; -> 0x1080 caption
        0x45, 0x31, 0xC9,                   // 1014 xor  r9d, r9d            ; uType = MB_OK
        0xFF, 0x15, 0xF3, 0x00, 0x00, 0x00, // 1017 call [rip+0xF3]          ; -> 0x1110 MessageBoxA
        0x31, 0xC9,                         // 101D xor  ecx, ecx            ; exit code 0
        0xFF, 0x15, 0xDB, 0x00, 0x00, 0x00, // 101F call [rip+0xDB]          ; -> 0x1100 ExitProcess
        0xCC,                               // 1025 int3 (never reached)
    ]),

    // ---------------------------------------------------- strings
    (0x240, b"Hello from a hand-written byte array!\0"), // RVA 0x1040
    (0x280, b"handmade-pe\0"),                          // RVA 0x1080

    // ----------------------------------------- import address table, RVA 0x1100
    // Before loading, each slot holds the RVA of a hint/name entry (same as the
    // ILT). The loader overwrites the slots with the real function addresses.
    (0x300, &[
        0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 1100 KERNEL32 -> "ExitProcess"
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 1108 end of KERNEL32 list
        0x90, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 1110 USER32   -> "MessageBoxA"
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 1118 end of USER32 list
    ]),

    // ----------------------------------------- import directory, RVA 0x1120
    // Each descriptor: OriginalFirstThunk (ILT), TimeDateStamp, ForwarderChain,
    // Name, FirstThunk (IAT). A 20-byte all-zero descriptor ends the list.
    (0x320, &[
        0x60, 0x11, 0x00, 0x00, // KERNEL32: ILT at 0x1160
        0x00, 0x00, 0x00, 0x00, //           TimeDateStamp
        0x00, 0x00, 0x00, 0x00, //           ForwarderChain
        0xA0, 0x11, 0x00, 0x00, //           Name at 0x11A0
        0x00, 0x11, 0x00, 0x00, //           IAT at 0x1100
        0x70, 0x11, 0x00, 0x00, // USER32:   ILT at 0x1170
        0x00, 0x00, 0x00, 0x00, //           TimeDateStamp
        0x00, 0x00, 0x00, 0x00, //           ForwarderChain
        0xB0, 0x11, 0x00, 0x00, //           Name at 0x11B0
        0x10, 0x11, 0x00, 0x00, //           IAT at 0x1110
        // 20 zero bytes follow (0x1148..0x115C): the terminator. Nothing to write.
    ]),

    // ----------------------------------------- import lookup tables, RVA 0x1160
    (0x360, &[0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]), // KERNEL32: "ExitProcess", then 8 zero bytes
    (0x370, &[0x90, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]), // USER32:   "MessageBoxA", then 8 zero bytes

    // ----------------------------------------- hint/name entries, RVA 0x1180
    // 2-byte hint (an index guess into the DLL's export table; 0 is fine) + name.
    (0x380, b"\0\0ExitProcess\0"),  // RVA 0x1180
    (0x390, b"\0\0MessageBoxA\0"),  // RVA 0x1190

    // ----------------------------------------------------- DLL names
    (0x3A0, b"KERNEL32.dll\0"),     // RVA 0x11A0
    (0x3B0, b"USER32.dll\0"),       // RVA 0x11B0
];

fn build() -> Vec<u8> {
    let mut exe = vec![0u8; FILE_SIZE];
    let mut used = vec![false; FILE_SIZE];
    for &(at, bytes) in PIECES {
        let end = at + bytes.len();
        assert!(end <= FILE_SIZE, "piece at {at:#x} runs past the end of the file");
        assert!(
            !used[at..end].iter().any(|&u| u),
            "piece at {at:#x} overlaps an earlier piece"
        );
        exe[at..end].copy_from_slice(bytes);
        used[at..end].fill(true);
    }
    exe
}

fn main() {
    let path = env::args().nth(1).unwrap_or_else(|| "hello.exe".to_string());
    let exe = build();
    if let Err(e) = fs::write(&path, &exe) {
        eprintln!("could not write {path}: {e}");
        process::exit(1);
    }
    println!("wrote {path} ({} bytes)", exe.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn headers_point_where_the_comments_say() {
        let b = build();
        assert_eq!(&b[0..2], b"MZ");
        let pe = u32_at(&b, 0x3C) as usize;
        assert_eq!(&b[pe..pe + 4], b"PE\0\0");
        assert_eq!(u32_at(&b, 0x58 + 16), 0x1000, "entry point");
        assert_eq!(u32_at(&b, 0xC8 + 8), 0x1120, "import dir");
        assert_eq!(u32_at(&b, 0xC8 + 12 * 8), 0x1100, "IAT dir");
        assert_eq!(u32_at(&b, 0xC8 + 4 * 8), 0, "security dir starts empty");
    }

    #[test]
    fn rip_relative_displacements_hit_their_targets() {
        let b = build();
        // (file offset of disp32, RVA of next instruction, expected target RVA)
        for (disp_at, next, target) in [
            (0x209, 0x100D, 0x1040),
            (0x210, 0x1014, 0x1080),
            (0x219, 0x101D, 0x1110),
            (0x221, 0x1025, 0x1100),
        ] {
            assert_eq!(next + u32_at(&b, disp_at), target);
        }
    }
}
