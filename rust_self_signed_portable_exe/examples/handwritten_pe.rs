//! handwritten_pe.rs
//!
//! Builds a minimal 64-bit Windows PE (PE32+) executable *by hand*, field by
//! field, into a `Vec<u8>`, and writes it to `handwritten.exe`. The entry point
//! calls `kernel32!ExitProcess(0)` through a tiny import table, so the process
//! starts and cleanly exits with code 0.
//!
//! Run it on any OS (it only emits bytes); run the resulting .exe on Windows
//! x64:
//!
//!     cargo run --example handwritten_pe
//!     ./handwritten.exe      # on Windows; echo %ERRORLEVEL% -> 0
//!
//! This is a *teaching* artifact. Minimal hand-built PEs are sensitive to
//! alignment and loader rules; for production use the `include_bytes!` approach
//! in the README instead. Open the output in CFF Explorer / PE-bear and match
//! the annotations below to each field.

use std::io::Write;

// Layout constants.
const IMAGE_BASE: u64 = 0x1_4000_0000;
const SECTION_ALIGN: u32 = 0x1000;
const FILE_ALIGN: u32 = 0x200;
const TEXT_RVA: u32 = 0x1000; // where the single section is mapped in memory
const TEXT_FILE_OFF: u32 = 0x200; // where the section's bytes live in the file

fn align_up(v: u32, a: u32) -> u32 {
    (v + a - 1) & !(a - 1)
}

