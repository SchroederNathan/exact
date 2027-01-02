//! The compiler process's current charge on the build machine, without a peak or child processes,
//! and what the machine has left.

#[cfg(target_os = "macos")]
pub const METRIC: &str = "physical footprint";
#[cfg(windows)]
pub const METRIC: &str = "private bytes";
#[cfg(not(any(target_os = "macos", windows)))]
pub const METRIC: &str = "resident memory";

#[cfg(target_os = "macos")]
pub fn bytes() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // The flavor selects this exact record size. Only a successful call initializes it.
    let status = unsafe {
        libc::proc_pid_rusage(
            std::process::id() as i32,
            libc::RUSAGE_INFO_V2,
            usage.as_mut_ptr().cast(),
        )
    };
    (status == 0).then(|| unsafe { usage.assume_init() }.ri_phys_footprint)
}

#[cfg(windows)]
pub fn bytes() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = std::mem::size_of_val(&counters) as u32;
    counters.cb = size;
    // The extended record includes PrivateUsage when its full size is passed.
    let read =
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) };
    (read != 0).then_some(counters.PrivateUsage as u64)
}

#[cfg(target_os = "linux")]
pub fn bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let rss = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    rss.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn bytes() -> Option<u64> {
    None
}

/// The memory that a process can still take without making the machine swap.
#[cfg(target_os = "macos")]
pub fn available() -> Option<u64> {
    let mut pages = std::mem::MaybeUninit::<libc::vm_statistics64>::zeroed();
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // The count is that of this record. Only a successful call initializes it.
    #[allow(deprecated)]
    let status = unsafe {
        libc::host_statistics64(
            libc::mach_host_self(),
            libc::HOST_VM_INFO64,
            pages.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if status != libc::KERN_SUCCESS {
        return None;
    }
    let pages = unsafe { pages.assume_init() };
    // The free pages include those read ahead, which are also pages of files.
    let free = pages.free_count.saturating_sub(pages.speculative_count);
    let free =
        u64::from(free) + u64::from(pages.external_page_count) + u64::from(pages.purgeable_count);
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    Some(free * u64::try_from(size).ok()?)
}

#[cfg(windows)]
pub fn available() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let read = unsafe { GlobalMemoryStatusEx(&mut status) };
    (read != 0).then_some(status.ullAvailPhys)
}

/// A control group, such as that of a container, can hold less than the machine.
#[cfg(target_os = "linux")]
pub fn available() -> Option<u64> {
    use std::path::Path;
    let row = |text: &str, key: &str| -> Option<u64> {
        let rest = text.lines().find_map(|line| line.strip_prefix(key))?;
        rest.split_whitespace().next()?.parse().ok()
    };
    let machine = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut left = row(&machine, "MemAvailable:")?.checked_mul(1024)?;
    let groups = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let own = groups.lines().find_map(|line| line.strip_prefix("0::/"));
    let root = Path::new("/sys/fs/cgroup");
    let own = root.join(own.unwrap_or_default());
    for group in own.ancestors().take_while(|group| group.starts_with(root)) {
        let read = |file| std::fs::read_to_string(group.join(file)).unwrap_or_default();
        // The file holds `max` where nothing limits the group.
        let number = |file| read(file).trim().parse::<u64>().ok();
        if let (Some(most), Some(used)) = (number("memory.max"), number("memory.current")) {
            let files = row(&read("memory.stat"), "inactive_file ").unwrap_or(0);
            left = left.min(most.saturating_sub(used.saturating_sub(files)));
        }
    }
    Some(left)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn available() -> Option<u64> {
    None
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux", windows)))]
#[test]
fn a_running_process_finds_free_memory() {
    let left = available().expect("free memory");
    assert!(left > 1 << 20 && left < 1 << 50, "{left} bytes");
}
