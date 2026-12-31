//! The timers, module events, sequences, routes and swipe haptics of a plan.
use super::*;

// Check saved rows before a lenient column can accept the table as metadata.
#[cfg(any(not(exact_core_product), feature = "app-modules"))]
pub(super) fn check_emissions(p: &Plan, host: AdmissionHost) -> Result<(), String> {
    for row in &p.module_events {
        let raised = p.str(row.raised);
        let package = p.str(row.package);
        let name = p.str(row.declared);
        let push = package == catalog::NOTIFICATIONS_PACKAGE && name == "pushmessage";
        if push || raised == "wake" {
            if !push
                || raised != "wake"
                || row.hold != 1
                || row.budget != 25_000
                || !matches!(host, AdmissionHost::UIKit | AdmissionHost::Portable)
            {
                return Err(format!("Unsupported `{package}` event `{name}`. Remove the binding or rebuild with pushmessage as a 25-second wake for standalone iOS."));
            }
            continue;
        }
        if raised != "emit" {
            continue;
        }
        let supported = catalog::EMITTED
            .iter()
            .any(|&(provider, event, hold, ios, mac)| {
                provider == package
                    && event == name
                    && row.hold == hold
                    && row.budget == 0
                    && match host {
                        AdmissionHost::UIKit => ios,
                        AdmissionHost::AppKit => mac,
                        AdmissionHost::Portable => true,
                        _ => false,
                    }
            });
        if !supported {
            return Err(format!("No provider emits `{package}` event `{name}` on this host. Remove the binding or rebuild for a supported host."));
        }
    }
    Ok(())
}

pub(super) fn inspect<const SELECT: u32>(
    p: &Plan,
    links: Links,
    host: AdmissionHost,
    record: &mut impl FnMut(&str, usize),
) {
    if SELECT & TIMERS == 0 || links.property_mask & TIMERS == 0 {
        record("timers.unlinked", p.timers.len());
    }
    for timer in &p.timers {
        let key = match (timer.frame, timer.change) {
            (true, _) => "completion.timers.frame",
            (_, true) => "completion.timers.change",
            _ => "completion.timers.interval_ms",
        };
        record(key, 1);
    }
    for event in &p.module_events {
        let raised = p.str(event.raised);
        let supported = raised == "activation"
            || cfg!(any(not(exact_core_product), feature = "app-modules"))
                && matches!(raised, "emit" | "wake");
        let reminder_click = raised == "activation"
            && p.str(event.package) == catalog::NOTIFICATIONS_PACKAGE
            && p.str(event.declared) == "notificationclick";
        let delivers = match host.presenter() {
            AdmissionHost::AndroidCanvas => {
                cfg!(any(not(exact_core_product), exact_reminder_clicks)) && reminder_click
            }
            AdmissionHost::Gtk => {
                cfg!(any(not(exact_core_product), feature = "app-modules")) && reminder_click
            }
            AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::Portable => supported,
            #[cfg(any(not(exact_core_product), exact_android_placement))]
            AdmissionHost::AndroidHybrid => false,
        };
        if !delivers || p.action(event.action).params.len > 1 {
            record("completion.module_events", 1);
        }
    }
    if !theme::contextual(links) {
        let ended = p.sequences.iter().filter(|r| r.ended.is_some()).count();
        record("completion.sequences.ended", ended);
    }
    if let Some(router) = p.router {
        record("routes.unlinked", usize::from(links.routes.is_none()));
        // Actions with equal writes share the rows.
        let writes = (p.actions.iter())
            .flat_map(|action| action.writes.iter())
            .filter(|&id| p.write(id).slot == router)
            .count();
        record("routes.navigation-effect", writes);
    }
    for r in &p.routes {
        let pattern = p.str(r.pattern);
        record("routes.pattern.root", usize::from(pattern == "/"));
        for seg in pattern.split('/').filter(|s| !s.is_empty()) {
            let key = match seg.starts_with(':') {
                true => "routes.pattern.parameter",
                false => "routes.pattern.literal",
            };
            record(key, 1);
        }
    }
}

/// The haptics that swipe rows ask for on Linux.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
pub(super) fn swipe_haptics(
    p: &Plan,
    host: AdmissionHost,
    a: &mut Admission,
    site: &mut impl FnMut(AdmissionSite, &str),
) {
    use presentation::{swipe_cue, SWIPE_HAPTIC};
    if host != AdmissionHost::Gtk {
        return;
    }
    presentation::gesture_option_sites(p, swipe_cue, |at| {
        if let Some(at) = at {
            site(at, SWIPE_HAPTIC);
        }
        a.count_str(SWIPE_HAPTIC, 1, true);
    });
}
