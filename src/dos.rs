//! MS-DOS domain model: MZ/NE/LE/PE executable headers, DOS memory
//! blocks, and device-driver parameter blocks.
//!
//! Faithful to DOS executable formats: MZ header (`MZ` magic, bytes
//! in last page, pages, header paragraphs, min/max alloc, SS:SP,
//! checksum, IP:CS, reloc table offset/count, overlay offset), NE
//! (New Executable, OS/2 & Windows 1.x/2.x, `NE` signature at header
//! paragraph), LE/LX (DOS4GW, `LE`/`LX`), and PE (`MZ` stub + `PE\0\0`).
#![forbid(unsafe_code)]

/// DOS executable format detected from header bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExeFormat {
    /// MZ only (plain DOS .EXE).
    Mz,
    /// NE — New Executable (OS/2 1.x, Windows 16-bit).
    Ne,
    /// LE — Linear Executable (DOS4GW, OS/2 2.x).
    Le,
    /// LX — Linear Executable 386 variant.
    Lx,
    /// PE — Portable Executable (Windows NT+; DOS stub + PE header).
    Pe,
    /// COM — raw binary loaded at CS:0100 (no header).
    Com,
    /// Unknown magic.
    Unknown,
}

/// Parsed MZ header fields (first 28 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MzHeader {
    /// Magic `MZ` (0x5A4D).
    pub magic: u16,
    /// Bytes used in last page.
    pub last_page_bytes: u16,
    /// File size in 512-byte pages.
    pub pages: u16,
    /// Header size in 16-byte paragraphs.
    pub header_paragraphs: u16,
    /// Minimum memory allocation (paragraphs).
    pub min_alloc: u16,
    /// Maximum memory allocation (paragraphs).
    pub max_alloc: u16,
    /// Initial SS relative to load module.
    pub ss: u16,
    /// Initial SP.
    pub sp: u16,
    /// Checksum (ones-complement).
    pub checksum: u16,
    /// Initial IP.
    pub ip: u16,
    /// Initial CS relative to load module.
    pub cs: u16,
    /// Relocation table offset (from file start).
    pub reloc_offset: u16,
    /// Number of relocation entries.
    pub reloc_count: u16,
}

/// One relocation entry: segment value at `offset` gets load-segment
/// added (segmented) — the classic DOS fixup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelocEntry {
    /// Offset within load module (paragraphs).
    pub offset: u16,
    /// Segment index into load module (paragraphs).
    pub segment: u16,
}

fn le16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(off)?, *b.get(off + 1)?]))
}

/// Parse the MZ header from file bytes.
pub fn parse_mz(b: &[u8]) -> Option<MzHeader> {
    let magic = le16(b, 0)?;
    if magic != 0x5A4D {
        return None;
    }
    Some(MzHeader {
        magic,
        last_page_bytes: le16(b, 2)?,
        pages: le16(b, 4)?,
        header_paragraphs: le16(b, 8)?,
        min_alloc: le16(b, 10)?,
        max_alloc: le16(b, 12)?,
        ss: le16(b, 14)?,
        sp: le16(b, 16)?,
        checksum: le16(b, 18)?,
        ip: le16(b, 20)?,
        cs: le16(b, 22)?,
        reloc_offset: le16(b, 24)?,
        reloc_count: le16(b, 6)?, // crlc at 0x06; 0x1A is overlay number
    })
}

/// Read the relocation table following the MZ header.
pub fn read_relocs(b: &[u8], mz: &MzHeader) -> Vec<RelocEntry> {
    let mut out = Vec::with_capacity(mz.reloc_count as usize);
    for i in 0..mz.reloc_count as usize {
        let off = mz.reloc_offset as usize + i * 4;
        let (Some(offset), Some(segment)) = (le16(b, off), le16(b, off + 2)) else {
            break;
        };
        out.push(RelocEntry { offset, segment });
    }
    out
}

/// Total file size implied by the header (pages*512 adjusted by
/// last_page_bytes; 0 means full last page).
pub fn image_size(mz: &MzHeader) -> u64 {
    let last = if mz.last_page_bytes == 0 {
        512
    } else {
        mz.last_page_bytes as u64
    };
    (mz.pages as u64 - 1) * 512 + last
}

