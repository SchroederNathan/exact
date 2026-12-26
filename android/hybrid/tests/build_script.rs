//! Runs shell functions of `build.sh` with stand-in tools and files. Together the tests whose names
//! contain `packaged` exceed the 3.5 s measurement limit of a blocking unit, so they run hourly.

#[cfg(unix)]
#[test]
fn packaged_native_library_must_match_the_link_recipe() {
    let script = include_str!("../build.sh");
    let start = script.find("android_recipe() {").unwrap();
    let end = script[start..].find("\nout_apk=").unwrap();
    let helper = &script[start..start + end];
    let probe = format!(
        r#"set -eu
{helper}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
printf api > "$stage/jni.map"
printf original > "$stage/core-links.rs"
printf library > "$stage/libexact_android.so"
profile=host-dev
api_level=29
rustflags="--cfg exact_native"
cargo_feature_flags=app-modules
links="$stage/core-links.rs"
rec() {{ android_recipe "$stage/libexact_android.so"; }}
expected=$(rec)
test -n "$expected"
test "$expected" = "$(rec)"
test "$expected" != "$(profile=release rec)"
test "$expected" != "$(api_level=30 rec)"
test "$expected" != "$(rustflags=other rec)"
test "$expected" != "$(cargo_feature_flags=other rec)"
portable=$(links="" rec)
test "$portable" != "$expected"
printf other > "$stage/core-links.rs"
test "$portable" = "$(links="" rec)"
test "$portable" != "$(links="" rustflags=other rec)"
printf original > "$stage/core-links.rs"
mkdir -p "$stage/hosts/$expected" "$stage/hosts/other"
cp "$stage/libexact_android.so" "$stage/hosts/$expected/"
printf unrelated > "$stage/hosts/other/libexact_android.so"
select_android_library "$stage/hosts" "$stage/selected"
cmp "$stage/selected" "$stage/libexact_android.so"
if profile=release select_android_library "$stage/hosts" "$stage/wrong"; then exit 1; fi
printf changed > "$stage/hosts/$expected/libexact_android.so"
if select_android_library "$stage/hosts" "$stage/wrong"; then exit 1; fi
for file in jni.map core-links.rs libexact_android.so; do
    cp "$stage/$file" "$stage/save"
    printf changed > "$stage/$file"
    test "$expected" != "$(rec)"
    mv "$stage/save" "$stage/$file"
done
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .status()
        .unwrap()
        .success());
}

#[test]
fn apk_contract_build_selects_android_package_admission() {
    let script = include_str!("../build.sh").replace("\\\n", " ");
    let command = script
        .lines()
        .find_map(|line| line.split_once("host_tool contract"))
        .unwrap()
        .1;
    let args: Vec<_> = command.split_whitespace().collect();
    assert_eq!(args.first(), Some(&"build"));
    assert!(args.windows(2).any(|pair| pair == ["--target", "android"]));
}

