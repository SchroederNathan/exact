use super::*;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
#[path = "../jvm/tools.rs"]
mod tools;

#[derive(Clone)]
struct ParityCase {
    name: String,
    deltas: Vec<Vec<u8>>,
    expected_outgoing_visit: u64,
    expected_outgoing_node_id: u32,
    guard_byte: u8,
    expected_incoming_node_ids: Vec<u32>,
}

enum BackOutcome {
    Pop,
    Intercept,
    Disabled,
}

/// Drive a real `Session` to a pushed state, capture every wire `delta_buf`, execute `session.back()`,
/// and derive the exact expected outgoing/incoming target from the engine's real Back transition.
fn capture_parity(
    name: &str,
    source: &str,
    vp: (f32, f32),
    button_sequence: &[&str],
    expected: BackOutcome,
) -> ParityCase {
    let mut session = boot_session_viewport(source, vp.0, vp.1);
    let mut deltas = Vec::new();
    let mut mirror = Mirror::default();
    let d0 = session.take_and_acknowledge_delta().expect("initial delta");
    mirror.apply(&d0);
    deltas.push(d0);

    let mut now = 10u64;
    for test_id in button_sequence {
        let id = mirror
            .by_test_id(test_id)
            .unwrap_or_else(|| panic!("{name}: missing button {test_id}"));
        let gen = mirror.nodes[&id].generation;
        assert!(session.press(mirror.revision, id, gen, now));
        now += 10;
        let delta = session
            .take_and_acknowledge_delta()
            .unwrap_or_else(|| panic!("{name}: missing delta after {test_id}"));
        mirror.apply(&delta);
        deltas.push(delta);
    }

    let before_entries = decode_entr_from_delta(deltas.last().unwrap());
    let before_covered: BTreeSet<u32> = before_entries
        .iter()
        .filter(|e| {
            mirror
                .nodes
                .get(&e.node_id)
                .is_some_and(|n| (n.flags & wire::COVERED) != 0)
        })
        .map(|e| e.node_id)
        .collect();
    let expected_top_visit = session
        .back_top_visit()
        .unwrap_or_else(|| panic!("{name}: expected poppable top visit"));
    let outgoing_row = before_entries
        .iter()
        .find(|e| e.visit == expected_top_visit)
        .unwrap_or_else(|| panic!("{name}: missing top entry for visit {expected_top_visit}"));
    assert!(
        outgoing_row.is_back_top,
        "{name}: ENTR wire row for top visit must carry is_back_top flag"
    );
    assert_eq!(
        before_entries.iter().filter(|e| e.is_back_top).count(),
        1,
        "{name}: exactly one ENTR row may carry is_back_top"
    );

    let guarded = !matches!(expected, BackOutcome::Pop);
    let disabled = matches!(expected, BackOutcome::Disabled);
    assert_eq!(
        outgoing_row.back_guarded, guarded,
        "{name}: ENTR back guard"
    );
    assert_eq!(session.back(now), !disabled, "{name}: Back acceptance");
    let delta = session.take_and_acknowledge_delta();
    assert_eq!(session.last_error(), "", "{name}: session error after Back");
    if disabled {
        assert!(delta.is_none(), "{name}: disabled Back published a change");
    }
    if let Some(after_delta) = delta {
        mirror.apply(&after_delta);
    }
    let after_top = session.back_top_visit();
    if guarded {
        assert_eq!(
            after_top,
            Some(expected_top_visit),
            "{name}: guarded Back popped the visit"
        );
    } else {
        assert_ne!(
            after_top,
            Some(expected_top_visit),
            "{name}: Back did not pop the visit"
        );
    }

    let incoming_ids: Vec<u32> = before_covered
        .into_iter()
        .filter(|id| {
            mirror
                .nodes
                .get(id)
                .is_some_and(|n| n.flags & wire::COVERED == 0)
        })
        .collect();
    let mut wire_incoming_ids: Vec<u32> = before_entries
        .iter()
        .filter(|e| e.is_back_incoming && e.node_id != 0)
        .map(|e| e.node_id)
        .collect();
    wire_incoming_ids.sort_unstable();
    assert_eq!(
        wire_incoming_ids, incoming_ids,
        "{name}: raw ENTR bit 4 (is_back_incoming) must exactly match entries revealed by Event::Back"
    );
    if guarded {
        assert!(
            incoming_ids.is_empty(),
            "{name}: guarded Back revealed a visit"
        );
    }
    ParityCase {
        name: name.to_string(),
        deltas,
        expected_outgoing_visit: outgoing_row.visit,
        expected_outgoing_node_id: outgoing_row.node_id,
        guard_byte: u8::from(outgoing_row.back_guarded),
        expected_incoming_node_ids: incoming_ids,
    }
}

