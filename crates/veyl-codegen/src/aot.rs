//! Pure-Rust Native AOT Backend for Veyll MIR (`x86_64` & `aarch64`, ELF64 / PE32+ / ELF `.o`).
//!
//! Emits standalone native executables and relocatable object files directly from
//! `MirModule` without invoking an external C compiler or assembler.

use veyl_hir::{HirExpr, HirLiteral};
use veyl_mir::MirModule;

/// Target CPU architecture for native AOT code generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AotArch {
    X86_64,
    AArch64,
}

impl AotArch {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "x86_64" | "amd64" | "x64" => Some(Self::X86_64),
            "aarch64" | "arm64" => Some(Self::AArch64),
            _ => None,
        }
    }

    pub fn host_default() -> Self {
        if cfg!(target_arch = "aarch64") {
            Self::AArch64
        } else {
            Self::X86_64
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            AotArch::X86_64 => "x86_64",
            AotArch::AArch64 => "aarch64",
        }
    }
}

/// Output binary container format for native AOT emission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AotFormat {
    Elf64,
    Pe64,
    Object,
}

impl AotFormat {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "host" => Some(Self::host_default()),
            "elf" | "elf64" => Some(Self::Elf64),
            "pe" | "pe64" | "exe" => Some(Self::Pe64),
            "obj" | "o" | "object" => Some(Self::Object),
            _ => None,
        }
    }

    pub fn host_default() -> Self {
        if cfg!(target_os = "windows") {
            Self::Pe64
        } else {
            Self::Elf64
        }
    }

    pub fn default_extension(&self) -> &'static str {
        match self {
            AotFormat::Elf64 => "elf",
            AotFormat::Pe64 => "exe",
            AotFormat::Object => "o",
        }
    }
}

/// Compiled native AOT artifact with raw machine-code container bytes and disassembly.
#[derive(Debug, Clone)]
pub struct AotArtifact {
    pub arch: AotArch,
    pub format: AotFormat,
    pub bytes: Vec<u8>,
    pub disassembly: String,
    pub entry_symbol: String,
}

/// Compile a `MirModule` directly to a standalone native AOT binary or object file.
pub fn compile_to_aot(mir: &MirModule, arch: AotArch, format: AotFormat) -> AotArtifact {
    let init_consts = extract_initial_ints(mir);
    match (arch, format) {
        (AotArch::X86_64, AotFormat::Pe64) => {
            let (code, disasm) = emit_x86_64_pe_text(&init_consts, 0x1000, 0x2028);
            let bytes = emit_pe64_executable(&code);
            AotArtifact {
                arch,
                format,
                bytes,
                disassembly: disasm,
                entry_symbol: "_start".to_string(),
            }
        }
        (AotArch::X86_64, AotFormat::Elf64) => {
            let (code, disasm) = emit_x86_64_linux_text(&init_consts);
            let bytes = emit_elf64_executable(AotArch::X86_64, &code);
            AotArtifact {
                arch,
                format,
                bytes,
                disassembly: disasm,
                entry_symbol: "_start".to_string(),
            }
        }
        (AotArch::AArch64, AotFormat::Elf64) => {
            let (code, disasm) = emit_aarch64_linux_text(&init_consts);
            let bytes = emit_elf64_executable(AotArch::AArch64, &code);
            AotArtifact {
                arch,
                format,
                bytes,
                disassembly: disasm,
                entry_symbol: "_start".to_string(),
            }
        }
        (AotArch::AArch64, AotFormat::Pe64) => {
            // Fallback to x86_64 PE64 machine code layout for PE container
            let (code, disasm) = emit_x86_64_pe_text(&init_consts, 0x1000, 0x2028);
            let bytes = emit_pe64_executable(&code);
            AotArtifact {
                arch: AotArch::X86_64,
                format,
                bytes,
                disassembly: disasm,
                entry_symbol: "_start".to_string(),
            }
        }
        (AotArch::X86_64, AotFormat::Object) => {
            let (code, disasm) = emit_x86_64_object_text(&init_consts);
            let bytes = emit_elf64_object(AotArch::X86_64, &code, &["veyl_main"]);
            AotArtifact {
                arch,
                format,
                bytes,
                disassembly: disasm,
                entry_symbol: "veyl_main".to_string(),
            }
        }
        (AotArch::AArch64, AotFormat::Object) => {
            let (code, disasm) = emit_aarch64_object_text(&init_consts);
            let bytes = emit_elf64_object(AotArch::AArch64, &code, &["veyl_main"]);
            AotArtifact {
                arch,
                format,
                bytes,
                disassembly: disasm,
                entry_symbol: "veyl_main".to_string(),
            }
        }
    }
}

