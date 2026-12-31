use super::{facts::Columns, *};

/// What the app asks of the player of a `video`.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoFacts {
    /// Empty for a video that has no address yet.
    pub source: String,
    /// The picture that shows until the video plays or moves.
    pub poster: Option<String>,
    pub paused: bool,
    pub repeats: bool,
    /// From 0 to 1, and 0 for a muted one.
    pub volume: f64,
    /// `playbackRate`, from 0.25 to 4.
    pub rate: f64,
    /// `currentTime` in seconds.
    pub time: Option<f64>,
    /// `startTime` and `endTime` in seconds, or the whole file.
    pub part: [f64; 2],
    /// An HLS stream starts at the sharpest rendition that fits the box.
    pub best: bool,
}

impl VideoFacts {
    pub(super) fn read(columns: Columns<'_>) -> Self {
        let text = |id| carried::column_text(columns?, id)?.try_string().ok();
        let number = |id| carried::number(columns?, id);
        let paused = match columns.and_then(|set| set.get(PropId::Paused as u16)) {
            Some(Column::Bool(paused)) => *paused,
            _ => !carried_bool(columns, PropId::Autoplay),
        };
        let level = match carried_bool(columns, PropId::Muted) {
            true => 0.,
            false => number(PropId::Volume).unwrap_or(1.).clamp(0., 1.),
        };
        let start = number(PropId::StartTime).unwrap_or(0.);
        let end = number(PropId::EndTime).unwrap_or(f64::INFINITY);
        Self {
            source: text(PropId::Src).unwrap_or_default(),
            poster: Self::poster(columns),
            paused,
            repeats: carried_bool(columns, PropId::Loop),
            volume: level,
            rate: number(PropId::PlaybackRate).unwrap_or(1.).clamp(0.25, 4.),
            time: number(PropId::CurrentTime).filter(|time| *time >= 0.),
            part: match start >= 0. && end > start {
                true => [start, end],
                false => [0., f64::INFINITY],
            },
            best: text(PropId::VideoStart).is_some(),
        }
    }

    pub(crate) fn poster(columns: Columns<'_>) -> Option<String> {
        let source = carried::column_text(columns?, PropId::Poster)?;
        source.try_string().ok().filter(|source| !source.is_empty())
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Drain the `fastSeek` calls of actions in their order, each with the id of its element, for a
    /// host that takes no command one by one.
    pub fn take_video_seeks(&mut self) -> Vec<(String, f64)> {
        let session = self.session.as_mut();
        let calls = session.map(|s| s.drain_matching_commands(|name| name == "fastSeek"));
        let read = |(_, args): (String, Vec<Value>)| match &args[..] {
            [id, Value::Number(second)] if second.is_finite() => {
                Some((id.as_str()?.to_owned(), *second))
            }
            _ => None,
        };
        calls.into_iter().flatten().filter_map(read).collect()
    }

    /// Whether the video has an action for `event`.
    pub fn video_hears(&self, node: u32, event: EventKind) -> bool {
        self.mounted_node(node)
            .is_some_and(|(session, slot)| session.handler(slot, event).is_some())
    }

    /// Runs the action that a video has for `event`, unless the video is gone or plays another
    /// file since. `time` is the second or the length that the player reports.
    pub fn video_event(
        &mut self,
        (node, generation): (u32, u32),
        source: &str,
        event: EventKind,
        time: Option<f64>,
    ) -> Result<(), String> {
        let shown = self.shown_row(node, generation);
        if shown
            .and_then(|row| carried_str(&row, PropId::Src))
            .as_deref()
            != Some(source)
        {
            return Ok(());
        }
        let value = match event {
            EventKind::Error => Some(Value::str("error")),
            _ => time.map(Value::Number),
        };
        self.companion_event(node, event, value)
    }
}
