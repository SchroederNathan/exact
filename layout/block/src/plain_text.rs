//! The inline phase of a box that holds nothing but a short text which fits its width: the text
//! is shaped, and its line is written from the run. Any other text goes to a `Paragraph`, with
//! the run it has then been given, so no text is shaped more than once.
use super::{
    inline::{keep, Paragraph},
    inline_cache::{mix_text_node, Kept, PlainRun, PreparedCacheKey, PreparedCoreCache},
    *,
};
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use alloc::rc::Rc;
use core::num::NonZeroU32;
use exact_text::lines::{is_long, plain_script, plain_widths, PlainLine};

pub(crate) struct PlainText {
    start: LayoutPoint,
    run_index: u32,
    limit: Option<NonZeroU32>,
    script: Script,
    key: PreparedCacheKey,
    /// The run that an earlier layout of the text has left.
    kept: Option<Rc<PlainRun>>,
    asked: Option<ShapeInput>,
    /// Lays the text out if this phase does not.
    general: Option<Box<dyn InlinePhase>>,
}

impl PlainText {
    pub fn new(
        f: &MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        start: LayoutPoint,
        text: Option<NodeKey>,
        run_index: u32,
        limit: Option<NonZeroU32>,
    ) -> Option<Self> {
        #[cfg(debug_assertions)]
        if f.omitted_place().is_some() {
            return None;
        }
        let alone = text == Some(ctx.node)
            && ctx.inline_cache.is_some()
            && f.walk().is_empty()
            && f.rects().is_empty()
            && (f.float_run, f.float_run_peak) == ([LayoutUnit::ZERO; 2], LayoutUnit::ZERO)
            && ctx.tree.style(ctx.node).writing == Writing::default()
            && ctx.tree.children(ctx.node).is_empty();
        if !alone {
            return None;
        }
        let (text, version, _) = ctx.tree.text_source(ctx.node);
        let style = ctx.tree.text_style(ctx.node);
        if !f.intrinsic() && is_long(text, style, f.metrics.inner(0)?) {
            return None;
        }
        let digest = mix_text_node(0, ctx.node, ctx.tree.epoch(ctx.node), version);
        let key = PreparedCacheKey::new(f, ctx, run_index, digest, text.len());
        let kept = ctx.inline_cache.and_then(|slot: &InlineCacheSlot| {
            slot.with_if_present(|cache: &mut PreparedCoreCache| cache.get(key))
        });
        let kept = match kept.flatten() {
            Some(Kept::Plain(plain)) => Some(plain),
            // The paragraph has all that it needs.
            Some(Kept::Core(_)) => return None,
            None => None,
        };
        Some(Self {
            start,
            run_index,
            limit,
            script: plain_script(text, style)?,
            key,
            kept,
            asked: None,
            general: None,
        })
    }

    /// The request for the text's run, if one face has all of its characters.
    fn request(
        &self,
        ctx: &StepContext<'_>,
        env: EnvRevision,
        services: &mut Option<Box<dyn Shaper>>,
    ) -> Option<ShapeInput> {
        let (text, style) = (ctx.tree.text(ctx.node), ctx.tree.text_style(ctx.node));
        let all = 0..text.len();
        let font = match services {
            Some(host) => {
                if all.end > host.fallback_window_limit() {
                    return None;
                }
                let faces = host.fallback_window(text, all.clone(), &style.font, style.lang);
                match &faces[..] {
                    [(range, font)] if *range == all => *font,
                    _ => return None,
                }
            }
            None => style.font.font,
        };
        let input = ShapeInput {
            paragraph: text.into(),
            target: all.clone(),
            context: all,
            font,
            features: style.font.features,
            level: BidiLevel(0),
            script: self.script,
            lang: style.lang,
            metric_revision: shaper::metric_revision(env, ctx.tree.epoch(ctx.node), style),
        };
        input.request().is_valid().then_some(input)
    }

