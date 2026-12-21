//! Universal Mach-O containers and iOS resource identification (LLP 1214.002 D2, LLP 1242 D3).

pub const CPU_TYPE_ARM64: u32 = 0x0100_000c;

fn magic(bytes: &[u8]) -> Option<u32> {
    bytes.first_chunk().copied().map(u32::from_be_bytes)
}

pub fn has_native_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x7fELF")
        || bytes.starts_with(b"!<arch>\n")
        || matches!(magic(bytes), Some(0xfeed_facf | 0xcffa_edfe))
        || fat_format(bytes).is_some()
}

/// The caller supplies at least the first eight bytes, or the whole file if shorter.
pub fn ios_resource(bytes: &[u8]) -> bool {
    !has_native_magic(bytes)
        && !matches!(magic(bytes), Some(0xfeed_face | 0xcefa_edfe))
        && !bytes.starts_with(b"#!")
}

// Entry width and byte order of the architecture table.
fn fat_format(bytes: &[u8]) -> Option<(usize, bool)> {
    match magic(bytes)? {
        0xcafe_babe => Some((20, true)),
        0xbeba_feca => Some((20, false)),
        0xcafe_babf => Some((32, true)),
        0xbfba_feca => Some((32, false)),
        _ => None,
    }
}

/// Visit every declared slice. A thin file must itself be arm64.
/// The visitor checks the actual Mach-O header against the expected CPU.
pub fn visit_slices<E>(
    bytes: &[u8],
    invalid: impl Fn(&'static str) -> E,
    mut visit: impl FnMut(u32, &[u8]) -> Result<(), E>,
) -> Result<(), E> {
    let Some((width, big)) = fat_format(bytes) else {
        return visit(CPU_TYPE_ARM64, bytes);
    };
    let word = if big {
        u32::from_be_bytes
    } else {
        u32::from_le_bytes
    };
    let long = if big {
        u64::from_be_bytes
    } else {
        u64::from_le_bytes
    };
    let header = bytes
        .get(..8)
        .ok_or_else(|| invalid("truncated fat Mach-O header"))?;
    let count = word(header[4..].try_into().unwrap()) as usize;
    if !(1..=64).contains(&count) {
        return Err(invalid("invalid universal Mach-O slice count"));
    }
    let end = 8 + count * width;
    let table = bytes
        .get(8..end)
        .ok_or_else(|| invalid("universal Mach-O table exceeds file bounds"))?;
    let mut arm64 = false;
    for entry in table.chunks_exact(width) {
        let cpu = word(entry[..4].try_into().unwrap());
        let (offset, size) = if width == 32 {
            (
                long(entry[8..16].try_into().unwrap()),
                long(entry[16..24].try_into().unwrap()),
            )
        } else {
            (
                u64::from(word(entry[8..12].try_into().unwrap())),
                u64::from(word(entry[12..16].try_into().unwrap())),
            )
        };
        let limit = offset
            .checked_add(size)
            .filter(|&n| offset >= end as u64 && n <= bytes.len() as u64)
            .ok_or_else(|| invalid("universal Mach-O slice out of bounds"))?;
        visit(cpu, &bytes[offset as usize..limit as usize])?;
        arm64 |= cpu == CPU_TYPE_ARM64;
    }
    if !arm64 {
        return Err(invalid("universal Mach-O contains no ARM64 slice"));
    }
    Ok(())
}
