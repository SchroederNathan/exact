#[test]
fn packaged_host_classes_reject_stale_or_damaged_products() {
    let cache = include_str!("../../host-products.sh");
    let tmp = std::env::temp_dir().join(format!("exact-host-classes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // Use the real shell function with stand-in files. No SDK or compiler runs in this test.
    let probe = format!(
        r#"set -eu
root=$PWD
stage="$root/with space"
nv_stage="$root/modules"
mkdir -p target/android android/hybrid/compile "$stage" "$nv_stage" jdk/bin jdk/lib
export JAVA_HOME="$root/jdk" PATH="$root/jdk/bin:$PATH"
touch jdk/bin/java jdk/bin/javac jdk/lib/modules
set -- android/hybrid/build.sh android/hybrid/host-products.sh android/hybrid/plan-features.sh \
    android/hybrid/sounds.sh
omissions=android/hybrid/compile/compile-only.txt
touch "$@" "$omissions"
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
printf changed > "$omissions"
miss "$omissions"
if host_product dex load; then echo "reused DEX for $omissions" >&2; exit 1; fi
: > "$omissions"
host_product classes load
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
for file in Host.kt compiler.jar android.jar kotlin.jar jdk/lib/modules "$@"; do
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