    /// Writes the line of `run`, or the widths that are asked for. Nothing if the text needs a
    /// paragraph.
    fn write(
        &self,
        f: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        input: &ShapeInput,
        run: &ShapedRun,
    ) -> Result<bool, UnitDiagnostic> {
        let style = ctx.tree.text_style(ctx.node);
        let metrics = match &mut f.font_services {
            Some(host) => {
                let primary = host.primary(&style.font);
                let metrics = host.metrics(primary);
                if run.font != primary && host.metrics(run.font) != metrics {
                    return Ok(false);
                }
                metrics
            }
            None => {
                let em = style.font.size;
                DeterministicShaper { em }.metrics(run.font)
            }
        };
        // A paragraph asks a substituted face again, and refuses undefined metrics.
        let undefined = metrics.ascent.is_nan() || metrics.descent.is_nan();
        if run.font != input.font || undefined || !input.request().accepts(run) {
            return Ok(false);
        }
        if f.intrinsic() {
            // The width a paragraph is prepared for.
            let offer = f.metrics.inner(0).unwrap_or(match f.space.available[0] {
                Available::MinContent => LayoutUnit::ZERO,
                _ => LayoutUnit::MAX,
            });
            let widths = plain_widths(&input.paragraph, run, style, offer);
            let Some([least, most]) = widths else {
                return Ok(false);
            };
            let sizes = &mut f.intrinsics;
            sizes.max_content = sizes.max_content.max(most);
            sizes.min_content = sizes.min_content.max(least);
            if self.limit.is_some() {
                sizes.min_content = sizes.min_content.min(sizes.max_content);
            }
            return Ok(true);
        }
        let Some(width) = f.metrics.inner(0) else {
            return Ok(false);
        };
        let Some(line) = PlainLine::new(run, metrics, style, width) else {
            return Ok(false);
        };
        let end = input.paragraph.len();
        line_output::write_plain(f, ctx, self.start, &line, run, end, metrics)?;
        Ok(true)
    }

    /// Hands the text to a paragraph, with the answer it has been given.
    fn general(
        &mut self,
        f: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        budget: &mut Budget,
        scan: &mut ScanText<'_>,
        answer: Option<(ShapeInput, ShapeResult)>,
    ) -> InlineStep {
        let node = Some(ctx.node);
        let mut paragraph =
            Paragraph::new(ctx, self.start, node, f.intrinsic(), self.run_index, true);
        if let Some((input, result)) = answer {
            paragraph.know(input, result);
        }
        let general = self.general.insert(paragraph.shown(self.limit));
        general.step(f, ctx, budget, scan)
    }
}

impl InlinePhase for PlainText {
    fn step(
        &mut self,
        f: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        budget: &mut Budget,
        scan: &mut ScanText<'_>,
    ) -> InlineStep {
        if let Some(general) = &mut self.general {
            return general.step(f, ctx, budget, scan);
        }
        let fresh = self.asked.is_some();
        let (input, run) = if let Some(input) = self.asked.take() {
            match ctx.shaping.first() {
                Some(Ok(run)) => (input, run.clone()),
                Some(failed) => {
                    let failed = failed.clone();
                    return self.general(f, ctx, budget, scan, Some((input, failed)));
                }
                None => return self.general(f, ctx, budget, scan, None),
            }
        } else {
            if !budget.charge(1) {
                return InlineStep::Work(FrameStep::Continue);
            }
            match &self.kept {
                Some(plain) => (plain.input.clone(), plain.run.clone()),
                None => {
                    let env = f.space.env;
                    let Some(input) = self.request(ctx, env, &mut f.font_services) else {
                        return self.general(f, ctx, budget, scan, None);
                    };
                    self.asked = Some(input.clone());
                    return InlineStep::Work(FrameStep::Shape(vec![(ctx.node, input)]));
                }
            }
        };
        match self.write(f, ctx, &input, &run) {
            Ok(true) => {
                if let (true, Some(slot), None) = (fresh, ctx.inline_cache, ctx.provisional) {
                    let plain = Kept::Plain(Rc::new(PlainRun { input, run }));
                    keep(slot, self.key, plain, ctx.arena);
                }
                InlineStep::Done
            }
            // The paragraph finds a kept run by itself.
            Ok(false) => {
                let answer = fresh.then_some((input, Ok(run)));
                self.general(f, ctx, budget, scan, answer)
            }
            Err(error) => InlineStep::Work(error.into()),
        }
    }
}
