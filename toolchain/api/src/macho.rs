//! Universal Mach-O containers and the iOS host template rule (LLP 1214.002 D2, LLP 1242 D3).

use crate::invalid_payload as bad;
use std::path::{Component, Path, PathBuf};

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

/// A device link may list sibling frameworks. A reusable template lists no nested code.
pub fn reserved_ios_entry(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        name.as_str(),
        "_codesignature" | "coderesources" | "embedded.mobileprovision"
    ) || [".app", ".appex", ".xpc", ".dylib", ".plugin", ".framework"]
        .iter()
        .any(|s| name.ends_with(s))
}

/// The names a relative path descends through, or `None` if it can leave its root.
/// Whoever reads a host manifest reads its paths through this.
pub fn confined(rel: &Path) -> Option<PathBuf> {
    let names = rel.components().filter(|part| *part != Component::CurDir);
    names
        .map(|part| matches!(part, Component::Normal(_)).then(|| part.as_os_str()))
        .collect()
}

/// A directory suffix can disappear when reading the path but fail on output.
pub fn names_file(path: &Path) -> bool {
    let raw = path.as_os_str().as_encoded_bytes();
    path.file_name().is_some() && !raw.ends_with(b"/") && !raw.ends_with(b"/.")
}

/// Whether a reusable template may hold an entry at `inside`, a path within its bundle.
/// A directory may not stand where the stamper writes a file. A device build signs
/// each entry of `Frameworks` as a framework, which only a per-app link supplies.
pub fn ios_template_entry(inside: &Path, directory: bool, device: bool) -> bool {
    let mut names = inside.iter().map(|name| name.to_string_lossy());
    let first = names.next().unwrap_or_default().to_ascii_lowercase();
    let nested = names.next().is_some();
    let stamped = matches!(
        first.as_str(),
        "info.plist"
            | "privacyinfo.xcprivacy"
            | "hello.plan"
            | "hello.sites"
            | "hello.selections"
            | "font-stacks.json"
            | "vectors.bin"
            | "exact-cohort.json"
    );
    !inside.file_name().is_some_and(reserved_ios_entry)
        && !(directory && !nested && stamped)
        && !(device && first == "frameworks" && (nested || !directory))
}