/// Load-module size in bytes (file minus header).
pub fn load_module_size(mz: &MzHeader) -> u64 {
    let hdr = mz.header_paragraphs as u64 * 16;
    image_size(mz).saturating_sub(hdr)
}

/// Detect the executable format.
pub fn detect_format(b: &[u8]) -> ExeFormat {
    if b.len() < 2 {
        return ExeFormat::Unknown;
    }
    if b[0] == b'M' && b[1] == b'Z' {
        // check for NE/LE/LX/PE signatures at the header-paragraph offset
        if let Some(mz) = parse_mz(b) {
            let ne_off = mz.header_paragraphs as usize * 16;
            if b.get(ne_off..ne_off + 2) == Some(b"NE") {
                return ExeFormat::Ne;
            }
            if b.get(ne_off..ne_off + 2) == Some(b"LE") {
                return ExeFormat::Le;
            }
            if b.get(ne_off..ne_off + 2) == Some(b"LX") {
                return ExeFormat::Lx;
            }
        }
        // PE: e_lfanew (u32 at 0x3C) points to "PE\0\0"
        if let (Some(lo), Some(hi)) = (le16(b, 0x3C), le16(b, 0x3E)) {
            let pe_off = lo as usize | ((hi as usize) << 16);
            if b.get(pe_off..pe_off + 4) == Some(b"PE\0\0") {
                return ExeFormat::Pe;
            }
        }
        return ExeFormat::Mz;
    }
    if b[0] == b'C' && b[1] == b'O' && b[2] == b'M' {
        // COM files have no magic — caller decides; treat tiny raw
        // binaries without MZ as Com only when asked. Keep Unknown.
        return ExeFormat::Unknown;
    }
    ExeFormat::Unknown
}

/// Initial CS:IP as linear offset within the load module
/// (paragraphs → bytes).
pub fn entry_offset(mz: &MzHeader) -> u32 {
    (mz.cs as u32) * 16 + mz.ip as u32
}

/// Initial SS:SP as linear offset (top of stack segment).
pub fn stack_offset(mz: &MzHeader) -> u32 {
    (mz.ss as u32) * 16 + mz.sp as u32
}

// ---------- DOS memory model ----------

/// A DOS memory-control block (MCB) chain entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryBlock {
    /// Owner process ID (0 = free, 8 = DOS kernel).
    pub owner: u16,
    /// Block size in paragraphs.
    pub size_paragraphs: u16,
    /// Block type tag ('M'/'Z' in the signature byte of real MCBs;
    /// modelled here for layout math).
    pub last: bool,
}

impl MemoryBlock {
    /// Block size in bytes.
    pub fn bytes(&self) -> u32 {
        self.size_paragraphs as u32 * 16
    }
}

/// Compute the MCB chain layout for a given conventional-memory size.
/// First block is reserved for DOS+BIOS, rest is one free block.
pub fn conventional_layout(mem_kb: u32) -> Vec<MemoryBlock> {
    let total_para = mem_kb * 64; // 1 KB = 64 paragraphs
    let dos_para: u16 = 16; // ~1KB DOS+BIOS reservation (simplified)
    let free_para = (total_para as u64).saturating_sub(dos_para as u64) as u16;
    vec![
        MemoryBlock {
            owner: 8,
            size_paragraphs: dos_para,
            last: false,
        },
        MemoryBlock {
            owner: 0,
            size_paragraphs: free_para,
            last: true,
        },
    ]
}

/// Allocate `paras` paragraphs from the free block; returns the new
/// chain or None if it doesn't fit.
pub fn alloc(chain: &mut Vec<MemoryBlock>, owner: u16, paras: u16) -> Option<u16> {
    for i in 0..chain.len() {
        if chain[i].owner == 0 && chain[i].size_paragraphs >= paras {
            let remaining = chain[i].size_paragraphs - paras;
            chain[i] = MemoryBlock {
                owner,
                size_paragraphs: paras,
                last: remaining == 0,
            };
            if remaining > 0 {
                chain.insert(
                    i + 1,
                    MemoryBlock {
                        owner: 0,
                        size_paragraphs: remaining,
                        last: true,
                    },
                );
            }
            let last_idx = chain.len() - 1;
            for (j, b) in chain.iter_mut().enumerate() {
                b.last = j == last_idx;
            }
            return Some(paras);
        }
    }
    None
}

