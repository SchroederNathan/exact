# The short sounds of an app that declares one (LLP 1096 D9). `build.sh` sources this file once
# `plan-features.sh` has set `sound_session`: 0, or the session that the sounds share.
# An app without a sound takes none of these steps, and its APK holds nothing of them (P9).

has_sounds=0
if [ "$sound_session" != 0 ]; then
    has_sounds=1
    [ "$has_background_playback" = 1 ] && background_audio=true || background_audio=false
    fast=false
    case "$sound_session" in
        *+fast) fast=true; sound_session=${sound_session%+fast} ;;
    esac
    printf 'package exact.android\n\ninternal const val FAST_SOUND = %s\ninternal const val SOUND_SESSION = "%s"\ninternal const val BACKGROUND_AUDIO = %s\n' \
        "$fast" "$sound_session" "$background_audio" > "$stage/SoundSession.kt"
fi

sound_library() {
    [ "$has_sounds" = 1 ] || return 0
    # An installed toolchain has the library beside that of the host, which `build.sh` has selected.
    if [ "$installed" = 1 ]; then
        strip_library sound
        return
    fi
    echo "[2e/6] Building libexact_sound.so..." >&3
    host_library sound SoundOutput
}