fn main() -> std::io::Result<()> {
    // ----------------------------------------------------------------------
    // 1. Build the section body: code + import machinery, at RVA 0x1000.
    //    We track offsets within the section so we can compute RVAs.
    // ----------------------------------------------------------------------
    let mut text: Vec<u8> = Vec::new();

    // --- code (entry point) ---
    // 48 83 EC 28          sub rsp, 0x28     ; align stack / shadow space
    // 31 C9                xor ecx, ecx      ; arg0 (uExitCode) = 0  (fastcall: rcx)
    // FF 15 <disp32>       call [rip+disp]   ; -> IAT slot for ExitProcess
    // C3                   ret               ; unreachable (ExitProcess won't return)
    text.extend_from_slice(&[0x48, 0x83, 0xEC, 0x28]);
    text.extend_from_slice(&[0x31, 0xC9]);
    let call_site = text.len() as u32; // offset of the 0xFF byte
    text.extend_from_slice(&[0xFF, 0x15, 0, 0, 0, 0]); // disp patched below
    text.push(0xC3);
    while text.len() % 16 != 0 {
        text.push(0xCC); // int3 padding
    }

    // --- Import Address Table (IAT): one 64-bit slot + null terminator ---
    let iat_off = text.len() as u32;
    text.extend_from_slice(&[0u8; 8]); // slot -> patched to hint/name RVA
    text.extend_from_slice(&[0u8; 8]); // null terminator

    // --- Import Lookup Table (ILT): same shape as the IAT ---
    let ilt_off = text.len() as u32;
    text.extend_from_slice(&[0u8; 8]); // -> hint/name RVA
    text.extend_from_slice(&[0u8; 8]); // null terminator

    // --- Import Descriptor array: one real + one null (20 bytes each) ---
    let impdesc_off = text.len() as u32;
    text.extend_from_slice(&[0u8; 20]); // patched below
    text.extend_from_slice(&[0u8; 20]); // null descriptor

    // --- Hint/Name table: WORD hint + "ExitProcess\0" ---
    let hintname_off = text.len() as u32;
    text.extend_from_slice(&[0x00, 0x00]); // hint = 0
    text.extend_from_slice(b"ExitProcess\0");
    if text.len() % 2 != 0 {
        text.push(0);
    }

    // --- DLL name string ---
    let dllname_off = text.len() as u32;
    text.extend_from_slice(b"kernel32.dll\0");

    // Helpers to convert a section offset to an RVA and to patch bytes.
    let rva = |off: u32| TEXT_RVA + off;
    let patch_u32 = |buf: &mut [u8], at: u32, val: u32| {
        buf[at as usize..at as usize + 4].copy_from_slice(&val.to_le_bytes());
    };

    // Patch the call's RIP-relative displacement: target(IAT) - rip_after_call.
    let rip_after = rva(call_site + 6);
    let disp = rva(iat_off).wrapping_sub(rip_after);
    patch_u32(&mut text, call_site + 2, disp);

    // Patch IAT[0] and ILT[0] to point at the hint/name entry (import by name,
    // high bit clear). These are 64-bit values; low 32 bits hold the RVA.
    patch_u32(&mut text, iat_off, rva(hintname_off));
    patch_u32(&mut text, ilt_off, rva(hintname_off));

    // Patch the import descriptor.
    patch_u32(&mut text, impdesc_off, rva(ilt_off)); // OriginalFirstThunk (ILT)
    patch_u32(&mut text, impdesc_off + 12, rva(dllname_off)); // Name
    patch_u32(&mut text, impdesc_off + 16, rva(iat_off)); // FirstThunk (IAT)

    let text_vsize = text.len() as u32;
    let text_raw = align_up(text_vsize, FILE_ALIGN);
    text.resize(text_raw as usize, 0); // zero-pad to file alignment

    let size_of_image = align_up(TEXT_RVA + text_vsize, SECTION_ALIGN);

    // ----------------------------------------------------------------------
    // 2. Build the headers.
    // ----------------------------------------------------------------------
    let mut hdr: Vec<u8> = Vec::new();
    let w16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let w32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    let w64 = |v: &mut Vec<u8>, x: u64| v.extend_from_slice(&x.to_le_bytes());

    // --- DOS header (64 bytes). "MZ", e_lfanew @ 0x3C -> PE header at 0x40. ---
    hdr.extend_from_slice(b"MZ");
    hdr.resize(0x3C, 0);
    w32(&mut hdr, 0x40); // e_lfanew
    debug_assert_eq!(hdr.len(), 0x40);

    // --- PE signature ---
    hdr.extend_from_slice(b"PE\0\0");

    // --- COFF file header (20 bytes) ---
    w16(&mut hdr, 0x8664); // Machine = x64
    w16(&mut hdr, 1); // NumberOfSections
    w32(&mut hdr, 0); // TimeDateStamp
    w32(&mut hdr, 0); // PointerToSymbolTable
    w32(&mut hdr, 0); // NumberOfSymbols
    w16(&mut hdr, 0xF0); // SizeOfOptionalHeader (PE32+)
    w16(&mut hdr, 0x0022); // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE

    // --- Optional header (PE32+, 0xF0 bytes) ---
    w16(&mut hdr, 0x20B); // Magic = PE32+
    hdr.push(14); // MajorLinkerVersion (cosmetic)
    hdr.push(0); // MinorLinkerVersion
    w32(&mut hdr, text_raw); // SizeOfCode
    w32(&mut hdr, 0); // SizeOfInitializedData
    w32(&mut hdr, 0); // SizeOfUninitializedData
    w32(&mut hdr, TEXT_RVA); // AddressOfEntryPoint
    w32(&mut hdr, TEXT_RVA); // BaseOfCode
    w64(&mut hdr, IMAGE_BASE); // ImageBase
    w32(&mut hdr, SECTION_ALIGN); // SectionAlignment
    w32(&mut hdr, FILE_ALIGN); // FileAlignment
    w16(&mut hdr, 6); // MajorOperatingSystemVersion
    w16(&mut hdr, 0);
    w16(&mut hdr, 0); // MajorImageVersion
    w16(&mut hdr, 0);
    w16(&mut hdr, 6); // MajorSubsystemVersion
    w16(&mut hdr, 0);
    w32(&mut hdr, 0); // Win32VersionValue
    w32(&mut hdr, size_of_image); // SizeOfImage
    w32(&mut hdr, FILE_ALIGN); // SizeOfHeaders (headers fit in one 0x200 block)
    w32(&mut hdr, 0); // CheckSum (0 is fine for non-driver)
    w16(&mut hdr, 3); // Subsystem = CONSOLE
    w16(&mut hdr, 0x8160); // DllCharacteristics: HIGH_ENTROPY_VA|DYNAMIC_BASE|NX_COMPAT|TERMINAL_SERVER_AWARE
    w64(&mut hdr, 0x100000); // SizeOfStackReserve
    w64(&mut hdr, 0x1000); // SizeOfStackCommit
    w64(&mut hdr, 0x100000); // SizeOfHeapReserve
    w64(&mut hdr, 0x1000); // SizeOfHeapCommit
    w32(&mut hdr, 0); // LoaderFlags
    w32(&mut hdr, 16); // NumberOfRvaAndSizes

    // Data directories (16 entries, 8 bytes each). Only Import[1] and IAT[12].
    let mut dirs = [(0u32, 0u32); 16];
    dirs[1] = (rva(impdesc_off), 40); // Import Directory (two descriptors)
    dirs[12] = (rva(iat_off), 16); // IAT
    for (addr, size) in dirs {
        w32(&mut hdr, addr);
        w32(&mut hdr, size);
    }

    // --- Section header (40 bytes) ---
    hdr.extend_from_slice(b".text\0\0\0");
    w32(&mut hdr, text_vsize); // VirtualSize
    w32(&mut hdr, TEXT_RVA); // VirtualAddress
    w32(&mut hdr, text_raw); // SizeOfRawData
    w32(&mut hdr, TEXT_FILE_OFF); // PointerToRawData
    w32(&mut hdr, 0); // PointerToRelocations
    w32(&mut hdr, 0); // PointerToLinenumbers
    w16(&mut hdr, 0); // NumberOfRelocations
    w16(&mut hdr, 0); // NumberOfLinenumbers
    w32(&mut hdr, 0xE000_0020); // CNT_CODE | MEM_EXECUTE | MEM_READ | MEM_WRITE

    // Pad headers out to the section's file offset.
    hdr.resize(TEXT_FILE_OFF as usize, 0);

    // ----------------------------------------------------------------------
    // 3. Concatenate and write.
    // ----------------------------------------------------------------------
    let mut file = hdr;
    file.extend_from_slice(&text);

    let mut out = std::fs::File::create("handwritten.exe")?;
    out.write_all(&file)?;
    println!(
        "Wrote handwritten.exe ({} bytes). Entry RVA 0x{:X}, SizeOfImage 0x{:X}.",
        file.len(),
        TEXT_RVA,
        size_of_image
    );
    Ok(())
}
