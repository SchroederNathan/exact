//! macOS bundle storage and generated plan readers (LLP 1252 D1).
use sha2::{Digest, Sha256};

pub(crate) const READER: &str = include_str!("../swift/BundlePlan.swift");

/// Reusable hosts and hosts that can receive updates accept both formats.
pub(crate) fn reader(framed: bool) -> &'static str {
    if framed {
        return READER;
    }
    r#"
func loadBundledPlan(_ data: NSData) -> NSData? { data }
func withDecodedPlanBytes<T>(_ data: Data, _ body: (UnsafeBufferPointer<UInt8>) -> T?) -> T? {
  data.withUnsafeBytes { body($0.bindMemory(to: UInt8.self)) }
}
"#
}

pub(crate) const MAGIC: &[u8; 8] = b"EXACTZ1\0";

/// Return the stored plan.bin bytes and the digest of the original input.
/// Origin products ship their envelope instead of plan.bin.
pub(crate) fn encode(plan: &exact_plan::Plan, envelope: Option<&[u8]>) -> (Vec<u8>, String) {
    if let Some(bytes) = envelope {
        return (Vec::new(), format!("{:x}", Sha256::digest(bytes)));
    }
    let bytes = plan.encode();
    let digest = format!("{:x}", Sha256::digest(&bytes));
    #[cfg(target_os = "macos")]
    let bytes = compress(bytes);
    (bytes, digest)
}

#[cfg(target_os = "macos")]
const COMPRESSION_LZFSE: u32 = 0x801;
#[cfg(target_os = "macos")]
const MAX_PLAN: usize = 512 * 1024 * 1024;

#[cfg(target_os = "macos")]
pub(crate) fn compress(plan: Vec<u8>) -> Vec<u8> {
    #[link(name = "compression")]
    unsafe extern "C" {
        fn compression_encode_buffer(
            dst: *mut u8,
            cap: usize,
            src: *const u8,
            len: usize,
            scratch: *mut std::ffi::c_void,
            alg: u32,
        ) -> usize;
    }
    // Reserve two arm64 pages for the reader and signed metadata (LLP 1252 D1).
    const SAVINGS: usize = 32 * 1024;
    if plan.len() <= SAVINGS + 16 || plan.len() > MAX_PLAN {
        return plan;
    }
    // The encoder returns zero if the entire payload cannot fit.
    let mut frame = vec![0; plan.len() - SAVINGS];
    frame[..8].copy_from_slice(MAGIC);
    frame[8..16].copy_from_slice(&(plan.len() as u64).to_le_bytes());
    // SAFETY: Source and destination are disjoint and valid for the specified lengths.
    let n = unsafe {
        compression_encode_buffer(
            frame[16..].as_mut_ptr(),
            frame.len() - 16,
            plan.as_ptr(),
            plan.len(),
            std::ptr::null_mut(),
            COMPRESSION_LZFSE,
        )
    };
    if n == 0 {
        return plan;
    }
    frame.truncate(16 + n);
    frame
}

/// The signer's counterpart of withDecodedPlanBytes, including the extra
/// byte that distinguishes a complete frame from a truncated decode.
pub(crate) fn decode(bytes: &[u8]) -> Result<exact_plan::Plan, String> {
    #[cfg(target_os = "macos")]
    let decoded;
    #[cfg(target_os = "macos")]
    let bytes = if let Some(frame) = bytes.strip_prefix(MAGIC) {
        #[link(name = "compression")]
        unsafe extern "C" {
            fn compression_decode_buffer(
                dst: *mut u8,
                cap: usize,
                src: *const u8,
                len: usize,
                scratch: *mut std::ffi::c_void,
                alg: u32,
            ) -> usize;
        }
        let (size, data) = frame
            .split_at_checked(8)
            .ok_or("Incomplete Mac plan frame")?;
        let length = u64::from_le_bytes(size.try_into().unwrap());
        if !(1..=MAX_PLAN as u64).contains(&length) {
            return Err("Invalid Mac plan frame length".into());
        }
        let mut buffer = vec![0; length as usize + 1];
        // SAFETY: Both slices live through this call and cannot overlap.
        let count = unsafe {
            compression_decode_buffer(
                buffer.as_mut_ptr(),
                buffer.len(),
                data.as_ptr(),
                data.len(),
                std::ptr::null_mut(),
                COMPRESSION_LZFSE,
            )
        };
        if count != length as usize {
            return Err("Cannot decompress Mac plan".into());
        }
        decoded = buffer;
        &decoded[..count]
    } else {
        bytes
    };
    exact_plan::Plan::decode(bytes).map_err(|e| format!("Cannot decode Mac plan: {e}"))
}
