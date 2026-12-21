//! Resolve overflow at target admission, after the complete layout is known.
use crate::SourceMap;
use exact_core_plan::{AdmissionHost, Links, StyleColumn};
use exact_kernel_style::NodeType;
use exact_plan::Plan;

/// The engine and presenter selected by a named target check.
pub fn target_links(host: &str, plan: &Plan) -> (Links, AdmissionHost) {
    let links = if host == "ios" {
        exact_core_link::ios_target()
    } else {
        exact_core_link::dynamic_images(StyleColumn::Web)
    };
    let links = links
        .with_wakelock(matches!(host, "ios" | "macos" | "android"))
        .with_orientationlock(host == "ios")
        .with_clipboard_writer(exact_core_plan::clipboard_writer_required(plan));
    match host {
        "macos" => (links, AdmissionHost::AppKit),
        "ios" => (links, AdmissionHost::UIKit),
        "android" => (
            exact_core_link::android_accounts(links, plan),
            AdmissionHost::AndroidHybrid,
        ),
        _ => (links, AdmissionHost::CURRENT),
    }
}

impl SourceMap {
    /// Only the node kind changes. Compare whole-plan findings after each substitution
    /// because an affected list or positioned child can be the site of the refusal.
    /// Each accepted change preserves the original findings, including their sites.
    pub fn select_scroll_views<E: Eq>(&self, plan: &mut Plan, inspect: impl Fn(&Plan) -> E) {
        let ids = &self.parts().0.scroll_boxes;
        if ids.is_empty() {
            return;
        }
        let original = inspect(plan);
        for id in ids {
            let index = id.0 as usize;
            plan.nodes.to_mut()[index].node_type = NodeType::ScrollView as u8;
            if inspect(plan) != original {
                plan.nodes.to_mut()[index].node_type = NodeType::View as u8;
            }
        }
    }

    /// Run engine admission and the target's presentation checks together.
    pub fn select_native_scroll_views<E: Eq>(
        &self,
        plan: &mut Plan,
        host: &str,
        presenter: impl Fn(&Plan, bool) -> E,
    ) {
        self.select_scroll_views(plan, |p| {
            let (links, target) = target_links(host, p);
            let mut sites = Vec::new();
            let missing = links
                .admit_on(target, p, |id, key| sites.push((id, key.to_owned())))
                .map(|a| a.missing);
            let linked = missing.as_ref().is_ok_and(|gaps| gaps.is_empty());
            let android = (host == "android").then(|| {
                exact_core_link::android_presenter_refusals(p)
                    .map(|r| (r.key, r.message, r.sites))
                    .collect::<Vec<_>>()
            });
            (missing, sites, android, presenter(p, linked))
        });
    }
}
