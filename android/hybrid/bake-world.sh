printf '%s' "$world_game" > "$stage/assets/world.name"
world_manifest=$(sed -n 's/^world_manifest=//p' "$stage/world-table.meta")
world_baker=$(sed -n 's/^world_baker=//p' "$stage/world-table.meta")
shaders="$stage/assets/$world_game.shaders"
assets="$stage/assets/$world_game.assets"
bake_world() {
    cargo run --offline --manifest-path "$world_manifest" -p "$world_crate" \
        --example bake_shaders -- "$@" || {
        echo "Game bake failed for $world_crate ($world_manifest)" >&2
        exit 1
    }
}
case "$world_baker" in
    shaders|assets)
        set --
        if [ "$world_baker" = assets ]; then
            bake_world --bake-assets "$assets"
            set -- --assets "$assets"
        fi
        bake_world --contract vulkan "$shaders" --meta "$stage/bake.meta" "$@"
        if [ "$vulkan_optional" = 1 ]; then
            gles="$stage/assets/$world_game.gles.shaders"
            bake_world --contract gles "$gles" --meta "$stage/gles.meta" "$@"
            EXACT_GLES_BUNDLE_SHA256=$(python3 - "$gles" "$stage/gles.meta" <<'PYEOF'
import hashlib, re, sys
from pathlib import Path

bundle, meta = map(Path, sys.argv[1:])
rows = meta.read_text().splitlines()
digest = hashlib.sha256(bundle.read_bytes()).hexdigest()
for key, pattern in [("renderer", "baked"), ("manifest_sha256", "[0-9a-f]{64}"), ("bundle_sha256", digest)]:
    values = [row.split("=", 1)[1] for row in rows if row.startswith(key + "=")]
    if len(values) != 1 or not re.fullmatch(pattern, values[0]):
        sys.exit(f"{meta}: invalid OpenGL ES {key}. Rebuild the shaders.")
print(digest)
PYEOF
) || exit 1
            export EXACT_GLES_BUNDLE_SHA256
        fi
        ;;
    standalone)
        cargo run --offline --manifest-path "$root/game/Cargo.toml" \
            -p exact-game-android --example bake_shaders -- \
            --game "$world_game" --out "$shaders" --meta "$stage/bake.meta"
        ;;
    *)
        echo "Missing shader baker for $world_crate in $stage/world-table.meta" >&2
        exit 2
        ;;
esac
bake_renderer=$(awk -F= '$1=="renderer"{print $2}' "$stage/bake.meta")
bundle_sha=$(awk -F= '$1=="bundle_sha256"{print $2}' "$stage/bake.meta")
manifest_sha=$(awk -F= '$1=="manifest_sha256"{print $2}' "$stage/bake.meta")
if [ "$bake_renderer" != "baked" ] || [ -z "$bundle_sha" ] || [ -z "$manifest_sha" ]; then
    echo "$world_crate shader bake metadata $stage/bake.meta did not produce a valid baked bundle pin" >&2
    cat "$stage/bake.meta" >&2 || true
    exit 1
fi
export EXACT_VULKAN_BUNDLE_SHA256="$bundle_sha"
export EXACT_VULKAN_MANIFEST_SHA256="$manifest_sha"