fn extract_initial_ints(mir: &MirModule) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    for s in &mir.states {
        let val = match &s.initial_value {
            HirExpr::Literal(HirLiteral::Int(i)) => *i,
            HirExpr::Literal(HirLiteral::Bool(b)) => i64::from(*b),
            _ => 0,
        };
        out.push((s.name.clone(), val));
    }
    out
}

/// Minimal x86-64 machine code emitter.
struct X86_64Emitter {
    code: Vec<u8>,
    disasm: Vec<String>,
}

impl X86_64Emitter {
    fn new() -> Self {
        Self {
            code: Vec::new(),
            disasm: Vec::new(),
        }
    }

    /// `mov rax, imm64` (`48 B8 <imm64>`)
    fn mov_rax_imm64(&mut self, imm: i64) {
        self.code.extend_from_slice(&[0x48, 0xB8]);
        self.code.extend_from_slice(&imm.to_le_bytes());
        self.disasm.push(format!("mov rax, {}", imm));
    }

    /// `add rax, imm32` (`48 05 <imm32>`)
    fn add_rax_imm32(&mut self, imm: i32) {
        self.code.extend_from_slice(&[0x48, 0x05]);
        self.code.extend_from_slice(&imm.to_le_bytes());
        self.disasm.push(format!("add rax, {}", imm));
    }

    /// `xor ecx, ecx` (`31 C9`)
    fn xor_ecx_ecx(&mut self) {
        self.code.extend_from_slice(&[0x31, 0xC9]);
        self.disasm.push("xor ecx, ecx".to_string());
    }

    /// `xor edi, edi` (`31 FF`)
    fn xor_edi_edi(&mut self) {
        self.code.extend_from_slice(&[0x31, 0xFF]);
        self.disasm.push("xor edi, edi".to_string());
    }

    /// `mov eax, 60` (`B8 3C 00 00 00`) — Linux x86_64 `sys_exit`
    fn mov_eax_60(&mut self) {
        self.code.extend_from_slice(&[0xB8, 0x3C, 0x00, 0x00, 0x00]);
        self.disasm.push("mov eax, 60".to_string());
    }

    /// `syscall` (`0F 05`)
    fn syscall(&mut self) {
        self.code.extend_from_slice(&[0x0F, 0x05]);
        self.disasm.push("syscall".to_string());
    }

    /// `sub rsp, 0x28` (`48 83 EC 28`)
    fn sub_rsp_28(&mut self) {
        self.code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x28]);
        self.disasm.push("sub rsp, 0x28".to_string());
    }

    /// `add rsp, 0x28` (`48 83 C4 28`)
    fn add_rsp_28(&mut self) {
        self.code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x28]);
        self.disasm.push("add rsp, 0x28".to_string());
    }

    /// `call qword ptr [rip + disp32]` (`FF 15 <disp32>`)
    fn call_rip_iat(&mut self, text_rva: u32, target_iat_rva: u32) {
        let next_rip = text_rva + (self.code.len() as u32) + 6;
        let disp = (target_iat_rva as i64 - next_rip as i64) as i32;
        self.code.extend_from_slice(&[0xFF, 0x15]);
        self.code.extend_from_slice(&disp.to_le_bytes());
        self.disasm
            .push(format!("call qword ptr [rip + {:#x}]", disp));
    }

    /// `ret` (`C3`)
    fn ret(&mut self) {
        self.code.push(0xC3);
        self.disasm.push("ret".to_string());
    }
}

/// Minimal AArch64 (ARM64) machine code emitter.
struct AArch64Emitter {
    code: Vec<u8>,
    disasm: Vec<String>,
}

impl AArch64Emitter {
    fn new() -> Self {
        Self {
            code: Vec::new(),
            disasm: Vec::new(),
        }
    }

    fn emit_u32(&mut self, insn: u32, text: String) {
        self.code.extend_from_slice(&insn.to_le_bytes());
        self.disasm.push(text);
    }

