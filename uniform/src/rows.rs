//! The lines between the rows of a grouped list (LLP 1263.004).
use crate::{Look, Other};
use exact_painted::{Drawing, is_symbol};
use exact_scene::{Item, Kind, Paint, Snapshot, exgl::ExglDocument, flag};

/// The bits of a row in a grouped list, as the scene's table of sites names them.
const ROW: u32 = 1;
const OWN_TOP: u32 = 1 << 1;
const OWN_BOTTOM: u32 = 1 << 2;
const TITLE: u32 = 1 << 31;

/// The line between a row and the next. It is over the last point of the row, or under the row where the
/// list leaves a gap for it, as on the Mac.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLine {
    pub row: u32,
    /// How far it is from the left and from the right edge of the row, in points. None is as far as the
    /// words of the row, which is a text itself, are from the edge where they start.
    pub ends: Option<[f32; 2]>,
    pub is_in_gap: bool,
    /// Its light and its dark colour.
    pub colours: [u32; 2],
}

impl RowLine {
    /// Those of a scene, in the order of the rows' numbers. `bits` gives those of a node, and zero for
    /// one in no grouped list. A row has a line when another row follows, unless either has a border of its
    /// own there.
    pub fn of_scene(
        scene: &Snapshot,
        colours: [u32; 2],
        bits: impl Fn(u32) -> u32,
    ) -> Vec<RowLine> {
        let mut out = vec![];
        for card in (0..scene.node_count()).filter_map(|at| scene.item_at(at)) {
            let mut rows = shown(scene, card).peekable();
            while let Some(row) = rows.next() {
                let Some(next) = rows.peek() else { break };
                let (over, under) = (bits(row.node.node), bits(next.node.node));
                if over & (ROW | OWN_BOTTOM) == ROW && under & (ROW | OWN_TOP) == ROW {
                    out.push(Self {
                        row: row.node.node,
                        ends: (Kind::of(row.node.kind) != Some(Kind::Text))
                            .then(|| ends(scene, row, &bits)),
                        is_in_gap: next.node.y >= row.node.y + row.node.height + 1.,
                        colours,
                    });
                }
            }
        }
        out.sort_unstable_by_key(|line| line.row);
        out
    }
}

/// A display list with an edge of one point on each card of a grouped list, over what is in the card. This is
/// for a person who asks for visible borders. A card without a background has none, and neither has one whose
/// background a state changes.
pub fn outlined(
    list: &[Drawing],
    scene: &Snapshot,
    looks: &[Look],
    [light, dark]: [u32; 2],
    bits: impl Fn(u32) -> u32,
) -> Vec<Drawing> {
    let mut out = list.to_vec();
    let cards = (0..scene.node_count()).filter_map(|at| scene.item_at(at));
    for card in cards.filter(|card| card.children.iter().any(|row| bits(*row) & ROW != 0)) {
        let id = card.node.node;
        let drawing = list.iter().find(|drawing| drawing.node == id);
        let paint = drawing.and_then(|drawing| Some((drawing, drawing.paint?)));
        let changes = |look: &Look| look.node == id && matches!(look.other, Other::Background(_));
        let Some((drawing, paint)) = paint.filter(|(drawing, paint)| {
            let filled = paint.background_light | paint.background_dark != 0;
            let shows = drawing.unread.is_none() && (filled || drawing.roles.background != 0);
            shows && !looks.iter().any(changes)
        }) else {
            continue;
        };
        let is_inside = |node| {
            std::iter::successors(Some(node), |node| scene.parent(*node)).any(|node| node == id)
        };
        let last = out.iter().rposition(|drawing| is_inside(drawing.node));
        let edge = Drawing {
            paint: Some(Paint {
                background_light: 0,
                background_dark: 0,
                top: 1.,
                top_light: light,
                top_dark: dark,
                right: 1.,
                right_light: light,
                right_dark: dark,
                bottom: 1.,
                bottom_light: light,
                bottom_dark: dark,
                left: 1.,
                left_light: light,
                left_dark: dark,
                ..paint
            }),
            patterns: 0,
            decor: None,
            text: None,
            glyphs: None,
            roles: Default::default(),
            figure: None,
            ..drawing.clone()
        };
        out.insert(last.map_or(0, |last| last + 1), edge);
    }
    out
}

/// [`RowLine::ends`] of a row that is a text as wide as this.
pub(crate) fn beside(lines: &ExglDocument, width: f32) -> [f32; 2] {
    let glyphs = lines.lines.iter().flat_map(|line| &line.runs);
    let glyphs = glyphs.flat_map(|run| &run.glyphs);
    let edges = glyphs.fold([f32::MAX, f32::MIN], |[left, right], glyph| {
        [left.min(glyph.x), right.max(glyph.x + glyph.advance)]
    });
    let start = match lines.rtl {
        _ if edges[0] > edges[1] => 0.,
        true => width - edges[1],
        false => edges[0],
    };
    [start.clamp(0., width / 2.); 2]
}

fn shown<'a>(scene: &'a Snapshot, around: &'a Item) -> impl Iterator<Item = &'a Item> {
    let children = around
        .children
        .iter()
        .filter(|id| !scene.display_none(**id));
    let items = children.filter_map(|id| scene.item(*id));
    items.filter(|item| item.node.width > 0. && item.node.height > 0.)
}

/// The line starts where the row's title does, or else its first content after a symbol. It is as far from
/// the end of the row as the first content is from the start.
fn ends(scene: &Snapshot, row: &Item, bits: &impl Fn(u32) -> u32) -> [f32; 2] {
    let whole = (0., row.node.width);
    let first = first(scene, row, true).unwrap_or(whole);
    let title = title(scene, row, bits).or_else(|| self::first(scene, row, false));
    let title = title.unwrap_or(first);
    if row.node.flags & flag::LAYOUTRTL != 0 {
        let end = |(_, right): (f32, f32)| row.node.width - right;
        [end(first), end(title)]
    } else {
        [title.0, first.0]
    }
}

/// The left and the right edge of the first content in a row, which can be a symbol if `symbols` says so. A
/// box as wide as the row is no content.
fn first(scene: &Snapshot, row: &Item, symbols: bool) -> Option<(f32, f32)> {
    let mut items = shown(scene, row);
    let first = items.find(|item| symbols || !is_symbol(scene, item.node.node))?;
    let edges = (first.node.x, first.node.x + first.node.width);
    match edges == (0., row.node.width) && !first.children.is_empty() {
        true => self::first(scene, first, symbols),
        false => Some(edges),
    }
}

/// The edges of the title that the compiler marked. A title and a value that can stand under each other are
/// both marked.
fn title(scene: &Snapshot, row: &Item, bits: &impl Fn(u32) -> u32) -> Option<(f32, f32)> {
    let mut found: Option<(f32, f32)> = None;
    for item in shown(scene, row) {
        let node = &item.node;
        let edges = (node.x, node.x + node.width);
        if bits(node.node) & TITLE != 0 {
            let around = |(left, right): (f32, f32)| (left.min(edges.0), right.max(edges.1));
            return Some(found.map_or(edges, around));
        }
        if found.is_some() || Kind::of(node.kind) == Some(Kind::Text) {
            break;
        }
        let inside = title(scene, item, bits);
        found = inside.map(|(left, right)| (left + node.x, right + node.x));
    }
    found
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
