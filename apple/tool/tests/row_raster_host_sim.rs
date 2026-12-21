#![cfg(target_os = "macos")]

//! Automated end-to-end iOS Simulator test for `LLP 1238.000` (`RowRasterHost.swift`,
//! `RowRasterShelf.swift`, `RowRasterPainter.swift`, `SessionView`, and the flat accessibility list):
//! compiles the real Apple Swift session + row-raster sources against an in-memory `Session.h`
//! C fixture and verifies on iOS Simulator:
//! 1. Fail-closed eligibility (`1238.000/fail-closed-eligibility`): static `.box`+`.text` and
//!    pressable-card rows admit; `editable`, `href` side-table, and `gesture` side-table rows
//!    stay on native `RowRecycle` views.
//! 2. Atomic off-main swap + non-interactive static `RasterRowHostView` + per-descendant
//!    accessibility projection & object identity (`1238.000/atomic-handoff-and-a11y`).
//! 3. Synchronous stale-tile native restore before revision acknowledgement when a tiled row
//!    mutates (`1238.000/presentation-epoch-and-stale-restore`).
//! 4. Clean teardown via `SessionView.dispose()`.

use exact_apple_tool::{build::emit_list_links, root, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const STUB_C: &str = include_str!("row_raster/Scene.c");

const HARNESS_SWIFT: &str = include_str!("row_raster/Host.swift");

struct SimulatorLease {
    udid: String,
    booted_by_us: bool,
}

impl Drop for SimulatorLease {
    fn drop(&mut self) {
        if self.booted_by_us {
            let _ = Command::new("xcrun")
                .args(["simctl", "shutdown", &self.udid])
                .output();
        }
    }
}

fn acquire_simulator() -> Option<SimulatorLease> {
    let out = Command::new("xcrun")
        .args(["simctl", "list", "devices", "available", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let devices = json.get("devices")?.as_object()?;
    let mut fallback_iphone: Option<String> = None;
    for (runtime, list) in devices {
        if !runtime.contains("iOS") {
            continue;
        }
        let Some(arr) = list.as_array() else {
            continue;
        };
        for dev in arr {
            if !dev
                .get("isAvailable")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(udid) = dev.get("udid").and_then(|v| v.as_str()) else {
                continue;
            };
            let state = dev.get("state").and_then(|v| v.as_str()).unwrap_or("");
            let name = dev.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if state == "Booted" && name.contains("iPhone") {
                return Some(SimulatorLease {
                    udid: udid.to_owned(),
                    booted_by_us: false,
                });
            }
            if fallback_iphone.is_none() && name.contains("iPhone") {
                fallback_iphone = Some(udid.to_owned());
            }
        }
    }
    let udid = fallback_iphone?;
    let boot = Command::new("xcrun")
        .args(["simctl", "boot", &udid])
        .output()
        .ok()?;
    if !boot.status.success()
        && !String::from_utf8_lossy(&boot.stderr)
            .contains("Unable to boot device in current state: Booted")
    {
        return None;
    }
    let ready = Command::new("xcrun")
        .args(["simctl", "bootstatus", &udid, "-b"])
        .output()
        .ok()?;
    if !ready.status.success() {
        let _ = Command::new("xcrun")
            .args(["simctl", "shutdown", &udid])
            .output();
        return None;
    }
    Some(SimulatorLease {
        udid,
        booted_by_us: true,
    })
}

fn build_simulator_binary(dir: &Path, appearance: bool) -> Result<PathBuf> {
    let scene_swift = dir.join("Scene.swift");
    let links_swift = dir.join("Links.swift");
    let bridge_h = dir.join("Bridge.h");
    let app_swift_copy = dir.join("AppNoMain.swift");
    let stub_c = dir.join("Stub.c");
    let stub_o = dir.join("Stub.o");
    let harness_swift = dir.join("Harness.swift");
    let bin = dir.join(if appearance {
        "styled_rows"
    } else {
        "flat_rows"
    });

    fs::write(&scene_swift, exact_scene::SWIFT).map_err(|e| e.to_string())?;
    fs::write(dir.join("Scene.h"), exact_scene::C_HEADER).map_err(|e| e.to_string())?;
    fs::write(&links_swift, emit_list_links(true, appearance)).map_err(|e| e.to_string())?;
    fs::write(&bridge_h, "#include \"Session.h\"\n#include \"Clock.h\"\n")
        .map_err(|e| e.to_string())?;
    let app_src =
        fs::read_to_string(root().join("apple/swift/App.swift")).map_err(|e| e.to_string())?;
    fs::write(&app_swift_copy, app_src.replacen("@main\n", "", 1)).map_err(|e| e.to_string())?;
    fs::write(&stub_c, STUB_C).map_err(|e| e.to_string())?;
    fs::write(&harness_swift, HARNESS_SWIFT).map_err(|e| e.to_string())?;
    fs::write(dir.join("hello.plan"), b"stub").map_err(|e| e.to_string())?;

    let sdk_out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .map_err(|e| e.to_string())?;
    let sdk = String::from_utf8_lossy(&sdk_out.stdout).trim().to_owned();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64-apple-ios16.0-simulator"
    } else {
        "x86_64-apple-ios16.0-simulator"
    };

    let cc = Command::new("xcrun")
        .args([
            "--sdk",
            "iphonesimulator",
            "clang",
            "-O2",
            "-isysroot",
            &sdk,
            "-target",
            arch,
            "-I",
        ])
        .arg(root().join("apple/include"))
        .arg("-I")
        .arg(dir)
        .args([
            "-c",
            stub_c.to_str().unwrap(),
            "-o",
            stub_o.to_str().unwrap(),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !cc.status.success() {
        return Err(format!("clang failed:\n{}", String::from_utf8_lossy(&cc.stderr)).into());
    }

    let mut sources = vec![
        scene_swift,
        links_swift,
        app_swift_copy,
        root().join("apple/swift/Applier.swift"),
        root().join("apple/swift/ApplierTake.swift"),
        root().join("apple/swift/ApplierApply.swift"),
        root().join("apple/swift/Snapshot.swift"),
        root().join("apple/scene/SceneReads.swift"),
        root().join("apple/swift/Reports.swift"),
        root().join("apple/swift/RowRecycle.swift"),
        root().join("apple/row-raster/RowRasterShelf.swift"),
        root().join("apple/row-raster/RowRasterPainter.swift"),
        root().join("apple/row-raster/RasterRowHostView.swift"),
        root().join("apple/row-raster/RowRasterHost.swift"),
        harness_swift,
    ];

    let mut swiftc = Command::new("xcrun");
    swiftc.args([
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-O",
        "-parse-as-library",
        "-swift-version",
        "5",
        "-sdk",
        &sdk,
        "-target",
        arch,
        "-D",
        "REPORTS",
        "-D",
        "SCROLL",
    ]);
    if appearance {
        sources.push(root().join("apple/swift/Style.swift"));
        swiftc.args(["-D", "APPEARANCE"]);
    }
    let swiftc = swiftc
        .arg("-I")
        .arg(root().join("apple/include"))
        .arg("-I")
        .arg(dir)
        .arg("-import-objc-header")
        .arg(&bridge_h)
        .arg("-module-cache-path")
        .arg(root().join("target/swift-cache"))
        .args(&sources)
        .arg(&stub_o)
        .args(["-o", bin.to_str().unwrap()])
        .output()
        .map_err(|e| e.to_string())?;
    if !swiftc.status.success() {
        return Err(format!(
            "swiftc failed:\n{}",
            String::from_utf8_lossy(&swiftc.stderr)
        )
        .into());
    }
    Ok(bin)
}

#[test]
fn row_raster_host_eligibility_swap_a11y_and_stale_restore_hold_on_simulator() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let flat = build_simulator_binary(tmp.path(), false)?;
    let styled = build_simulator_binary(tmp.path(), true)?;

    let Some(sim) = acquire_simulator() else {
        eprintln!(
            "no available iPhone Simulator runtime; verified iphonesimulator compilation only"
        );
        return Ok(());
    };
    for bin in [flat, styled] {
        let run = Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
            .output()
            .map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&run.stdout);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            run.status.success(),
            "row_raster_host_sim failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(
            stdout.contains("ROW_RASTER_HOST_SIM_TESTS_PASSED"),
            "missing pass sentinel:\n{stdout}"
        );
    }
    Ok(())
}