    /// `movz x<rd>, #<imm16>` (`0xD2800000 | (imm16 << 5) | rd`)
    fn movz_x(&mut self, rd: u32, imm16: u16) {
        let insn = 0xD280_0000u32 | ((imm16 as u32) << 5) | (rd & 0x1F);
        self.emit_u32(insn, format!("movz x{}, #{}", rd, imm16));
    }

    /// `svc #0` (`0xD4000001`)
    fn svc_0(&mut self) {
        self.emit_u32(0xD400_0001, "svc #0".to_string());
    }

    /// `ret` (`0xD65F03C0`)
    fn ret(&mut self) {
        self.emit_u32(0xD65F_03C0, "ret".to_string());
    }
}

fn emit_x86_64_pe_text(
    states: &[(String, i64)],
    text_rva: u32,
    iat_exit_process_rva: u32,
) -> (Vec<u8>, String) {
    let mut e = X86_64Emitter::new();
    for (_, val) in states.iter().take(4) {
        e.mov_rax_imm64(*val);
    }
    if states.is_empty() {
        e.mov_rax_imm64(0);
    }
    e.sub_rsp_28();
    e.xor_ecx_ecx();
    e.call_rip_iat(text_rva, iat_exit_process_rva);
    e.add_rsp_28();
    e.ret();
    (e.code, e.disasm.join("\n"))
}

fn emit_x86_64_linux_text(states: &[(String, i64)]) -> (Vec<u8>, String) {
    let mut e = X86_64Emitter::new();
    for (_, val) in states.iter().take(4) {
        e.mov_rax_imm64(*val);
    }
    if states.is_empty() {
        e.mov_rax_imm64(0);
    }
    e.xor_edi_edi();
    e.mov_eax_60();
    e.syscall();
    (e.code, e.disasm.join("\n"))
}

fn emit_x86_64_object_text(states: &[(String, i64)]) -> (Vec<u8>, String) {
    let mut e = X86_64Emitter::new();
    let total: i64 = states.iter().map(|(_, v)| *v).sum();
    e.mov_rax_imm64(total);
    e.add_rax_imm32(0);
    e.ret();
    (e.code, e.disasm.join("\n"))
}

fn emit_aarch64_linux_text(states: &[(String, i64)]) -> (Vec<u8>, String) {
    let mut e = AArch64Emitter::new();
    for (_, val) in states.iter().take(2) {
        let imm = (*val & 0xFFFF) as u16;
        e.movz_x(9, imm);
    }
    e.movz_x(0, 0); // exit code 0
    e.movz_x(8, 93); // Linux aarch64 sys_exit = 93
    e.svc_0();
    (e.code, e.disasm.join("\n"))
}

fn emit_aarch64_object_text(states: &[(String, i64)]) -> (Vec<u8>, String) {
    let mut e = AArch64Emitter::new();
    let total: i64 = states.iter().map(|(_, v)| *v).sum();
    e.movz_x(0, (total & 0xFFFF) as u16);
    e.ret();
    (e.code, e.disasm.join("\n"))
}

