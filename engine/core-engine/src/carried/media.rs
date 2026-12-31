//! The media rows of videos and audios.
use super::*;

/// Audio shares the source and transport flags of its VideoMedia row.
#[cfg(exact_native)]
pub(in super::super) fn publish_media(
    sides: &mut exact_scene::Sides,
    node: u32,
    properties: &Properties,
    fit: u32,
) -> Result<(), exact_core::CoreFault> {
    let Some(set) = properties.carried() else {
        return Ok(());
    };
    let audio = properties
        .string(StringProperty::SemanticTag)
        .is_some_and(|tag| tag == "audio");
    if audio {
        #[cfg(not(exact_audio))]
        return Ok(());
        #[cfg(exact_audio)]
        {
            let [volume, rate] = levels(set.as_ref());
            crate::publication::side(sides, exact_scene::AudioPlayback::new(node, volume, rate));
        }
    }
    let [volume, rate, position] = video_playback(set.as_ref(), audio);
    let src = match set.get(PropId::Src as u16) {
        Some(Value::Str(s)) => s.try_string()?,
        _ => String::new(),
    };
    let flags = video_flags(set.as_ref(), &src);
    #[cfg(any(exact_now_playing, exact_video_part, exact_video_cuts))]
    let (mut src, mut flags) = (src, flags);
    #[cfg(exact_now_playing)]
    {
        flags |= append_metadata(&mut src, set.as_ref())?;
    }
    #[cfg(exact_video_part)]
    {
        flags |= append_part(&mut src, set.as_ref());
    }
    #[cfg(exact_video_cuts)]
    {
        flags |= append_cuts(&mut src, set.as_ref())?;
    }
    let media = exact_scene::VideoMedia::new(node, flags, fit, volume, rate, position);
    crate::publication::insert(sides, media, src);
    Ok(())
}

#[cfg(any(test, exact_video_cuts))]
fn append_cuts(src: &mut String, set: &dyn Set) -> Result<u32, exact_core::CoreFault> {
    let Some(list) = column_text(set, PropId::VideoCuts) else {
        return Ok(0);
    };
    list.with_str(|cuts| {
        src.try_reserve(1 + cuts.len())?;
        src.push('\0');
        src.push_str(cuts);
        Ok(1 << 13)
    })
}

#[cfg(any(test, exact_now_playing))]
fn append_metadata(src: &mut String, set: &dyn Set) -> Result<u32, exact_core::CoreFault> {
    if src.contains('\0') || column_text(set, PropId::MediaTitle).is_none() {
        return Ok(0);
    }
    for id in [
        PropId::MediaTitle,
        PropId::MediaArtist,
        PropId::MediaAlbum,
        PropId::MediaArtwork,
    ] {
        src.push('\0');
        if let Some(text) = column_text(set, id) {
            src.push_str(&text.try_string()?.replace('\0', "�"));
        }
    }
    Ok(128)
}

/// The part of a media file to play: `startTime` and `endTime`, each as the hexadecimal bits
/// of a double, or empty.
#[cfg(any(test, exact_video_part))]
fn append_part(src: &mut String, set: &dyn Set) -> u32 {
    let times = [PropId::StartTime, PropId::EndTime].map(|id| number(set, id));
    if times == [None; 2] {
        return 0;
    }
    for time in times {
        src.push('\0');
        let Some(time) = time else { continue };
        for shift in (0..64).step_by(4).rev() {
            let digit = (time.to_bits() >> shift) as u32 & 15;
            src.push(char::from_digit(digit, 16).unwrap());
        }
    }
    1 << 10
}

/// The volume and the speed.
#[cfg(any(test, exact_native))]
fn levels(set: &dyn Set) -> [f32; 2] {
    let level = |id, min, max| number(set, id).unwrap_or(1.).clamp(min, max) as f32;
    [
        level(PropId::Volume, 0., 1.),
        level(PropId::PlaybackRate, 0.25, 4.),
    ]
}

/// The levels and the second to seek to, or -1 without a usable `currentTime`. An audio's
/// player reads its levels in AudioPlayback, so a new one leaves the VideoMedia row unchanged.
#[cfg(any(test, exact_native))]
fn video_playback(set: &dyn Set, audio: bool) -> [f32; 3] {
    let [volume, rate] = if audio { [1.; 2] } else { levels(set) };
    let time = if !audio
        || cfg!(any(
            not(exact_core_product),
            exact_audio_reports,
            exact_media_seek
        )) {
        number(set, PropId::CurrentTime).filter(|n| *n >= 0.)
    } else {
        None
    };
    let position = time.map_or(-1., |n| n.min(f32::MAX.into()) as f32);
    [volume, rate, position]
}

#[cfg(any(test, exact_native))]
fn video_flags(set: &dyn Set, src: &str) -> u32 {
    let has_scheme = src.split_once(':').is_some_and(|(s, _)| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    });
    let enabled = |id: PropId| matches!(set.get(id as u16), Some(Value::Bool(true)));
    let paused = match set.get(PropId::Paused as u16) {
        Some(Value::Bool(v)) => *v,
        _ => !enabled(PropId::Autoplay),
    };
    let continues = cfg!(any(test, exact_video_policy))
        && column_text(set, PropId::AudiovisualBackgroundPlaybackPolicy)
            .is_some_and(|word| word == &"continuesIfPossible");
    let automatic = cfg!(any(test, exact_video_picture))
        && enabled(PropId::CanStartPictureInPictureAutomaticallyFromInline);
    let stays = cfg!(any(test, exact_video_picture)) && enabled(PropId::Disablepictureinpicture);
    let stacked = cfg!(any(test, exact_video_alpha)) && column_text(set, PropId::Alpha).is_some();
    let best = cfg!(any(test, exact_video_start)) && column_text(set, PropId::VideoStart).is_some();
    u32::from(paused)
        | (u32::from(enabled(PropId::Loop)) << 1)
        | (u32::from(enabled(PropId::Muted)) << 2)
        | (u32::from(enabled(PropId::Playsinline)) << 3)
        | (u32::from(!src.is_empty() && !has_scheme) << 4)
        | (u32::from(enabled(PropId::Controls)) << 5)
        | (u32::from(continues) << 6)
        | (u32::from(stays) << 8)
        | (u32::from(stacked) << 9)
        | (u32::from(best) << 11)
        | (u32::from(automatic) << 12)
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod video_tests;