#[cfg(unix)]
pub fn executable_bit(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
pub fn executable_bit(_: &std::fs::Metadata) -> bool {
    false
}

/// The caller supplies at least the first eight bytes, or the whole file if shorter.
pub fn ios_resource(bytes: &[u8], executable: bool) -> bool {
    !executable
        && !has_native_magic(bytes)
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

const MH_OBJECT: u32 = 1;
const MH_EXECUTE: u32 = 2;
const LC_SEGMENT_64: u32 = 0x19;
const LC_CODE_SIGNATURE: u32 = 0x1D;
const LC_VERSION_MIN_MACOSX: u32 = 0x24;
const LC_VERSION_MIN_IPHONEOS: u32 = 0x25;
const LC_BUILD_VERSION: u32 = 0x32;
const PLATFORM_IOS: u32 = 2;
const PLATFORM_IOSSIMULATOR: u32 = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MachoPolicy {
    MacHost,
    IosArchiveOrBinary,
    IosObject { simulator: bool },
    IosUnsigned { simulator: bool },
    IosTemplate { simulator: bool },
    Stamp,
}

/// Apply the template rule to every slice. The catalogue also checks the ARM64
/// platform, while a direct stamp only needs a reusable executable.
pub fn verify_slice(cpu: u32, bytes: &[u8], path: &str, policy: MachoPolicy) -> crate::Result<()> {
    use MachoPolicy::*;
    let template = matches!(policy, IosTemplate { .. } | Stamp);
    let fix = "rebuild the Mach-O binary for the listed architecture with the matching Apple SDK";
    if bytes.len() < 32 {
        return Err(bad(path, "truncated 64-bit Mach-O header", fix));
    }
    let word = match bytes[..4] {
        [0xcf, 0xfa, 0xed, 0xfe] => u32::from_le_bytes,
        [0xfe, 0xed, 0xfa, 0xcf] if !template => u32::from_be_bytes,
        _ => return Err(bad(path, "not a 64-bit Mach-O binary", fix)),
    };
    let read = |data: &[u8], at: usize| word(data[at..at + 4].try_into().unwrap());
    let cputype = read(bytes, 4);
    if cputype != cpu {
        let detail = format!("Mach-O cputype 0x{cputype:08x} does not match 0x{cpu:08x}");
        return Err(bad(path, detail, fix));
    }
    let mut commands = bytes[32..]
        .get(..read(bytes, 20) as usize)
        .ok_or_else(|| bad(path, "Mach-O load commands exceed file bounds", fix))?;
    let simulator = match policy {
        MacHost => return Ok(()),
        IosArchiveOrBinary | Stamp => false,
        IosObject { simulator } | IosUnsigned { simulator } | IosTemplate { simulator } => {
            simulator
        }
    };
    let object = matches!(policy, IosObject { .. });
    let platform_required = cpu == CPU_TYPE_ARM64 && policy != Stamp;
    if template && read(bytes, 12) != MH_EXECUTE {
        return Err(bad(path, "expected a Mach-O executable", fix));
    }
    if object && read(bytes, 12) != MH_OBJECT {
        return Err(bad(path, "expected a relocatable Mach-O object", fix));
    }
    let rust_device_object = !simulator && object && path == "apple/modules/libExactSession.a";
    let mut found_platform = false;
    for _ in 0..read(bytes, 16) {
        if commands.len() < 8 {
            return Err(bad(path, "truncated Mach-O load command", fix));
        }
        let cmd = read(commands, 0);
        let cmdsize = read(commands, 4) as usize;
        if !(8..=commands.len()).contains(&cmdsize) || (template && !cmdsize.is_multiple_of(8)) {
            return Err(bad(path, "invalid Mach-O load command size", fix));
        }
        let (command, rest) = commands.split_at(cmdsize);
        commands = rest;
        if policy != IosArchiveOrBinary && cmd == LC_CODE_SIGNATURE {
            return Err(bad(
                path,
                "prebuilt iOS host binary carries LC_CODE_SIGNATURE",
                "link prebuilt iOS host binaries unsigned with -no_adhoc_codesign and skip codesign before packing",
            ));
        }
        if template && cmd == LC_SEGMENT_64 {
            // LC_SEGMENT_64 holds 80 bytes per section after its 72-byte header.
            if cmdsize < 72 || read(command, 64).checked_mul(80) != Some((cmdsize - 72) as u32) {
                return Err(bad(path, "invalid Mach-O section table", fix));
            }
            for section in command[72..].chunks_exact(80) {
                if section.starts_with(b"__entitlements\0") || section.starts_with(b"__ents_der\0")
                {
                    let remedy = "link the template without entitlement sections";
                    return Err(bad(path, "embedded host entitlements", remedy));
                }
            }
        }
        if !platform_required {
            continue;
        }
        if cmd == LC_VERSION_MIN_MACOSX {
            return Err(bad(path, "unexpected LC_VERSION_MIN_MACOSX", fix));
        }
        if cmd == LC_VERSION_MIN_IPHONEOS {
            // The Rust device archive includes arm64 objects targeting iOS 10,
            // before LC_BUILD_VERSION. Keep this form out of the executable,
            // the Swift libraries and every simulator input.
            if !rust_device_object
                || found_platform
                || cmdsize != 16
                || !(0x0007_0000..0x000C_0000).contains(&read(command, 8))
            {
                return Err(bad(path, "unexpected LC_VERSION_MIN_IPHONEOS", fix));
            }
            found_platform = true;
        }
        if cmd == LC_BUILD_VERSION {
            if found_platform {
                return Err(bad(path, "multiple Mach-O platform commands", fix));
            }
            if cmdsize < 12 {
                return Err(bad(path, "truncated LC_BUILD_VERSION command", fix));
            }
            let platform = read(command, 8);
            let (expected, remedy) = if simulator {
                (
                    PLATFORM_IOSSIMULATOR,
                    "compile for iphonesimulator (aarch64-apple-ios-sim)",
                )
            } else {
                (PLATFORM_IOS, "compile for iphoneos (aarch64-apple-ios)")
            };
            if platform != expected {
                let detail = format!("LC_BUILD_VERSION platform {platform}, expected {expected}");
                return Err(bad(path, detail, remedy));
            }
            found_platform = true;
        }
    }
    if (template || matches!(policy, IosUnsigned { .. }))
        && (read(bytes, 16) == 0 || !commands.is_empty())
    {
        return Err(bad(path, "invalid Mach-O load command count", fix));
    }
    if platform_required && !found_platform {
        return Err(bad(path, "missing required LC_BUILD_VERSION", fix));
    }
    Ok(())
}