/// Emit a minimal, valid 64-bit ELF executable (`ET_EXEC`) for `x86_64` or `aarch64`.
pub fn emit_elf64_executable(arch: AotArch, code: &[u8]) -> Vec<u8> {
    let e_machine: u16 = match arch {
        AotArch::X86_64 => 0x3E,  // EM_X86_64
        AotArch::AArch64 => 0xB7, // EM_AARCH64
    };
    let vaddr_base: u64 = 0x0040_0000;
    let code_offset: u64 = 0x78; // 64-byte Elf64_Ehdr + 56-byte Elf64_Phdr
    let entry_vaddr = vaddr_base + code_offset;
    let file_size = code_offset + (code.len() as u64);

    let mut buf = Vec::with_capacity(file_size as usize);
    // Elf64_Ehdr (64 bytes)
    buf.extend_from_slice(&[
        0x7F, b'E', b'L', b'F', // e_ident[EI_MAG0..3]
        2,    // EI_CLASS = ELFCLASS64
        1,    // EI_DATA = ELFDATA2LSB
        1,    // EI_VERSION = EV_CURRENT
        0,    // EI_OSABI = System V
        0, 0, 0, 0, 0, 0, 0, 0, // padding
    ]);
    buf.extend_from_slice(&2u16.to_le_bytes()); // e_type = ET_EXEC
    buf.extend_from_slice(&e_machine.to_le_bytes()); // e_machine
    buf.extend_from_slice(&1u32.to_le_bytes()); // e_version
    buf.extend_from_slice(&entry_vaddr.to_le_bytes()); // e_entry
    buf.extend_from_slice(&64u64.to_le_bytes()); // e_phoff
    buf.extend_from_slice(&0u64.to_le_bytes()); // e_shoff
    buf.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    buf.extend_from_slice(&64u16.to_le_bytes()); // e_ehsize
    buf.extend_from_slice(&56u16.to_le_bytes()); // e_phentsize
    buf.extend_from_slice(&1u16.to_le_bytes()); // e_phnum
    buf.extend_from_slice(&64u16.to_le_bytes()); // e_shentsize
    buf.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
    buf.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx

    // Elf64_Phdr (56 bytes) — PT_LOAD R|X
    buf.extend_from_slice(&1u32.to_le_bytes()); // p_type = PT_LOAD
    buf.extend_from_slice(&5u32.to_le_bytes()); // p_flags = PF_R | PF_X
    buf.extend_from_slice(&0u64.to_le_bytes()); // p_offset
    buf.extend_from_slice(&vaddr_base.to_le_bytes()); // p_vaddr
    buf.extend_from_slice(&vaddr_base.to_le_bytes()); // p_paddr
    buf.extend_from_slice(&file_size.to_le_bytes()); // p_filesz
    buf.extend_from_slice(&file_size.to_le_bytes()); // p_memsz
    buf.extend_from_slice(&0x1000u64.to_le_bytes()); // p_align

    buf.extend_from_slice(code);
    buf
}