fn parity_fixture(cases: &[ParityCase]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(cases.len() as u32).to_le_bytes());
    for c in cases {
        let nb = c.name.as_bytes();
        out.extend_from_slice(&(nb.len() as u32).to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&(c.deltas.len() as u32).to_le_bytes());
        for d in &c.deltas {
            out.extend_from_slice(&(d.len() as u32).to_le_bytes());
            out.extend_from_slice(d);
        }
        out.extend_from_slice(&c.expected_outgoing_visit.to_le_bytes());
        out.extend_from_slice(&c.expected_outgoing_node_id.to_le_bytes());
        out.push(c.guard_byte);
        out.extend_from_slice(&(c.expected_incoming_node_ids.len() as u32).to_le_bytes());
        for &id in &c.expected_incoming_node_ids {
            out.extend_from_slice(&id.to_le_bytes());
        }
    }
    out
}

fn push_detail(name: &str) -> ParityCase {
    capture_parity(
        name,
        PARITY_GUARDED_AND_MODAL_APP,
        (390.0, 844.0),
        &["open-detail"],
        BackOutcome::Pop,
    )
}

fn write_parity_inputs(dir: &Path, cases: &[ParityCase]) {
    let write =
        |file: &str, bytes: &[u8]| fs::write(dir.join(file), bytes).expect("write parity fixture");
    let valid = parity_fixture(cases);
    write("engine-parity.bin", &valid);
    write("nine-cases.bin", &parity_fixture(&cases[..9]));
    let seed = |file: &str, change: fn(&mut [ParityCase])| {
        let mut altered = cases.to_vec();
        change(&mut altered);
        write(file, &parity_fixture(&altered));
    };
    seed("duplicate-name.bin", |cases| {
        cases[9].name = cases[0].name.clone()
    });
    seed("duplicate-transition.bin", |cases| {
        cases[9] = ParityCase {
            name: cases[9].name.clone(),
            ..cases[0].clone()
        };
    });
    seed("fresh-duplicate.bin", |cases| {
        cases[9] = push_detail(&cases[9].name);
        assert!(
            cases[9].deltas != cases[0].deltas,
            "expected a fresh engine generation"
        );
    });
    seed("mixed-generation.bin", |cases| {
        cases[0].deltas[1] = push_detail("push-detail").deltas.remove(1);
    });
    seed("invalid-guard.bin", |cases| cases[2].guard_byte = 2);
    seed("empty-name.bin", |cases| cases[0].name.clear());

    let mut malformed = valid.clone();
    let name = 2 * size_of::<u32>();
    malformed[name] = 0xff;
    write("malformed-name.bin", &malformed);

    let delta_count = name + cases[0].name.len();
    let incoming = &cases.last().unwrap().expected_incoming_node_ids;
    let incoming_count = valid.len() - (incoming.len() + 1) * size_of::<u32>();
    let too_many = (valid.len() as u32 + 1).to_le_bytes();
    for (file, offset) in [
        ("name-length.bin", size_of::<u32>()),
        ("delta-count.bin", delta_count),
        ("delta-length.bin", delta_count + size_of::<u32>()),
        ("incoming-count.bin", incoming_count),
    ] {
        let mut bytes = valid.clone();
        bytes[offset..offset + too_many.len()].copy_from_slice(&too_many);
        write(file, &bytes);
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_a_single_ignored_jvm_filter_can_report_unavailable() {
    let isolated = |args: &str| tools::isolated(args.split_whitespace().map(str::to_owned));
    assert!(isolated(
        "--ignored --exact probe --test-threads 1 --skip other"
    ));
    assert!(isolated("--ignored --exact --format=pretty -- probe"));
    assert!(!isolated("--ignored --exact --test-threads 1"));
    assert!(!isolated("--ignored --exact --skip probe"));
    assert!(!isolated("--ignored --exact probe -- other"));
    assert!(!isolated("--ignored -- probe --exact"));
    assert!(!isolated("--include-ignored --exact probe"));
}

#[test]
#[ignore = "compiles stub, dialog-only, routed-without-dialogs, and full Android hybrid Kotlin graphs against Android SDK and executes PredictiveBackTest with real-engine P11 wire parity on JVM"]
fn android_predictive_back_jvm_compile_and_regressions() {
    assert!(
        cfg!(all(exact_native, exact_dialogs, exact_back_fence)),
        "run with RUSTFLAGS='--cfg exact_native --cfg exact_dialogs --cfg exact_back_fence' so CoreEngine back-guard and fence enforcement are compiled"
    );
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let jdk = tools::Jdk::resolve();
    let android_jar = tools::android_jar(36, true);
    let (kotlinc, kotlin_stdlib) = tools::kotlin();
    let stage = TempDir::new("exact-pb-jvm");

    // Generate real engine wire parity cases (P11/P12) comparing Kotlin's resolveStackTarget
    // against live exact-core-engine deltas and actual Event::Back outcomes.
    let p = (390.0, 844.0);
    let parity_cases = vec![
        push_detail("push-detail"),
        capture_parity(
            "push-3-deep",
            GUARDED_LOWER_STACK_APP,
            p,
            &["open-detail", "open-extra"],
            BackOutcome::Pop,
        ),
        capture_parity(
            "guarded-top",
            PARITY_GUARDED_AND_MODAL_APP,
            p,
            &["open-guarded"],
            BackOutcome::Intercept,
        ),
        capture_parity(
            "outlet-guarded-top",
            PARITY_GUARDED_AND_MODAL_APP,
            p,
            &["open-outlet-guarded"],
            BackOutcome::Intercept,
        ),
        capture_parity(
            "disabled-guard-top",
            PARITY_GUARDED_AND_MODAL_APP,
            p,
            &["open-disabled-guard"],
            BackOutcome::Disabled,
        ),
        capture_parity(
            "modal-over-home",
            PARITY_GUARDED_AND_MODAL_APP,
            p,
            &["open-modal"],
            BackOutcome::Pop,
        ),
        capture_parity(
            "modal-over-detail",
            PARITY_GUARDED_AND_MODAL_APP,
            p,
            &["open-detail", "open-modal-from-detail"],
            BackOutcome::Pop,
        ),
        capture_parity(
            "nested-modal",
            PARITY_GUARDED_AND_MODAL_APP,
            p,
            &["open-modal", "open-nested-modal"],
            BackOutcome::Pop,
        ),
        capture_parity(
            "tabbed-push-with-inactive-tab",
            PARITY_TABBED_APP,
            p,
            &["open-item", "tab-settings", "open-sub", "tab-inbox"],
            BackOutcome::Pop,
        ),
        capture_parity(
            "wide-split-col1-push",
            PARITY_WIDE_SPLIT_APP,
            (840.0, 600.0),
            &["open-first", "open-next-7"],
            BackOutcome::Pop,
        ),
    ];
    write_parity_inputs(stage.path(), &parity_cases);

    let script = r#"
set -euo pipefail
hybrid_root="$1"
stage="$2"
parity_file="$3"
android_jar="$4"
kotlinc="$5"
kotlin_stdlib="$6"
kotlin_compiler_jar=""
if [ ! -x "$kotlinc" ] && [ -d "$HOME/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin/kotlin-compiler-embeddable" ]; then
    kotlin_compiler_jar=$(ls -1 "$HOME"/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin/kotlin-compiler-embeddable/*/*/kotlin-compiler-embeddable-*.jar 2>/dev/null | sort -V | tail -1 || true)
fi
if [ ! -f "$kotlin_stdlib" ] && [ -d "$HOME/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin/kotlin-stdlib" ]; then
    kotlin_stdlib=$(ls -1 "$HOME"/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin/kotlin-stdlib/*/*/kotlin-stdlib-*.jar 2>/dev/null | grep -v -- "-sources\|-javadoc" | sort -V | tail -1 || true)
fi
if [ ! -f "$kotlin_stdlib" ] || { [ ! -x "$kotlinc" ] && [ -z "$kotlin_compiler_jar" ]; }; then
    echo "Kotlin compiler or standard library missing from the host and Gradle cache" >&2
    exit 77
fi

run_kotlinc() {
    local out_dir="$1"
    shift
    local cp="$android_jar:$kotlin_stdlib:$out_dir"
    if [ -n "$kotlin_compiler_jar" ]; then
        local gradle_cache="$HOME/.gradle/caches/modules-2/files-2.1"
        local compiler_cp="$kotlin_compiler_jar:$kotlin_stdlib"
        for extra in \
            "$gradle_cache"/org.jetbrains.kotlinx/kotlinx-coroutines-core-jvm/*/*/kotlinx-coroutines-core-jvm-*.jar \
            "$gradle_cache"/org.jetbrains.kotlin/kotlin-script-runtime/*/*/kotlin-script-runtime-*.jar \
            "$gradle_cache"/org.jetbrains.kotlin/kotlin-reflect/*/*/kotlin-reflect-*.jar \
            "$gradle_cache"/org.jetbrains/annotations/*/*/annotations-*.jar; do
            [ -f "$extra" ] || continue
            case "$extra" in *-sources.jar|*-javadoc.jar) continue ;; esac
            compiler_cp="$compiler_cp:$extra"
        done
        java -cp "$compiler_cp" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
            -jvm-target 17 -no-stdlib -no-reflect -classpath "$cp" -d "$out_dir" "$@"
    else
        "$kotlinc" -jvm-target 17 -no-stdlib -no-reflect -classpath "$cp" -d "$out_dir" "$@"
    fi
}

java_dir="$hybrid_root/app/src/main/java/exact/android"

# 1. Compile zero-cost stub Kotlin graph (matching apps/hello --core).
mkdir -p "$stage/stub-classes"
stub_sources=()
for f in "$java_dir"/*.kt; do
    base=$(basename "$f")
    [ "$base" = "Tier2Shaper.kt" ] && continue
    stub_sources+=("$f")
done
run_kotlinc "$stage/stub-classes" "${stub_sources[@]}"

# 2. Compile dialog-only Kotlin graph (matching apps/apple-alerts and defect_dropped_back_or_dismissal_focus):
#    real dialogs/ExactDialogHost.kt + ExactPredictiveBackStub.kt (zero route predictive-back code).
mkdir -p "$stage/dialog-only-classes"
dialog_only_sources=()
for f in "$java_dir"/*.kt; do
    base=$(basename "$f")
    case "$base" in
        Tier2Shaper.kt|ExactDialogHostStub.kt) continue ;;
    esac
    dialog_only_sources+=("$f")
done
dialog_only_sources+=("$java_dir/dialogs/ExactDialogHost.kt" "$java_dir/dialogs/SheetPredictiveBackState.kt")
run_kotlinc "$stage/dialog-only-classes" "${dialog_only_sources[@]}"

# 2b. Compile routed-without-dialogs Kotlin graph (matching apps/notes --core):
#     real predictiveback/*.kt + ExactDialogHostStub.kt (zero dialog host code).
mkdir -p "$stage/routed-only-classes"
routed_only_sources=()
for f in "$java_dir"/*.kt; do
    base=$(basename "$f")
    case "$base" in
        Tier2Shaper.kt|ExactPredictiveBackStub.kt) continue ;;
    esac
    routed_only_sources+=("$f")
done
for f in "$java_dir/predictiveback/"*.kt; do
    routed_only_sources+=("$f")
done
run_kotlinc "$stage/routed-only-classes" "${routed_only_sources[@]}"

# 3. Compile full Kotlin graph (all opt-in hosts except world) + PredictiveBackTest.kt.
mkdir -p "$stage/full-classes"
full_sources=()
for f in "$java_dir"/*.kt; do
    base=$(basename "$f")
    case "$base" in
        ExactSymbolStub.kt|ImageStoreStub.kt|Tier2HostStub.kt|DeadlineWakeStub.kt|ExactVideoHostStub.kt|ExactFontRegistryStub.kt|ExactDialogHostStub.kt|ExactPredictiveBackStub.kt)
            continue
            ;;
    esac
    full_sources+=("$f")
done
full_sources+=(
    "$java_dir/clock/DeadlineWake.kt"
    "$java_dir/video/ExactVideoHost.kt"
    "$java_dir/dialogs/ExactDialogHost.kt"
    "$java_dir/dialogs/SheetPredictiveBackState.kt"
    "$java_dir/fonts/ExactFontRegistry.kt"
    "$java_dir/symbols/ExactSymbolRenderer.kt"
)
for f in "$java_dir/predictiveback/"*.kt "$java_dir/images/"*.kt "$java_dir/tier2/"*.kt; do
    full_sources+=("$f")
done
full_sources+=("$hybrid_root/tests/jvm/PredictiveBackTest.kt")
run_kotlinc "$stage/full-classes" "${full_sources[@]}"

# 4. Compile JVM graphics stubs and execute PredictiveBackTest with real engine wire parity cases.
mkdir -p "$stage/jvm-stubs"
stub_java=()
while IFS= read -r jf; do
    stub_java+=("$jf")
done < <(find "$hybrid_root/tests/jvm/stubs" -name '*.java' | sort)
if [ "${#stub_java[@]}" -gt 0 ]; then
    javac -source 17 -target 17 -cp "$android_jar" -d "$stage/jvm-stubs" "${stub_java[@]}"
fi
classpath="$stage/full-classes:$stage/jvm-stubs:$kotlin_stdlib:$android_jar"
expect_parity_refusal() {
    local reason="$1"
    shift
    local status=0
    java -cp "$classpath" exact.android.PredictiveBackTest "$@" >"$stage/refusal.log" 2>&1 || status=$?
    if [ "$status" -ne 1 ] || ! grep -Fxq "Exception in thread \"main\" java.lang.$reason" "$stage/refusal.log"; then
        echo "PredictiveBackTest $* exited with $status, expected $reason" >&2
        cat "$stage/refusal.log" >&2
        exit 1
    fi
}
expect_parity_refusal "IllegalArgumentException: Expected one engine parity file"
expect_parity_refusal "IllegalArgumentException: Expected one engine parity file" "$parity_file" "$parity_file"
expect_parity_refusal "AssertionError: real-engine parity cases: expected <10>, got <9>" "$stage/nine-cases.bin"
expect_parity_refusal "AssertionError: distinct real-engine parity cases: expected <10>, got <9>" "$stage/duplicate-name.bin"
expect_parity_refusal "AssertionError: repeated engine transition for wide-split-col1-push" "$stage/duplicate-transition.bin"
expect_parity_refusal "AssertionError: repeated engine transition for wide-split-col1-push" "$stage/fresh-duplicate.bin"
expect_parity_refusal "AssertionError: engine generation changed during push-detail" "$stage/mixed-generation.bin"
expect_parity_refusal "AssertionError: invalid engine case name" "$stage/malformed-name.bin"
expect_parity_refusal "AssertionError: empty engine case name" "$stage/empty-name.bin"
expect_parity_refusal "AssertionError: invalid engine name length" "$stage/name-length.bin"
expect_parity_refusal "AssertionError: invalid engine delta count" "$stage/delta-count.bin"
expect_parity_refusal "AssertionError: invalid engine delta length" "$stage/delta-length.bin"
expect_parity_refusal "AssertionError: invalid engine incoming count" "$stage/incoming-count.bin"
expect_parity_refusal "AssertionError: invalid engine guard byte for guarded-top" "$stage/invalid-guard.bin"
cat "$parity_file" "$parity_file" >"$stage/trailing.bin"
expect_parity_refusal "AssertionError: trailing bytes after the engine parity cases" "$stage/trailing.bin"
java -cp "$classpath" exact.android.PredictiveBackTest "$parity_file"
"#;

    let out = jdk
        .command("bash")
        .args(["-c", script, "pb-jvm"])
        .arg(&root)
        .arg(stage.path())
        .arg(stage.path().join("engine-parity.bin"))
        .arg(android_jar)
        .arg(kotlinc.unwrap_or_default())
        .arg(kotlin_stdlib.unwrap_or_default())
        .output()
        .expect("invoke bash for PredictiveBackTest");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if out.status.code() == Some(77)
        && stderr.trim()
            == "Kotlin compiler or standard library missing from the host and Gradle cache"
    {
        drop(stage);
        tools::unavailable(stderr.trim());
    }
    assert!(
        out.status.success(),
        "PredictiveBackTest compile/run failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout
            .lines()
            .any(|line| line == "PredictiveBackTest: all 9 suites passed"),
        "missing pass banner in stdout:\n{stdout}\nstderr:\n{stderr}"
    );
}
