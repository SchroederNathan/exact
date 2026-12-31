//! Guides the HLS demuxer of a video by the shared choice of renditions (LLP 1042).
use exact_linux_api::videos::rendition::{best, most, renditions, Rendition, LIMIT};
pub(in crate::desktop) use exact_linux_api::videos::rendition::{Rates, Room};
use gstreamer::{self as gst, glib, prelude::*};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

/// Guides the demuxer of one player: where a stream starts, and how high it may go.
#[derive(Clone, Default)]
pub(in crate::desktop) struct Guide {
    /// The app asks for the best start.
    best: bool,
    rates: Rates,
    stream: Arc<Mutex<Stream>>,
}

#[derive(Default)]
struct Stream {
    room: Room,
    speed: f64,
    renditions: Vec<Rendition>,
    demuxer: Option<glib::WeakRef<gst::Element>>,
}

impl Stream {
    /// Sets the highest rate that the demuxer may switch to.
    fn bound(&self) {
        let demuxer = self.demuxer.as_ref().and_then(|d| d.upgrade());
        if let (Some(demuxer), Some(most)) =
            (demuxer, most(&self.renditions, self.room, |r| r.rate))
        {
            // The demuxer divides the limit by the speed and drops the fraction.
            let most = (f64::from(most) * self.speed.max(1.)) as u32;
            demuxer.set_property("max-bitrate", most.saturating_add(1));
        }
    }
}

impl Guide {
    pub fn new(room: Room, best: bool, rates: Rates) -> Self {
        let stream = Stream {
            room,
            ..Stream::default()
        };
        Self {
            best,
            rates,
            stream: Arc::new(Mutex::new(stream)),
        }
    }

    /// Follows the box. One without a size keeps the limit of the last.
    pub fn fit(&self, room: Room) {
        if room.size.0 > 0 && room.size.1 > 0 {
            let mut stream = self.stream.lock().unwrap();
            stream.room = room;
            stream.bound();
        }
    }

    pub(super) fn pace(&self, speed: f64) {
        let mut stream = self.stream.lock().unwrap();
        stream.speed = speed;
        stream.bound();
    }

    /// Guides the streams of `pipe`. The demuxer has the master playlist before it chooses, so the
    /// host reads it there and asks the server for nothing.
    pub(super) fn watch(&self, pipe: &gst::Element) {
        let Some(bin) = pipe.dynamic_cast_ref::<gst::Bin>() else {
            return;
        };
        let guide = self.clone();
        bin.connect_deep_element_added(move |_, _, demuxer| {
            if !is_demuxer(Some(demuxer.upcast_ref())) {
                return;
            }
            let rates = guide.rates.clone();
            demuxer.connect_notify(Some("current-bandwidth"), move |demuxer, _| {
                rates.record(Instant::now(), demuxer.property("current-bandwidth"));
            });
            if let Some(pad) = demuxer.static_pad("sink") {
                guide.read(&pad, demuxer.downgrade());
            }
        });
    }

    fn read(&self, pad: &gst::Pad, demuxer: glib::WeakRef<gst::Element>) {
        let (guide, master) = (self.clone(), Mutex::new(Vec::new()));
        let kinds = gst::PadProbeType::BUFFER | gst::PadProbeType::EVENT_DOWNSTREAM;
        pad.add_probe(kinds, move |_, info| {
            let mut master = master.lock().unwrap();
            if let Some(bytes) = info.buffer().and_then(|b| b.map_readable().ok()) {
                if master.len() + bytes.len() > LIMIT {
                    return gst::PadProbeReturn::Remove;
                }
                master.extend_from_slice(&bytes);
            }
            let ends = info
                .event()
                .is_some_and(|e| e.type_() == gst::EventType::Eos);
            if !ends {
                return gst::PadProbeReturn::Ok;
            }
            let renditions = renditions(&String::from_utf8_lossy(&master));
            let mut stream = guide.stream.lock().unwrap();
            stream.renditions = renditions;
            stream.demuxer = Some(demuxer.clone());
            stream.bound();
            if guide.best {
                let budget = guide.rates.budget(Instant::now());
                let budget = budget.map(|rate| rate / stream.speed.max(1.));
                let best = best(&stream.renditions, stream.room, budget);
                if let (Some(demuxer), Some(best)) = (demuxer.upgrade(), best) {
                    demuxer.set_property("start-bitrate", best.rate);
                }
            }
            gst::PadProbeReturn::Remove
        });
    }
}

/// Whether `object` reads HLS playlists.
pub(super) fn is_demuxer(object: Option<&gst::Object>) -> bool {
    let factory = object.and_then(|o| o.downcast_ref::<gst::Element>()?.factory());
    factory.is_some_and(|f| f.name() == "hlsdemux2")
}