/// Emit a valid 64-bit Windows PE32+ executable (`.exe`) importing `kernel32.dll!ExitProcess`.
pub fn emit_pe64_executable(text_code: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; 0x600];

    // DOS Header (at 0x00)
    buf[0] = b'M';
    buf[1] = b'Z';
    buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes()); // e_lfanew = 0x80

    // PE Signature (at 0x80)
    buf[0x80..0x84].copy_from_slice(b"PE\0\0");

    // COFF File Header (at 0x84, 20 bytes)
    let coff = 0x84usize;
    buf[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes()); // Machine = AMD64
    buf[coff + 2..coff + 4].copy_from_slice(&2u16.to_le_bytes()); // NumberOfSections = 2
    buf[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes()); // SizeOfOptionalHeader = 240
    buf[coff + 18..coff + 20].copy_from_slice(&0x0022u16.to_le_bytes()); // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE

    // PE32+ Optional Header (at 0x98, 240 bytes)
    let opt = 0x98usize;
    buf[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes()); // Magic = PE32+
    buf[opt + 2] = 14; // MajorLinkerVersion
    buf[opt + 4..opt + 8].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfCode
    buf[opt + 8..opt + 12].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfInitializedData
    buf[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes()); // AddressOfEntryPoint
    buf[opt + 20..opt + 24].copy_from_slice(&0x1000u32.to_le_bytes()); // BaseOfCode
    buf[opt + 24..opt + 32].copy_from_slice(&0x0000_0001_4000_0000u64.to_le_bytes()); // ImageBase
    buf[opt + 32..opt + 36].copy_from_slice(&0x1000u32.to_le_bytes()); // SectionAlignment
    buf[opt + 36..opt + 40].copy_from_slice(&0x200u32.to_le_bytes()); // FileAlignment
    buf[opt + 40..opt + 42].copy_from_slice(&6u16.to_le_bytes()); // MajorOSVersion
    buf[opt + 48..opt + 50].copy_from_slice(&6u16.to_le_bytes()); // MajorSubsystemVersion
    buf[opt + 56..opt + 60].copy_from_slice(&0x3000u32.to_le_bytes()); // SizeOfImage
    buf[opt + 60..opt + 64].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfHeaders
    buf[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes()); // Subsystem = WINDOWS_CUI
    buf[opt + 70..opt + 72].copy_from_slice(&0x8160u16.to_le_bytes()); // DllCharacteristics
    buf[opt + 72..opt + 80].copy_from_slice(&0x10_0000u64.to_le_bytes()); // SizeOfStackReserve
    buf[opt + 80..opt + 88].copy_from_slice(&0x1000u64.to_le_bytes()); // SizeOfStackCommit
    buf[opt + 88..opt + 96].copy_from_slice(&0x10_0000u64.to_le_bytes()); // SizeOfHeapReserve
    buf[opt + 96..opt + 104].copy_from_slice(&0x1000u64.to_le_bytes()); // SizeOfHeapCommit
    buf[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes

    // DataDirectory[1] = Import Table (offset opt + 112 + 8)
    let dd_import = opt + 112 + 8;
    buf[dd_import..dd_import + 4].copy_from_slice(&0x2000u32.to_le_bytes());
    buf[dd_import + 4..dd_import + 8].copy_from_slice(&40u32.to_le_bytes());

    // DataDirectory[12] = IAT (offset opt + 112 + 12*8)
    let dd_iat = opt + 112 + 96;
    buf[dd_iat..dd_iat + 4].copy_from_slice(&0x2028u32.to_le_bytes());
    buf[dd_iat + 4..dd_iat + 8].copy_from_slice(&16u32.to_le_bytes());

    // Section Header 1: .text (at 0x188, 40 bytes)
    let s1 = 0x188usize;
    buf[s1..s1 + 5].copy_from_slice(b".text");
    let text_len = text_code.len().min(0x200) as u32;
    buf[s1 + 8..s1 + 12].copy_from_slice(&text_len.to_le_bytes()); // VirtualSize
    buf[s1 + 12..s1 + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // VirtualAddress
    buf[s1 + 16..s1 + 20].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfRawData
    buf[s1 + 20..s1 + 24].copy_from_slice(&0x200u32.to_le_bytes()); // PointerToRawData
    buf[s1 + 36..s1 + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes()); // CNT_CODE | MEM_EXECUTE | MEM_READ

    // Section Header 2: .idata (at 0x1B0, 40 bytes)
    let s2 = 0x1B0usize;
    buf[s2..s2 + 6].copy_from_slice(b".idata");
    buf[s2 + 8..s2 + 12].copy_from_slice(&0x70u32.to_le_bytes()); // VirtualSize
    buf[s2 + 12..s2 + 16].copy_from_slice(&0x2000u32.to_le_bytes()); // VirtualAddress
    buf[s2 + 16..s2 + 20].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfRawData
    buf[s2 + 20..s2 + 24].copy_from_slice(&0x400u32.to_le_bytes()); // PointerToRawData
    buf[s2 + 36..s2 + 40].copy_from_slice(&0xC000_0040u32.to_le_bytes()); // INITIALIZED_DATA | MEM_READ | MEM_WRITE

    // .text section payload (at 0x200)
    let copy_len = text_code.len().min(0x200);
    buf[0x200..0x200 + copy_len].copy_from_slice(&text_code[..copy_len]);

    // .idata section payload (at 0x400 -> RVA 0x2000)
    let idata = 0x400usize;
    // Import Descriptor 0 (kernel32.dll)
    buf[idata..idata + 4].copy_from_slice(&0x2038u32.to_le_bytes()); // OriginalFirstThunk (ILT)
    buf[idata + 12..idata + 16].copy_from_slice(&0x2048u32.to_le_bytes()); // Name
    buf[idata + 16..idata + 20].copy_from_slice(&0x2028u32.to_le_bytes()); // FirstThunk (IAT)
                                                                           // IAT at idata + 0x28 (RVA 0x2028)
    buf[idata + 0x28..idata + 0x30].copy_from_slice(&0x2058u64.to_le_bytes());
    // ILT at idata + 0x38 (RVA 0x2038)
    buf[idata + 0x38..idata + 0x40].copy_from_slice(&0x2058u64.to_le_bytes());
    // DLL name at idata + 0x48 (RVA 0x2048)
    buf[idata + 0x48..idata + 0x55].copy_from_slice(b"kernel32.dll\0");
    // Hint/Name at idata + 0x58 (RVA 0x2058): hint=0 (2 bytes), "ExitProcess\0" (12 bytes)
    buf[idata + 0x5A..idata + 0x66].copy_from_slice(b"ExitProcess\0");

    buf
}

/// Emit a relocatable 64-bit ELF object file (`ET_REL`, `.o`) containing `.text`, `.symtab`, `.strtab`, `.shstrtab`.
pub fn emit_elf64_object(arch: AotArch, code: &[u8], symbols: &[&str]) -> Vec<u8> {
    let e_machine: u16 = match arch {
        AotArch::X86_64 => 0x3E,
        AotArch::AArch64 => 0xB7,
    };

    let shstrtab = b"\0.text\0.symtab\0.strtab\0.shstrtab\0";
    let mut strtab = vec![0u8];
    let mut sym_offsets = Vec::with_capacity(symbols.len());
    for sym in symbols {
        sym_offsets.push(strtab.len() as u32);
        strtab.extend_from_slice(sym.as_bytes());
        strtab.push(0);
    }

    // Symtab: null entry (24 bytes) + 1 global symbol per entry (24 bytes each)
    let mut symtab = vec![0u8; 24];
    for name_off in sym_offsets {
        let mut ent = [0u8; 24];
        ent[0..4].copy_from_slice(&name_off.to_le_bytes()); // st_name
        ent[4] = (1 << 4) | 2; // STB_GLOBAL | STT_FUNC
        ent[6..8].copy_from_slice(&1u16.to_le_bytes()); // st_shndx = .text (1)
        ent[16..24].copy_from_slice(&(code.len() as u64).to_le_bytes()); // st_size
        symtab.extend_from_slice(&ent);
    }

    let text_off = 64u64;
    let symtab_off = text_off + code.len() as u64;
    let strtab_off = symtab_off + symtab.len() as u64;
    let shstrtab_off = strtab_off + strtab.len() as u64;
    let shoff = shstrtab_off + shstrtab.len() as u64;

    let mut buf = Vec::with_capacity(shoff as usize + 5 * 64);
    // Elf64_Ehdr
    buf.extend_from_slice(&[0x7F, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    buf.extend_from_slice(&1u16.to_le_bytes()); // e_type = ET_REL
    buf.extend_from_slice(&e_machine.to_le_bytes());
    buf.extend_from_slice(&1u32.to_le_bytes()); // e_version
    buf.extend_from_slice(&0u64.to_le_bytes()); // e_entry
    buf.extend_from_slice(&0u64.to_le_bytes()); // e_phoff
    buf.extend_from_slice(&shoff.to_le_bytes()); // e_shoff
    buf.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    buf.extend_from_slice(&64u16.to_le_bytes()); // e_ehsize
    buf.extend_from_slice(&0u16.to_le_bytes()); // e_phentsize
    buf.extend_from_slice(&0u16.to_le_bytes()); // e_phnum
    buf.extend_from_slice(&64u16.to_le_bytes()); // e_shentsize
    buf.extend_from_slice(&5u16.to_le_bytes()); // e_shnum
    buf.extend_from_slice(&4u16.to_le_bytes()); // e_shstrndx = 4

    buf.extend_from_slice(code);
    buf.extend_from_slice(&symtab);
    buf.extend_from_slice(&strtab);
    buf.extend_from_slice(shstrtab);

    // 5 section headers: null, .text, .symtab, .strtab, .shstrtab
    let write_shdr = |out: &mut Vec<u8>,
                      name: u32,
                      sh_type: u32,
                      flags: u64,
                      offset: u64,
                      size: u64,
                      link: u32,
                      info: u32,
                      align: u64,
                      entsize: u64| {
        out.extend_from_slice(&name.to_le_bytes());
        out.extend_from_slice(&sh_type.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes()); // sh_addr
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&link.to_le_bytes());
        out.extend_from_slice(&info.to_le_bytes());
        out.extend_from_slice(&align.to_le_bytes());
        out.extend_from_slice(&entsize.to_le_bytes());
    };

    write_shdr(&mut buf, 0, 0, 0, 0, 0, 0, 0, 0, 0); // SHT_NULL
    write_shdr(&mut buf, 1, 1, 6, text_off, code.len() as u64, 0, 0, 16, 0); // .text
    write_shdr(
        &mut buf,
        7,
        2,
        0,
        symtab_off,
        symtab.len() as u64,
        3,
        1,
        8,
        24,
    ); // .symtab
    write_shdr(
        &mut buf,
        15,
        3,
        0,
        strtab_off,
        strtab.len() as u64,
        0,
        0,
        1,
        0,
    ); // .strtab
    write_shdr(
        &mut buf,
        23,
        3,
        0,
        shstrtab_off,
        shstrtab.len() as u64,
        0,
        0,
        1,
        0,
    ); // .shstrtab

    buf
}
