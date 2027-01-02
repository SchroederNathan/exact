//! A text with a ratio and a scrollbar. The ratio counts the scrollbar as content (CSS Sizing 4
//! §5.1), so the text is measured as one without a scrollbar whose content is larger by it.
use super::*;

/// Whether the box is a text whose ratio counts its scrollbar.
#[cold]
pub(super) fn is_in_ratio(style: &BoxStyle) -> Result<bool, UnitDiagnostic> {
    Ok(!style.leaf_sizing.is_replaced() && AspectRatio::preferred(style.aspect_ratio)?.is_some())
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn answer_in_ratio(
    source: Option<&dyn MeasureLeaf>,
    space: &ConstraintSpace,
    intrinsic_query: bool,
    ctx: &StepContext<'_>,
    style: &BoxStyle,
    padding: [U; 4],
    epoch: Epoch,
    memos: Option<&mut Pages<LeafMemo>>,
    budget: &mut Budget,
) -> Result<FrameAnswer, LayoutRefusal> {
    let calc = ctx.tree.calc_table();
    let mut bare = style.clone();
    bare.scrollbar_gutter = LayoutSides::default();
    let edges = edge_extents(style.writing, padding, bare.padding_edge_inset());
    let reads_content =
        style.has_content_block_limits() && !intrinsic_query && !space.ignore_own_bounds[1];
    let content = reads_content
        .then(|| content_block(source, space, ctx, epoch, memos, budget))
        .transpose()?
        .map(|block| block - edges[1]);
    let LeafConstraints { min, max, known } =
        LeafConstraints::new(&bare, space, edges, calc, intrinsic_query, content)?;
    let asked = if !space.ignore_own_bounds[0] && style.has_intrinsic_bounds(0) {
        [None, known[1]]
    } else {
        known
    };
    let answer = read_with_scrollbar(source, ctx, style, asked, edges[1])?;
    let authored = AspectRatio::preferred(style.aspect_ratio)?;
    answer_complex(
        source,
        space,
        intrinsic_query,
        ctx,
        style,
        padding,
        edges,
        min,
        max,
        known,
        authored,
        answer,
        budget,
    )
}

/// The measure of a text in which its scrollbar counts as content.
pub(super) fn read_with_scrollbar(
    source: Option<&dyn MeasureLeaf>,
    ctx: &StepContext<'_>,
    style: &BoxStyle,
    known: [Option<U>; 2],
    block_edges: U,
) -> Result<LeafMetrics, LayoutRefusal> {
    if !style.has_gutter() {
        return read(source, ctx, known, block_edges);
    }
    let bars = [0, 1].map(|a| style.gutter_extent(a));
    let beside = [0, 1].map(|a| known[a].map(|v| (v - bars[a]).max(ZERO)));
    let mut answer = read(source, ctx, beside, block_edges + bars[1])?;
    for (a, bar) in bars.into_iter().enumerate() {
        let MinMaxSizes {
            min_content,
            max_content,
        } = answer.contributions[a];
        answer.size[a] = answer.size[a] + bar;
        answer.contributions[a] = MinMaxSizes {
            min_content: min_content + bar,
            max_content: max_content + bar,
        };
    }
    Ok(answer)
}
