//! Release measurements comparing Exact's compiled app-code timers and secrets against direct
//! platform calls (`kqueue NOTE_CRITICAL` and `SecItemCopyMatching`) on macOS (LLP 1279 step 5).
//! Run with `cargo run --release -p exact-library-session --example bench_services --features timers,secrets`.
//! The secret measurement writes a temporary item to the login keychain.

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("These measurements require macOS.");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() {
    macos::bench_timer_lateness_vs_direct_kqueue();
    macos::bench_secret_read_vs_direct_sec_item();
}

#[cfg(target_os = "macos")]
#[path = "bench_services/macos.rs"]
mod macos;