/// Free all blocks owned by `owner`, coalescing adjacent free blocks.
pub fn free_owner(chain: &mut Vec<MemoryBlock>, owner: u16) {
    for b in chain.iter_mut() {
        if b.owner == owner {
            b.owner = 0;
        }
    }
    // coalesce adjacent free blocks
    let mut i = 0;
    while i + 1 < chain.len() {
        if chain[i].owner == 0 && chain[i + 1].owner == 0 {
            chain[i].size_paragraphs += chain[i + 1].size_paragraphs;
            chain.remove(i + 1);
        } else {
            i += 1;
        }
    }
    let last_idx = chain.len() - 1;
    for (j, b) in chain.iter_mut().enumerate() {
        b.last = j == last_idx;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal MZ fixture: header_paragraphs=2, one reloc.
    fn mz_fixture() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[0] = b'M';
        b[1] = b'Z';
        b[2..4].copy_from_slice(&0x200u16.to_le_bytes()); // last page bytes
        b[4..6].copy_from_slice(&1u16.to_le_bytes()); // pages
        b[6..8].copy_from_slice(&1u16.to_le_bytes()); // reloc count (crlc)
        b[8..10].copy_from_slice(&2u16.to_le_bytes()); // hdr paras
        b[10..12].copy_from_slice(&0u16.to_le_bytes()); // min alloc
        b[12..14].copy_from_slice(&0u16.to_le_bytes()); // max alloc
        b[14..16].copy_from_slice(&0u16.to_le_bytes()); // ss
        b[16..18].copy_from_slice(&0x100u16.to_le_bytes()); // sp
        b[18..20].copy_from_slice(&0u16.to_le_bytes()); // checksum
        b[20..22].copy_from_slice(&0u16.to_le_bytes()); // ip
        b[22..24].copy_from_slice(&0u16.to_le_bytes()); // cs
        b[24..26].copy_from_slice(&0x1Cu16.to_le_bytes()); // reloc off
                                                           // reloc entry at 0x1C: offset=0x10, segment=0
        b[0x1C..0x1E].copy_from_slice(&0x10u16.to_le_bytes());
        b[0x1E..0x20].copy_from_slice(&0u16.to_le_bytes());
        b
    }

    #[test]
    fn parses_mz_header() {
        let b = mz_fixture();
        let mz = parse_mz(&b).unwrap();
        assert_eq!(mz.magic, 0x5A4D);
        assert_eq!(mz.header_paragraphs, 2);
        assert_eq!(mz.sp, 0x100);
        assert_eq!(stack_offset(&mz), 0x100);
        let relocs = read_relocs(&b, &mz);
        assert_eq!(relocs.len(), 1);
        assert_eq!(relocs[0].offset, 0x10);
        assert_eq!(image_size(&mz), 512);
        assert_eq!(load_module_size(&mz), 512 - 32);
    }

    #[test]
    fn detects_formats() {
        assert_eq!(detect_format(&mz_fixture()), ExeFormat::Mz);
        // NE signature at header_paragraphs*16 = 32
        let mut ne = mz_fixture();
        ne[32] = b'N';
        ne[33] = b'E';
        assert_eq!(detect_format(&ne), ExeFormat::Ne);
        let mut le = mz_fixture();
        le[32] = b'L';
        le[33] = b'E';
        assert_eq!(detect_format(&le), ExeFormat::Le);
        assert_eq!(detect_format(b"MZ"), ExeFormat::Mz);
        assert_eq!(detect_format(b"\x7fELF"), ExeFormat::Unknown);
        assert_eq!(detect_format(&[0u8; 4]), ExeFormat::Unknown);
    }

    #[test]
    fn memory_layout_and_alloc() {
        let mut chain = conventional_layout(640);
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[0].owner, 8);
        assert!(chain[1].owner == 0);
        // allocate 100 paragraphs for pid 42
        assert_eq!(alloc(&mut chain, 42, 100), Some(100));
        assert_eq!(chain[1].owner, 42);
        assert_eq!(chain[1].size_paragraphs, 100);
        assert_eq!(chain[2].owner, 0);
        // free and coalesce
        free_owner(&mut chain, 42);
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[1].size_paragraphs, 640 * 64 - 16);
        // alloc too big fails
        assert!(alloc(&mut chain, 1, u16::MAX).is_none());
    }
}