#[cfg(unix)]
#[test]
fn document_activity_selection_follows_the_staged_manifest() {
    let script = include_str!("../build.sh");
    let (_, cases) = script.split_once("case \"$base\" in").unwrap();
    let (cases, _) = cases.split_once("esac").unwrap();
    let stage = std::env::temp_dir().join(format!("exact-document-{}", std::process::id()));
    let probe = format!(
        r#"host_dir=host
base=ExactDocumentActivityStub.kt
f="$host_dir/$base"
case "$base" in{cases}esac
printf '%s' "$f""#
    );
    let select = || {
        let out = std::process::Command::new("/bin/sh")
            .args(["-eu", "-c", &probe])
            .env("nv_stage", &stage)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    std::fs::create_dir(&stage).unwrap();
    std::fs::create_dir(stage.join("src")).unwrap();
    let plain = select();
    std::fs::write(stage.join("src/document-activity"), "").unwrap();
    let document = select();
    std::fs::remove_dir_all(stage).unwrap();
    assert_eq!(plain, "host/ExactDocumentActivityStub.kt");
    assert_eq!(document, "host/window/ExactDocumentActivity.kt");
}

#[cfg(unix)]
#[test]
fn a_hover_look_selects_its_own_link_tool_and_builds_it_with_the_look() {
    let script = include_str!("../build.sh");
    let start = script
        .find("link_cfg=\"--cfg exact_android_canvas")
        .unwrap();
    let end = start + script[start..].find("\nlink_dir=").unwrap();
    let select = &script[start..end];
    let run = |look: u8| {
        // An unset name is empty, as an option that no plan asked for.
        let probe = format!("has_hover_look={look}\n{select}\necho \"$link_cfg:$selection\"");
        let out = std::process::Command::new("/bin/sh")
            .args(["-ec", &probe])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let [plain, look] = [0, 1].map(run);
    let [(plain_cfg, plain_dir), (look_cfg, look_dir)] =
        [&plain, &look].map(|line| line.split_once(':').unwrap());
    assert_eq!(look_cfg, format!("{plain_cfg} --cfg exact_hover_look"));
    assert_ne!(look_dir, plain_dir);
}

#[cfg(unix)]
#[test]
fn a_selection_builds_a_small_link_tool_unless_a_kit_ships_it() {
    let script = include_str!("../build.sh");
    let start = script
        .find("        export CARGO_TARGET_DIR=\"$link_dir\"")
        .unwrap();
    let end = start + script[start..].find("\n    )").unwrap();
    let build = &script[start..end];
    let run = |kit: &str| {
        let probe = format!(
            "link_dir=dir link_cfg=cfg stage=s link_extra_flags= export_kit={kit}
compile_tools() {{ echo \"$CARGO_INCREMENTAL ${{CARGO_PROFILE_HOST_DEV_OPT_LEVEL-profile}}\"; }}
host_tool() {{ :; }}
{build}"
        );
        let out = std::process::Command::new("/bin/sh")
            .args(["-euc", &probe])
            .env_remove("CARGO_INCREMENTAL")
            .env_remove("CARGO_PROFILE_HOST_DEV_OPT_LEVEL")
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(run(""), "0 0\n");
    assert_eq!(run("kit"), "0 profile\n");
}

#[cfg(unix)]
#[test]
fn a_build_that_compiles_the_host_again_says_why() {
    let script = include_str!("../build.sh");
    let from = script.find("# Cargo compiles the host again").unwrap();
    let to = from + script[from..].find("\nif [ \"$installed\" = 1 ]").unwrap();
    let block = &script[from..to];
    let done = script.lines().find(|l| l.contains(": > \"$compiled\""));
    let done = done.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let build_as = |hosts: &str, flags: &str, links: &str| {
        std::fs::write(dir.path().join("links.rs"), links).unwrap();
        let probe = format!(
            "set -eu; exec 3>&1; storage=$PWD stage=$PWD/stage links=links.rs installed=0 {hosts} \
             profile=host-dev cargo_feature_flags= rustflags='{flags}'; mkdir -p stage\n\
             {block}\n{done}\ncp \"$links\" core-links.rs"
        );
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let build =
        |flags: &str, links: &str| build_as("all_features=0 dev_host=0 has_tier2=1", flags, links);
    let first = build("--cfg exact_native", "a");
    assert!(first.contains("takes a few minutes") && !first.contains("last one"));
    let feature = build("--cfg exact_native --cfg exact_motion", "a");
    assert!(
        feature.ends_with("only the last one has: motion\n"),
        "{feature}"
    );
    assert_eq!(build("--cfg exact_native --cfg exact_motion", "a"), "");
    let links = build("--cfg exact_native --cfg exact_motion", "b");
    assert!(
        links.starts_with("Compiling part of the Android host again"),
        "{links}"
    );
    let own = "needs a host of its own";
    let shaped = build_as(
        "all_features=1 dev_host=0 has_tier2=1",
        "--cfg exact_shaped",
        "b",
    );
    assert!(shaped.contains(own) && !build("--cfg exact_plain", "b").contains(own));
    let shared = build_as(
        "all_features=1 dev_host=1 has_tier2=0",
        "--cfg exact_every",
        "b",
    );
    assert!(shared.contains("for development") && !shared.contains(own));
}

#[cfg(unix)]
#[test]
fn hybrid_link_keeps_the_version_script_path_in_one_argument() {
    let script = include_str!("../build.sh");
    let helper = &script[script.find("run_locked_cdylib_build() {").unwrap()..];
    let helper = &helper[..helper.find("\n}").unwrap() + 2];
    let play = &script[..script.find("\nrun_locked_cdylib_build()").unwrap()];
    let play = &play[play.rfind("\nif [ -n \"$play_input\" ]").unwrap()..];
    let flags = &script[script
        .find("rustflags=\"--cfg exact_android_canvas")
        .unwrap()..script.find("\nlink_extra_flags=").unwrap()];
    let cfgs = script.find("world_cfgs=").unwrap();
    let cfgs = &script[cfgs..cfgs + script[cfgs..].find('\n').unwrap()];
    let builds = script
        .split("\n    (\n")
        .filter_map(|block| block.split_once("\n    )"))
        .filter(|(block, _)| block.contains("run_locked_cdylib_build "))
        .map(|(block, _)| block.replace("cargo build ", "python3 probe.py "))
        .collect::<Vec<_>>();
    assert_eq!(builds.len(), 3);
    let probe = format!(
        r#"set -e
{helper}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cd -P "$stage"
stage=$PWD
root="$stage/Project SDK, copy"
storage="$root/target/android"
mkdir -p "$storage" unstripped
echo world_multi_touch=1 > world-table.meta
{cfgs}
has_native_views=0
has_local_calls=0
has_app_http=0
{flags}
set -u
android_lock="$storage/android.lock"
world_lock="$storage/world.lock"
pkg=test
clang=clang
ar_bin=ar
links=""
cat >probe.py <<'PY'
import json, os, sys
from pathlib import Path
encoded = os.environ.get("CARGO_ENCODED_RUSTFLAGS")
flags = encoded.split("\x1f") if encoded is not None else os.environ["RUSTFLAGS"].split()
play = bool(os.environ["play_input"])
if ("link-arg=-Wl,--build-id=sha1" in flags) != play or (
        os.environ.get("CARGO_PROFILE_RELEASE_DEBUG") == "line-tables-only") != play:
    sys.exit("Play needs build IDs and debug lines in both native libraries")
maps = [f for f in flags if "--version-script" in f]
if "--profile" in sys.argv:
    path = Path.cwd() / "Project SDK, copy/target/android/jni.map"
    arg = f"link-arg=--version-script={{path}}"
    if maps != [arg] or flags[-4:] != ["-C", "link-arg=-Xlinker", "-C", arg]:
        sys.exit(f"incorrect JNI map arguments: {{maps!r}}")
    web = sys.argv[sys.argv.index("--profile")+1] == "web"
    if (("panic=immediate-abort" in flags) != web or ("-Zunstable-options" in flags) != web
            or "exact_native" not in flags):
        sys.exit(f"incorrect Android flags: {{flags!r}}")
elif maps or "exact_baked_shaders" not in flags or "link-arg=-Wl,-z,max-page-size=16384" not in flags:
    sys.exit(f"incorrect surface flags: {{flags!r}}")
elif [f for f in flags if f.startswith("exact_game")] != ["exact_game_two_contacts", "exact_game_multi_touch"]:
    sys.exit(f"incorrect multi-touch flags: {{flags!r}}")
Path("library.so").touch()
print(json.dumps(dict(reason="compiler-artifact", target=dict(crate_types=["cdylib"]), filenames=["library.so"])))
PY
export play_input=""
profile=web
({})
export CARGO_ENCODED_RUSTFLAGS="--cfg=inherited"
profile=release
play_input="$stage/play"
use_core=1
allow_cleartext=0
origin_set=0
world_game=plant-life
{play}
({})
({})
"#,
        builds[0], builds[1], builds[2]
    );
    let out = std::process::Command::new("/bin/sh")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .args(["-c", &probe])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn app_modules_compile_each_route_once_and_name_only_jars_that_exist() {
    let script = include_str!("../build.sh");
    let part = |from: &str, to: &str| {
        let part = &script[script.find(from).expect(from)..];
        &part[..part.find(to).expect(to) + to.len()]
    };
    let host = part(
        "if [ -f \"$nv_stage/src/ExactProtocol.kt\" ]; then\n    if",
        "\nfi\n",
    );
    let modules = part(
        "    if [ \"$has_native_views$has_local_calls$has_frame_tabs\" != \"000\" ]; then",
        "\n    fi\n",
    );
    let probe = format!(
        r#"set -eu
root=/checkout
android_jar=android.jar
kotlin_stdlib=stdlib.jar
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
nv_stage="$stage/nv"
mkdir -p "$nv_stage/src"
touch "$nv_stage/src/ExactProtocol.kt" "$nv_stage/src/release.kt"
compile_kotlin() {{ printf '%s\n' "$@" >> "$stage/compiled"; }}
for used in 000 001 010 011 100 101 110 111; do
    has_native_views=${{used%??}}
    has_local_calls=${{used#?}}
    has_local_calls=${{has_local_calls%?}}
    has_frame_tabs=${{used#??}}
    : > "$stage/compiled"
    set --
{host}
    printf '%s\n' "$@" >> "$stage/compiled"
{modules}
    if [ "$(grep -cxF "$nv_stage/src/ExactProtocol.kt" "$stage/compiled")" != 1 ] ||
        grep -q exact-native-api.jar "$stage/compiled"; then
        echo "views, calls, tabs $used:" >&2
        cat "$stage/compiled" >&2
        exit 1
    fi
done
"#
    );
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn hybrid_build_script_handles_relative_out_paths_and_isolates_rustflags() {
    use std::process::Command;

    let script = include_str!("../build.sh");
    let block = |start| {
        script[script.find(start).unwrap()..]
            .split_once("\n\n")
            .unwrap()
            .0
    };
    let prepare = block("out_dir=$storage");
    let stage = block("out_dir=$(CDPATH");
    let (_, publish) = include_str!("../package-apk.sh")
        .rsplit_once("host_tool exact-android-tool \"$@\"\n")
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("exact-hybrid-out-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let spaced = tmp.join("work dir");
    std::fs::create_dir_all(&spaced).unwrap();
    let expected = spaced.canonicalize().unwrap().join("rel/sub/app.apk");
    let probe = format!(
        r#"set -eu
root={tmp:?}
storage="$root/target/android"
export_kit=""
ln -s . alias
out_apk=alias/rel/sub/app.apk
{prepare}
{stage}
printf x > "$stage/classes/A.class"
(cd "$stage/classes" && zip -q -r "$stage/app-classes.jar" .)
test -f "$stage/app-classes.jar"
host_dex() {{ touch "$stage/attempted"; return 1; }}
touch "$stage/dex-key" "$stage/dex/classes.dex" "$stage/lib/arm64-v8a/libexact_android.so"
printf verified > "$stage/signed.apk"
{publish}
test -f "$stage/attempted"
test "$(cat "$out_apk")" = verified
printf '%s' "$out_apk"
"#
    );
    let out = Command::new("/bin/sh")
        .arg("-c")
        .arg(&probe)
        .current_dir(&spaced)
        .output()
        .expect("run /bin/sh relative --out check");
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(
        out.status.success(),
        "a failed cache write must still publish to the relative output path: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.lines().last(), expected.to_str());

    // Verify every run_locked_cdylib_build block in build.sh runs in a subshell so exported
    // Android RUSTFLAGS do not leak into subsequent host cargo invocations under POSIX /bin/sh.
    let lines: Vec<&str> = script.lines().collect();
    let mut blocks = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("run_locked_cdylib_build ") {
            blocks += 1;
            let open = (0..idx)
                .rev()
                .find(|&i| lines[i].trim() == "(")
                .expect("run_locked_cdylib_build must sit inside a (...) subshell");
            let close = (idx + 1..lines.len())
                .find(|&i| lines[i].trim() == ")")
                .expect("subshell around run_locked_cdylib_build must close");
            let body: String = lines[open..=close]
                .iter()
                .map(|l| {
                    if l.trim().starts_with("run_locked_cdylib_build ") {
                        "        run_locked_cdylib_build"
                    } else if l.trim().starts_with("cargo build")
                        || l.trim().starts_with("--")
                        || l.trim().starts_with("-p ")
                        || l.trim().starts_with("-Z ")
                    {
                        ""
                    } else {
                        *l
                    }
                })
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let exports = |body: &str| {
                let probe = format!(
                    "set -eu\nroot=/tmp\npkg=org.exact.app\nclang=fake-clang\nar_bin=fake-ar\nrustflags='-C link-arg=-Wl,--gc-sections'\nworld_cfgs=\nrun_locked_cdylib_build() {{ :; }}\n{body}\nprintf '%s' \"${{RUSTFLAGS:-}}\"\n"
                );
                let out = Command::new("/bin/sh")
                    .env_remove("RUSTFLAGS")
                    .arg("-c")
                    .arg(probe)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                out.stdout
            };
            assert!(
                exports(&body).is_empty(),
                "Android RUSTFLAGS leaked out of subshell block #{blocks}"
            );
            // Removing the subshell must leak the flags.
            let unisolated = body
                .lines()
                .filter(|l| !matches!(l.trim(), "(" | ")"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                !exports(&unisolated).is_empty(),
                "seeded unisolated export must visibly leak RUSTFLAGS"
            );
        }
    }
    assert_eq!(
        blocks, 3,
        "expected 3 isolated run_locked_cdylib_build subshell blocks in android/hybrid/build.sh"
    );
}

#[cfg(unix)]
#[test]
fn kotlin_launchers_preserve_the_classpath_and_development_jvm_flags() {
    let script = include_str!("../host-products.sh");
    let function = |name: &str| {
        let body = &script[script.find(name).unwrap()..];
        &body[..body.find("\n}\n").unwrap() + 2]
    };
    let launch = function("app_java() {");
    let compile = function("compile_kotlin() {");
    let probe = format!(
        r#"set -eu
{launch}
{compile}
java() {{
    if [ "$3" = -version ]; then return "$unsupported"; fi
    printf '<%s>' "$@"
}}
installed() {{ printf '<%s>' kotlinc "$@"; }}
kotlinc=installed
kotlin_compiler_jar=""
args() {{ compile_kotlin "$1" -classpath 'library path' 'App file.kt'; }}
common='<-jvm-target><17><-no-stdlib><-no-reflect><-classpath><library path><App file.kt>'
unset JAVA_OPTS
test "$(args java)" = "<kotlinc><-J-Xmx1G>$common"
test "$(args app_java)" = "<kotlinc><-J-Xmx1G>$common"
# An author's own options stay in force.
test "$(JAVA_OPTS=-Xmx3G; args java)" = "<kotlinc>$common"
# Bash runs a launcher that lacks the executable bit.
launcher=$(mktemp)
echo '[ -n "$BASH_VERSION" ] && printf "<%s>" kotlinc "$@"' > "$launcher"
test "$(kotlinc=$launcher; args java)" = "<kotlinc><-J-Xmx1G>$common"
rm "$launcher"

kotlin_compiler_jar='compiler path'
kotlin_compiler_cp="$kotlin_compiler_jar:library path"
plain="<-cp><$kotlin_compiler_cp><org.jetbrains.kotlin.cli.jvm.K2JVMCompiler>$common"
test "$(args java)" = "$plain"
profile=host-dev
has_native_views=1
has_local_calls=0
unsupported=0
fast="<-XX:TieredStopAtLevel=1><-XX:+UseSerialGC>$plain"
test "$(args app_java)" = "$fast"
has_native_views=0
test "$(args app_java)" = "$plain"
has_local_calls=1
test "$(args app_java)" = "$fast"
unsupported=1
test "$(args app_java)" = "$plain"
unsupported=0
for profile in release web; do test "$(args app_java)" = "$plain"; done
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .status()
        .unwrap()
        .success());
}

#[cfg(unix)]
#[test]
fn android_build_selects_matching_tools_or_reports_the_install_command() {
    let script = include_str!("../build.sh");
    let start = script.find("require_build_tools() {").expect("tool checks");
    let end = start + script[start..].find("\nrequire_build_tools\n").unwrap();
    let checks = &script[start..end];
    let selection =
        include_str!("../kotlin.sh").replace("/Applications/Android Studio.app", "$root/Studio");
    let tools = script.find("\nrequire_kotlin\n").expect("Kotlin check");
    assert!(
        tools < script.find("\nhost_tool exact").unwrap(),
        "check Kotlin before Cargo compiles anything"
    );
    let tmp = std::env::temp_dir().join(format!("exact-hybrid-tools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // Use only paths in this fixture, even on hosts with Android Studio installed.
    let probe = format!(
        r#"set -eu
root=$(pwd -P)
sdk="$root/sdk"
api_level=29
build_tools="$sdk/build-tools"
clang="$sdk/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android29-clang"
{checks}
refused() {{
    if ("$1") 2> err; then exit 1; else test $? = 2; fi
    if ! grep -qF "$2" err; then
        echo "$1 did not report '$2' on stderr" >&2
        exit 1
    fi
}}
refused require_build_tools "sdkmanager 'build-tools;37.0.0'"
refused require_ndk "sdkmanager 'ndk;27.1.12297006'"
api_level=36 refused require_ndk "host.android.minSdkVersion"
mkdir tools
for tool in aapt2 clang kotlinc; do printf '#!/bin/sh\n' > "tools/$tool"; chmod +x "tools/$tool"; done
build_tools="$root/tools"
refused require_build_tools "zipalign"
cp tools/aapt2 tools/zipalign
refused require_build_tools "apksigner"
cp tools/aapt2 tools/apksigner
require_build_tools
require_d8() {{ require_build_tools d8; }}
refused require_d8 "d8"
cp tools/aapt2 tools/d8
require_d8
clang="$root/tools/clang"
require_build_tools
require_ndk

select_kotlin() {{
    {selection}
}}
HOME="$root/cache only"
unset KOTLINC KOTLIN_STDLIB
studio="$root/Studio/Contents/plugins/Kotlin/kotlinc"
pinned="$root/pinned Kotlin"
for dist in "$studio" "$pinned"; do
    mkdir -p "$dist/bin" "$dist/lib"
    cp tools/kotlinc "$dist/bin/"
    touch "$dist/lib/kotlin-stdlib.jar"
done
select_kotlin
test "$kotlin_stdlib" = "$studio/lib/kotlin-stdlib.jar"
ln -s "$pinned/bin/kotlinc" pinned
KOTLINC="$root/pinned"
select_kotlin
test "$kotlin_stdlib" = "$pinned/lib/kotlin-stdlib.jar"
KOTLIN_STDLIB="$studio/lib/kotlin-stdlib.jar"
select_kotlin
test "$kotlin_stdlib" = "$KOTLIN_STDLIB"

cache="$HOME/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin"
compiler=kotlin-compiler-embeddable
cached_jar() {{
    mkdir -p "$cache/$1/$2/hash"
    touch "$cache/$1/$2/hash/$1-$2$3.jar"
}}
cached_jar "$compiler" 2.2.9 ""
cached_jar "$compiler" 2.2.10 ""
cached_jar "$compiler" 2.3.0 "-sources"
cached_jar kotlin-stdlib 2.2.10 "-sources"
cached_jar kotlin-stdlib 2.3.0 ""
mkdir bin
for tool in sort head grep mkdir touch chmod; do
    ln -s "$(command -v "$tool")" "bin/$tool"
done
PATH="$root/bin"
KOTLINC="$root/absent"
select_kotlin
require_kotlin
test "$kotlin_compiler_jar" = "$cache/$compiler/2.2.10/hash/$compiler-2.2.10.jar"
test "$kotlin_stdlib" = "$KOTLIN_STDLIB"
unset KOTLIN_STDLIB
select_kotlin
refused require_kotlin "put kotlinc on PATH"
PATH="$root/tools:$root/bin"
select_kotlin
refused require_kotlin "set KOTLINC and KOTLIN_STDLIB"

cached_jar kotlin-stdlib 2.2.9 ""
# A shim on PATH has no library of its own.
for PATH in "$root/bin" "$root/tools:$root/bin"; do
    select_kotlin
    require_kotlin
    test "$kotlin_compiler_jar" = "$cache/$compiler/2.2.9/hash/$compiler-2.2.9.jar"
    test "$kotlin_stdlib" = "$cache/kotlin-stdlib/2.2.9/hash/kotlin-stdlib-2.2.9.jar"
    test "$kotlin_compiler_cp" = "$kotlin_compiler_jar:$kotlin_stdlib"
done
# Android Studio's launcher needs no executable bit. An executable one still comes first.
(
    unset KOTLINC KOTLIN_STDLIB
    chmod -x "$studio/bin/kotlinc"
    PATH="$root/bin"
    select_kotlin
    require_kotlin
    test "$kotlinc" = "$studio/bin/kotlinc"
    test "$kotlin_stdlib" = "$studio/lib/kotlin-stdlib.jar"
    test -z "$kotlin_compiler_jar"
    PATH="$pinned/bin:$root/bin"
    select_kotlin
    test "$kotlinc" = "$pinned/bin/kotlinc"
)
# A shim can redirect compilation to a cache shared with older projects.
cached_jar kotlin-script-runtime 1.6.10 ""
cached_jar kotlin-reflect 1.0.0 ""
cached_jar kotlin-reflect 1.6.10 ""
cached_jar kotlin-reflect 2.2.9 "-sources"
select_kotlin
pair="$kotlin_compiler_jar:$kotlin_stdlib"
test "$kotlin_compiler_cp" = "$pair:$cache/kotlin-reflect/1.6.10/hash/kotlin-reflect-1.6.10.jar"
cached_jar kotlin-script-runtime 2.2.9 ""
cached_jar kotlin-reflect 2.2.9 ""
cached_jar kotlin-reflect 2.2.10 ""
select_kotlin
runtime="$cache/kotlin-script-runtime/2.2.9/hash/kotlin-script-runtime-2.2.9.jar"
test "$kotlin_compiler_cp" = "$pair:$runtime:$cache/kotlin-reflect/2.2.9/hash/kotlin-reflect-2.2.9.jar"
KOTLIN_STDLIB="$pinned/lib/kotlin-stdlib.jar"
select_kotlin
require_kotlin
test -z "$kotlin_compiler_jar"
test "$kotlinc" = "$root/tools/kotlinc"
test "$kotlin_stdlib" = "$KOTLIN_STDLIB"
"#
    );
    let result = std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .current_dir(&tmp)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(tmp);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[cfg(unix)]
#[test]
fn packaged_host_classes_reject_stale_or_damaged_products() {
    let script = include_str!("../host-products.sh");
    let start = script
        .find("host_product() {")
        .expect("host archive boundary");
    let end = script[start..].find("\n}\n").unwrap();
    let cache = &script[start..start + end + 2];
    let tmp = std::env::temp_dir().join(format!("exact-host-classes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // Use the real shell function with stand-in files. No SDK or compiler runs in this test.
    let probe = format!(
        r#"set -eu
root=$PWD
stage="$root/with space"
nv_stage="$root/modules"
mkdir -p target/android android/hybrid "$stage" "$nv_stage" jdk/bin jdk/lib
export JAVA_HOME="$root/jdk" PATH="$root/jdk/bin:$PATH"
touch jdk/bin/java jdk/bin/javac jdk/lib/modules android/hybrid/build.sh android/hybrid/host-products.sh android/hybrid/plan-features.sh android/hybrid/sounds.sh
chmod +x jdk/bin/java jdk/bin/javac
world_game=""
kotlin_compiler_cp="$root/compiler.jar"
kotlinc=""
android_jar="$root/android.jar"
kotlin_stdlib="$root/kotlin.jar"
r8_jar="$root/r8.jar"
api_level=29
touch Host.kt compiler.jar android.jar kotlin.jar
printf '%s\0' "$root/Host.kt" > "$stage/kt-sources.list"
printf host > "$stage/app-classes.jar"
printf api > "$nv_stage/exact-native-api.jar"
{cache}
miss() {{
    if host_product classes load; then echo "unexpected reuse for $1" >&2; exit 1; fi
}}
miss cold
host_product classes save
mkdir -p "$stage/dex" android/hybrid/app
touch r8.jar android/hybrid/app/proguard-rules.pro android/hybrid/app/proguard-ibex.pro android/hybrid/app/proguard-hrefs.pro android/hybrid/app/proguard-delivery.pro
printf dex > "$stage/dex/classes.dex"
if host_product dex load; then exit 1; fi
host_product dex save
host_product dex load
if api_level=30 host_product dex load; then echo "reused API 29 DEX" >&2; exit 1; fi
api_level=30 host_product classes load
printf modified > "$nv_stage/provider.kt"
printf shifted > "$nv_stage/R.jar"
printf old > "$stage/app-classes.jar"
printf old > "$nv_stage/exact-native-api.jar"
host_product classes load
test "$(cat "$stage/app-classes.jar")" = host
test "$(cat "$nv_stage/exact-native-api.jar")" = api
for file in Host.kt compiler.jar android.jar kotlin.jar jdk/lib/modules android/hybrid/build.sh android/hybrid/host-products.sh android/hybrid/plan-features.sh android/hybrid/sounds.sh; do
    printf changed > "$file"
    miss "$file"
    : > "$file"
    host_product classes load
done
(JAVA_TOOL_OPTIONS=-Xmx256m miss untracked)
KOTLINC="$root/kotlinc" host_product classes load
printf session > "$stage/SoundSession.kt"
printf '%s\0' "$root/Host.kt" "$stage/SoundSession.kt" > "$stage/kt-sources.list"
miss generated-added
host_product classes save
mv "$stage" "$root/next stage"
stage="$root/next stage"
printf '%s\0' "$root/Host.kt" "$stage/SoundSession.kt" > "$stage/kt-sources.list"
host_product classes load
printf changed > "$stage/SoundSession.kt"
miss generated-source
printf '%s\0' "$root/Host.kt" > "$stage/kt-sources.list"
touch World.java
printf '%s\0' "$root/World.java" > "$stage/java-sources.list"
miss java-added
host_product classes save
host_product classes load
printf changed > World.java
miss java-source
: > World.java
for home in kotlin brew/libexec; do
    mkdir -p "$home/bin" "$home/lib" brew/bin
    touch "$home/bin/kotlinc" "$home/lib/kotlin-compiler.jar" brew/bin/kotlinc
    kotlin_compiler_cp="" kotlinc="$root/${{home%/libexec}}/bin/kotlinc"
    miss "$home"
    host_product classes save
    host_product classes load
    printf changed > "$home/lib/kotlin-compiler.jar"
    miss "compiler in $home"
done
host_product classes save
printf damaged >> target/android/host.classes
miss damaged
printf changed > Host.kt
if host_product classes save; then exit 1; fi
miss concurrent
"#
    );
    let result = std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .current_dir(&tmp)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(tmp);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[cfg(unix)]
#[test]
fn product_selection_requires_complete_metadata_and_a_fixed_plan() {
    let build = include_str!("../build.sh");
    let section = |start, end| {
        build
            .split_once(start)
            .unwrap()
            .1
            .split_once(end)
            .unwrap()
            .0
    };
    let metadata = section("> \"$stage/providers.meta\"\n", "api_level=");
    let fonts = section("has_scene_admission=0\n", "if [ \"$has_clock\"");
    let selection = section("links=\"\"\nstub_gestures=0\n", "sysroot=\"\"");
    let probe = format!(
        r#"set -eu
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app_dir=$stage
dev_host=0
use_core=1
has_delivery=0
has_ibc=0
has_pan=0
has_route_sheets=0
has_native_views=0
has_local_calls=0
has_color_scheme=0
has_accent_color=0
has_head=0
has_caret_color=0
has_images=0
has_image_events=0
case "$3" in
    image) has_images=1 ;;
    signed) has_images=1; has_delivery=1 ;;
    general) use_core=0 ;;
    routed) has_route_sheets=1 ;;
    image-events) has_images=1; has_image_events=1 ;;
esac
case "$3" in
    chart) bound="bound_shapes=1 bound_outlines=1" ;;
    gauge) bound="bound_shapes=1 bound_outlines=0" ;;
    *) bound="bound_shapes=0 bound_outlines=0" ;;
esac
has_fonts=0
has_font_typography=0
has_text_box=0
has_text_decoration=0
has_text_language=0
has_scroll_clip=0
has_hover_look=0
has_atoms=0
has_atom_press=0
has_field_decorations=0
has_scene_admission=0
material_sp=0
has_tier2=0
force_tier2=0
has_atoms=0
has_atom_press=0
has_markdown=0
host_tool() {{ :; }}
delivery_assets() {{ :; }}
printf '%s\n' single_line_inputs=0 keyboard=0 child_order=0 image_data=0 tap_positions=0 field_length=0 viewport_scheme=0 shared_streams=0 "$1" "$2" "$4" $bound > "$stage/providers.meta"
{metadata}
if [ "$3" = font ]; then
    mkdir -p "$stage/assets/fonts"
    touch "$stage/assets/fonts/Book.ttf"
fi
if [ "$3" = caret ]; then has_caret_color=1; fi
case "$3" in
    field|scoped) has_keyboard=1 ;;
esac
case "$3" in
    scheme|scoped) has_color_scheme=1 ;;
esac
{fonts}
links=""
stub_gestures=0
{selection}
echo "$stub_gestures tap_positions=$tap_positions image_data=$has_image_data route_sheets=$has_route_sheets $rustflags"
"#
    );
    let select = |profile, root, gestures, assets, backdrop| {
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &probe, "build", root, gestures, assets, backdrop])
            .env("profile", profile)
            .output()
            .unwrap();
        // With a trap on EXIT, the sh of macOS ends with 0 after an unset variable.
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!said.contains("unbound variable"), "{said}");
        out
    };
    let plain = "material_backdrop=0";
    let glass = "material_backdrop=1";
    for (profile, assets, backdrop, expected) in [
        (
            "release",
            "",
            plain,
            [true, true, true, false, false, false, false, false],
        ),
        (
            "host-dev",
            "",
            plain,
            [false, false, false, false, false, false, false, true],
        ),
        (
            "release",
            "font",
            plain,
            [false, true, true, true, false, false, false, false],
        ),
        (
            "release",
            "caret",
            plain,
            [true, true, true, false, false, true, true, false],
        ),
        (
            "host-dev",
            "",
            glass,
            [false, false, false, false, true, false, false, true],
        ),
    ] {
        let out = select(profile, "text_root=1", "gestures=0", assets, backdrop);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(flags.starts_with("1 "), expected[2], "{flags}");
        assert_eq!(
            flags.contains("tap_positions=1"),
            profile == "host-dev",
            "{profile} {flags}"
        );
        let names = [
            "exact_text_root",
            "exact_no_markdown",
            "exact_no_gestures",
            "exact_typography",
            "exact_material_backdrop",
            "exact_scene_admission",
            "exact_caret_color",
            "exact_field_length",
        ];
        assert_eq!(
            names.map(|name| flags.split_whitespace().any(|arg| arg == name)),
            expected,
            "{profile} {assets}"
        );
    }
    for (profile, assets, decoder) in [
        ("host-dev", "image", true),
        ("release", "image", false),
        ("release", "signed", false),
    ] {
        let out = select(profile, "text_root=0", "gestures=0", assets, plain);
        assert!(out.status.success(), "{out:?}");
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            flags.contains("image_data=1"),
            decoder,
            "{profile} {assets}"
        );
    }
    for assets in ["image", "image-events"] {
        let out = select("release", "text_root=0", "gestures=0", assets, plain);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let flags = String::from_utf8(out.stdout).unwrap();
        assert!(flags.contains("--cfg exact_core_product "));
        assert!(flags.contains("--cfg exact_canvas_images "));
        assert_eq!(
            flags.contains("--cfg exact_android_image_events "),
            assets == "image-events"
        );
    }
    // The generic engine always writes the EXDG root, including ordinary dialogs.
    // A fixed product retains the field only if its own plan uses routed sheets.
    for (assets, root, fixed) in [
        ("image", false, true),
        ("signed", true, false),
        ("general", true, false),
        ("routed", true, true),
    ] {
        let out = select("release", "text_root=0", "gestures=0", assets, plain);
        assert!(out.status.success(), "{out:?}");
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(flags.contains("route_sheets=1"), root, "{assets}");
        assert_eq!(
            flags.contains("--cfg exact_core_product "),
            fixed,
            "{assets}"
        );
    }
    for (assets, shapes, outlines) in [
        ("chart", true, true),
        ("gauge", true, false),
        ("", false, false),
    ] {
        let out = select("release", "text_root=0", "gestures=0", assets, plain);
        assert!(out.status.success(), "{out:?}");
        let flags = String::from_utf8(out.stdout).unwrap();
        let linked = |flag: &str| flags.contains(&format!("--cfg {flag} "));
        assert_eq!(
            (linked("exact_bound_shapes"), linked("exact_bound_path")),
            (shapes, outlines),
            "{assets}"
        );
    }
    for assets in ["field", "scheme", "scoped"] {
        let out = select("release", "text_root=1", "gestures=0", assets, plain);
        assert!(out.status.success());
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(flags.contains("exact_field_scheme"), assets == "scoped");
    }
    for (root, gestures, backdrop, key) in [
        ("text_root=1", "", plain, "gestures"),
        ("", "gestures=0", plain, "text_root"),
        ("text_root=1", "gestures=0", "", "material_backdrop"),
    ] {
        let out = select("release", root, gestures, "", backdrop);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains(key));
    }
}

#[cfg(unix)]
#[test]
fn gesture_keyboard_disclosure_and_tap_position_sources_follow_their_own_flags() {
    let script = include_str!("../build.sh");
    let (_, choices) = script.split_once("case \"$base\" in").unwrap();
    let choices = choices.split_once("esac").unwrap().0;
    let select = format!(
        r#"set -eu
host_dir=host
f=$host_dir/$base
case "$base" in {choices} esac
echo "$f"
"#
    );
    for (base, flag, alternate) in [
        (
            "TapPositionsStub.kt",
            "tap_positions",
            "gestures/TapPositions.kt",
        ),
        (
            "GestureController.kt",
            "stub_gestures",
            "gestures/GestureControllerStub.kt",
        ),
        (
            "KeyboardMotionStub.kt",
            "has_keyboard",
            "keyboard/KeyboardMotion.kt",
        ),
        (
            "KeyboardDismissalStub.kt",
            "has_keyboard_dismissal",
            "keyboard/KeyboardDismissal.kt",
        ),
        (
            "ScrollClipStub.kt",
            "has_scroll_clip",
            "scroll/ScrollClip.kt",
        ),
        (
            "ScrollDragsStub.kt",
            "has_scroll_drags",
            "scroll/ScrollDrags.kt",
        ),
        (
            "SnapChangesStub.kt",
            "has_snap_changes",
            "scroll/SnapChanges.kt",
        ),
        (
            "PullRefreshStub.kt",
            "has_pull_refresh",
            "scroll/PullRefresh.kt",
        ),
        (
            "KeySurfaceStub.kt",
            "has_key_routes",
            "keyboard/KeySurface.kt",
        ),
        (
            "ShortcutsStub.kt",
            "has_key_shortcuts",
            "keyboard/Shortcuts.kt",
        ),
        (
            "DisclosureStub.kt",
            "has_disclosures",
            "fields/Disclosure.kt",
        ),
        (
            "RouteSheetsStub.kt",
            "has_route_sheets",
            "dialogs/RouteSheets.kt",
        ),
        ("NodeViewsStub.kt", "has_keyboard", "order/NodeViews.kt"),
        ("NodeViewsStub.kt", "has_frames", "order/NodeViews.kt"),
    ] {
        for (value, expected) in [("0", base), ("1", alternate)] {
            let output = std::process::Command::new("/bin/sh")
                .args(["-c", &select])
                .env("base", base)
                .envs([("has_keyboard", "0"), ("has_frames", "0")])
                .env(flag, value)
                .output()
                .unwrap();
            assert!(output.status.success(), "{flag}={value}");
            assert_eq!(
                String::from_utf8(output.stdout).unwrap().trim(),
                format!("host/{expected}")
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn only_a_fixed_build_without_a_latest_value_stream_omits_the_sharing_of_its_calls() {
    let script = include_str!("../build.sh");
    let from =
        script.find("if [ \"$has_native_views$has_local_calls\" != \"00\" ]; then\n    cargo_");
    let block = &script[from.unwrap()..];
    let block = &block[..block.find("\nfi\n").unwrap() + 4];
    let probe = format!("set -eu\ncargo_feature_flags= rustflags=\n{block}echo \"$rustflags\"\n");
    for (shares, profile, omits) in [
        ("0", "release", true),
        ("1", "release", false),
        ("0", "web", true),
        ("1", "web", false),
        ("0", "host-dev", false),
    ] {
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .envs([("has_native_views", "1"), ("has_local_calls", "1")])
            .envs([("profile", profile), ("shared_streams", shares)])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let flags = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            flags.contains("exact_no_shared_streams"),
            omits,
            "{shares} {profile}"
        );
    }
}

/// Requests of `app.ts` use the queue of module calls, and the bridge only when a module does.
#[cfg(unix)]
#[test]
fn an_app_that_sends_requests_has_no_bridge_for_module_calls() {
    let script = include_str!("../build.sh");
    let block = &script[script
        .find("if [ \"$has_local_calls$has_app_http\" != 00 ]")
        .unwrap()..];
    let block = &block[..block.find("if [ \"$profile\" = host-dev ]").unwrap()];
    let probe = format!("set -eu\nrustflags=\n{block}echo $rustflags\n");
    for (calls, http, upload, download, flags) in [
        ("0", "0", "0", "0", ""),
        ("1", "0", "0", "0", "--cfg exact_local_calls"),
        (
            "0",
            "1",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        (
            "1",
            "1",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_local_calls",
        ),
        (
            "1",
            "1",
            "1",
            "0",
            "--cfg exact_app_upload --cfg exact_app_http --cfg exact_local_calls",
        ),
        (
            "1",
            "1",
            "0",
            "1",
            "--cfg exact_app_download --cfg exact_app_http --cfg exact_local_calls",
        ),
    ] {
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .envs([
                ("has_local_calls", calls),
                ("has_app_http", http),
                ("has_app_upload", upload),
                ("has_app_download", download),
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), flags);
    }
}

/// The script asks about the plan once and reads the answers in the same order.
#[cfg(unix)]
#[test]
fn a_plan_with_sizing_titles_selects_their_layout() {
    let script = include_str!("../build.sh");
    assert!(script.contains("\n. \"$root/android/hybrid/plan-features.sh\"\n"));
    let questions = include_str!("../plan-features.sh");
    let flags = &script[script.find("for option in").unwrap()..];
    let flags = &flags[..flags.find("\ndone").unwrap()];
    let stage = std::env::temp_dir().join(format!("exact-plan-flags-{}", std::process::id()));
    std::fs::create_dir(&stage).unwrap();
    let build = |asked: &str| {
        let probe = format!(
            r#"set -eu
plan_answers() {{
    for question in "$@"; do
        case "$question" in --*) [ "$question" = "{asked}" ] && printf '1 ' || printf '0 ' ;; esac
    done
    echo
}}
rustflags= app_dir=app has_audio_level=0
{questions}
{flags}
done
printf '%s' "$rustflags""#
        );
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .env("stage", &stage)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let built = [
        "--has-sizing-titles",
        "--has-select",
        "--has-live-options",
        "--has-toggles",
        "--has-slider",
        "--has-pull-refresh",
        "--has-own-spinbutton",
        "--has-text-selection",
        "--has-resize",
        "",
    ]
    .map(build);
    std::fs::remove_dir_all(&stage).unwrap();
    assert_eq!(
        built,
        [
            "--cfg exact_sizing_titles ",
            "--cfg exact_select_control ",
            "--cfg exact_live_options ",
            "--cfg exact_android_toggles --cfg exact_control_label ",
            "--cfg exact_android_slider --cfg exact_slider_text ",
            "--cfg exact_pull_refresh ",
            "--cfg exact_own_spinbutton --cfg exact_slider_text ",
            "--cfg exact_android_selection ",
            "--cfg exact_geometry_observers ",
            ""
        ]
    );
}

#[cfg(unix)]
#[test]
fn play_export_has_each_selected_debug_library_and_gets_its_name_after_the_check() {
    let script = include_str!("../play-input.sh");
    let probe = format!(
        r#"set -eu
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
stage="$tmp/stage"
play_input="$tmp/play input"
ndk="$tmp/ndk"
ndk_host=fixture
tools="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin"
nv_stage="$tmp/nv"
mkdir -p "$stage/assets" "$stage/dex" "$stage/lib/arm64-v8a" "$stage/unstripped" "$tools"
touch "$stage/AndroidManifest.xml"
host_tool() {{
    test "$1 $2 $3" = "exact-android-tool check-hybrid-entries --play-input"
    test -f "$4/AndroidManifest.xml"
    test ! -e "$tmp/play input"
}}
cat > "$tools/llvm-objcopy" <<'SH'
#!/bin/sh
set -eu
test "$1" = --only-keep-debug
cat "$2" > "$3"
SH
chmod +x "$tools/llvm-objcopy"
for name in libexact_android.so libexact_surface.so libexact_delivery.so; do
    printf stripped > "$stage/lib/arm64-v8a/$name"
    printf '%s' "$name" > "$stage/unstripped/$name"
done
printf stale > "$stage/unstripped/unused.so"
{script}
play_input="$tmp/play input"
for name in libexact_android.so libexact_surface.so libexact_delivery.so; do
    cmp "$stage/unstripped/$name" "$play_input/debug/arm64-v8a/$name.dbg"
done
test ! -e "$play_input/debug/arm64-v8a/unused.so.dbg"
test "$(cat "$stage/lib/arm64-v8a/libexact_android.so")" = stripped
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .status()
        .unwrap()
        .success());
}

#[cfg(unix)]
#[test]
fn the_build_takes_the_newest_ndk_and_the_keep_rules_of_the_libraries() {
    let script = include_str!("../build.sh");
    let line = script.find("\nndk=$(").expect("NDK selection");
    let ndk = script[line + 1..].lines().next().unwrap();
    let start = script.find("        for rules in ").expect("keep rules");
    let last = "\n        done\n";
    let end = start + script[start..].find(last).unwrap() + last.len();
    let rules = &script[start..end];
    let tmp = tempfile::tempdir().unwrap();
    let probe = format!(
        r#"set -eu
sdk="$PWD/Android sdk"
mkdir -p "$sdk/ndk/27.1.12297006" "$sdk/ndk/28.2.13676358" "$sdk/ndk/9.0.1" "$sdk/ndk/unpacked"
{ndk}
test "$ndk" = "$sdk/ndk/28.2.13676358"

nv_stage="$PWD/native views"
mkdir -p "$nv_stage/src"
set -- --release
{rules}
test "$*" = --release
touch "$nv_stage/src/activities.pro" "$nv_stage/src/layouts.pro"
{rules}
test $# = 5
test "$3" = "$nv_stage/src/activities.pro"
test "$4 $5" = "--pg-conf $nv_stage/src/layouts.pro"
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .current_dir(tmp.path())
        .status()
        .unwrap()
        .success());
}

/// The script of `package-apk.sh` that packages what `assets` in `app.json` lists.
#[cfg(unix)]
#[test]
fn the_build_stages_the_files_that_an_app_lists() {
    let script = include_str!("../package-apk.sh");
    let (_, listed) = script
        .split_once("# The files that `assets` in app.json lists")
        .unwrap();
    let (listed, _) = listed.split_once("delivery_assets\n").unwrap();
    let root = std::env::temp_dir().join(format!("exact-listed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let probe = format!(
        r#"set -e
app_dir=$1/app stage=$1/stage
mkdir -p "$app_dir/assets/words/nl" "$stage/assets"
cd "$app_dir/assets"
for file in words/en.wav words/nl/een.txt words/.note one.json draft.json; do echo data > $file; done
echo '{{"assets":["assets/words","assets/one.json"]}}' > ../app.json
#{listed}
cd "$stage/assets"
test "$(find . -type f | sort | tr '\n' ' ')" = "./app_assets/one.json ./app_assets/words/en.wav ./app_assets/words/nl/een.txt "
rm -r app_assets "$app_dir/app.json"
#{listed}
test ! -e app_assets
"#
    );
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", &probe, "sh"])
        .arg(&root)
        .status()
        .unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(status.success());
}

#[cfg(unix)]
#[test]
fn only_a_development_host_has_features_that_the_plan_does_not_use() {
    let build = include_str!("../build.sh");
    let (_, take) = build.split_once("app_ibc=$has_ibc").unwrap();
    let (take, _) = take
        .split_once(". \"$root/android/hybrid/sounds.sh\"")
        .unwrap();
    let probe = format!(
        r#"set -eu
all_features=$1 profile=$2 has_tier2=$3 root=$4 installed=0 world_game= export_kit= sound_session=0
for name in $(grep -o '^    has_[a-z_]*' "$root/android/hybrid/plan-features.sh"); do
    [ $name = has_tier2 ] || eval "$name=0"
done
app_ibc=$has_ibc{take}
set | sed -n 's/^\(has_[a-z_0-9]*\)=.*1.*/\1/p'"#
    );
    let taken = |all: &str, profile: &str, tier2: &str| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe, "sh", all, profile, tier2, root])
            .output()
            .unwrap();
        assert!(output.stderr.is_empty(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let every = taken("1", "host-dev", "0");
    let has = |feature: &str| every.lines().any(|line| line == feature);
    for feature in ["has_haptics", "has_ibc", "has_keyboard", "has_transforms"] {
        assert!(has(feature), "{feature} is missing: {every}");
    }
    // These change the manifest, which the plan alone decides.
    assert!(!has("has_share") && !has("has_background_playback"));
    assert_eq!(taken("0", "host-dev", "0"), "");
    assert_eq!(taken("1", "release", "0"), "");
    assert_eq!(taken("1", "host-dev", "1"), "has_tier2\n");
}
