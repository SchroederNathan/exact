//! What a thread makes of a session's first scene while the host takes it.
use crate::{colours, contrast, controls::is_control, looks::Looks};
use exact_painted::{APART, Clipper, Drawing, Part, Read, VIEWS};
use exact_scene::{Revision, Snapshot, exgl};
use exact_uniform::{
    Colours, Face, LetterKey, Manner, Page, Pictures, QuickSet, Scheme, Texts, Tiles, Vectors,
    in_scene, lower_rest,
};

/// What a part shows. A canvas is an empty box in an app with nothing that draws one.
pub fn read(texts: &mut Texts, scene: &Snapshot, part: Part) -> Result<Read, String> {
    let mut read = texts.read(scene, part)?;
    for drawing in &mut read.display {
        if !cfg!(exact_app_canvas) && drawing.unread == Some(VIEWS[0]) {
            drawing.unread = None;
        }
        // The page or a surrounding part draws a translated box without its own surface.
        #[cfg(exact_native)]
        if drawing.unread == Some(exact_painted::TRANSFORM)
            && let Some([x, y]) = translation(scene, drawing.node)
        {
            drawing.rectangle.0 += x;
            drawing.rectangle.1 += y;
            drawing.unread = None;
        }
    }
    Ok(read)
}

#[cfg(exact_native)]
fn translation(scene: &Snapshot, node: u32) -> Option<[f32; 2]> {
    let (row, _) = scene.row::<exact_scene::Transform>(node)?;
    let by = [row.tx, row.ty];
    scene.plain_translation(node, by).then_some(by)
}

/// A press or a drag lives on the host. The page can take over only a plain translation.
#[cfg(exact_native)]
pub fn limited(
    scene: &Snapshot,
    mut parts: QuickSet<u32>,
    required: impl IntoIterator<Item = u32>,
    limit: usize,
) -> QuickSet<u32> {
    let mut ranked = Vec::with_capacity(parts.len());
    for node in required {
        if parts.remove(&node) {
            ranked.push((0, node));
        }
    }
    for node in parts {
        let rank = if translation(scene, node).is_none() {
            1
        } else {
            2
        };
        ranked.push((rank, node));
    }
    // Break ties by node number so a different order of host moves cannot swap surfaces.
    if ranked.len() > limit {
        ranked.select_nth_unstable(limit);
    }
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, node)| node)
        .collect()
}

/// Which boxes need their own surfaces, before clipping and translucent ancestors.
#[cfg(exact_native)]
pub fn surfaces(
    scene: &Snapshot,
    only_page: bool,
    hosts: impl Iterator<Item = u32>,
) -> QuickSet<u32> {
    let mut hosts = hosts.peekable();
    let page = only_page && hosts.peek().is_none();
    let mut parts: QuickSet<_> = exact_painted::movers(scene).chain(hosts).collect();
    if page && exact_painted::together(scene, exact_scene::Host::Painted, parts.iter().copied()) {
        parts.clear();
    }
    parts
}

/// What a refresh shows a surface as.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub scheme: Scheme,
    pub scale: f32,
    /// How far, in CSS pixels, what it shows is moved from where the scene has it.
    pub by: [f32; 2],
    /// The colour of the box that it is for, as 0xRRGGBBAA, if the host gives one.
    pub fill: Option<u32>,
    /// Whether it has the text fields in scrollers. The host draws them over tiles itself.
    pub fields: bool,
    /// Whether a surface that is for a control has that. The host draws it over tiles itself.
    pub face: bool,
}

impl Look {
    /// What a page shows in this way, and why the renderer refuses the rest.
    pub fn lower(
        &self,
        scene: &Snapshot,
        (palette, looks): (Option<&colours::Words>, &Looks),
        display: &[Drawing],
        clippers: &[Clipper],
        pictures: &Pictures,
        vectors: &Vectors,
    ) -> (Page, Vec<String>) {
        let platform = |node, role| colours::of(scene, palette, node, role);
        let (of, all) = in_scene(scene, platform);
        let words = (looks.contrast).then(|| contrast::words(scene, self.scheme, &of));
        let of: &dyn Fn(_, _, _, _) -> _ = match &words {
            Some(words) => words,
            None => &of,
        };
        let manner = Manner {
            scheme: self.scheme,
            scale: self.scale,
            by: self.by,
            looks: looks.all(),
            lines: &[],
            colours: Colours {
                of,
                all: all || looks.contrast,
            },
        };
        let (page, refused) = lower_rest(display, clippers, pictures, vectors, manner);
        (looks.show(page), refused)
    }
}

/// The tiles for the page as the host is expected to show it first.
pub struct Ahead {
    pub look: Look,
    /// The palette that the platform's colours are from.
    pub palette: Option<colours::Words>,
    pub tiles: Tiles,
}

impl Ahead {
    /// Gives the tiles what a page shows, or nothing if that needs more than the scene has: the tiles of
    /// a box of its own, or what the host draws in a control. A picture
    /// that the host has by then is missing, and [`Tiles::lacks`] says so.
    fn show(mut self, scene: &Snapshot, display: &[Drawing], clippers: &[Clipper]) -> Option<Self> {
        if display
            .iter()
            .any(|it| it.unread == Some(APART) || is_control(it))
        {
            return None;
        }
        let (pictures, mut vectors) = (Pictures::default(), Vectors::default());
        symbols(scene, &mut vectors);
        let given = (self.palette.as_ref(), &Looks::default());
        let (page, refused) = self
            .look
            .lower(scene, given, display, clippers, &pictures, &vectors);
        (refused.is_empty() && self.tiles.show(&page).is_ok()).then_some(self)
    }
}

/// A whole scene and what the page shows of it.
pub struct First {
    pub scene: Snapshot,
    pub texts: Texts,
    pub page: Read,
    /// What [`lent`] gives of it.
    pub letters: Vec<LetterKey>,
    pub ahead: Option<Ahead>,
}

impl First {
    pub fn read(revision: &Revision, ahead: Option<Ahead>) -> Option<Self> {
        let (mut scene, mut texts) = (Snapshot::default(), Texts::default());
        scene.apply(revision).ok()?;
        let page = read(&mut texts, &scene, Part::default()).ok()?;
        let letters = lent(revision);
        // Only the host has those.
        let ahead = ahead.filter(|_| letters.is_empty());
        let ahead = ahead.and_then(|ahead| ahead.show(&scene, &page.display, &page.clippers));
        Some(Self {
            scene,
            texts,
            page,
            letters,
            ahead,
        })
    }
}

/// Gives the drawings of the symbols in a scene.
#[cfg(all(target_os = "android", exact_canvas_images))]
pub fn symbols(scene: &Snapshot, vectors: &mut Vectors) {
    for (row, name) in scene.rows::<exact_scene::ImageSource>().values() {
        if row.kind == exact_painted::SYMBOL {
            vectors.symbol(name, crate::symbols::of);
        }
    }
}

#[cfg(not(all(target_os = "android", exact_canvas_images)))]
pub fn symbols(_: &Snapshot, _: &mut Vectors) {}

/// The letters in Android's fonts and the app's that the new lines of a revision have, each once.
pub fn lent(revision: &Revision) -> Vec<LetterKey> {
    let mut wanted = vec![];
    for row in &revision.glyph_lines {
        let start = row.wire_offset as usize;
        let wire = revision.utf8.get(start..start + row.wire_count as usize);
        let wire = wire.and_then(|wire| std::str::from_utf8(wire).ok());
        let Some(wire) = wire.filter(|wire| !wire.is_empty()) else {
            continue;
        };
        let lent = |face| Face::of(face).platform().is_some();
        let mut any = false;
        // Applying the scene reports lines that cannot be read.
        let _ = exgl::visit_run_fonts_base64(wire, |face, _| any |= lent(face));
        let Some(text) = any.then(|| exgl::decode_base64(wire).ok()).flatten() else {
            continue;
        };
        let runs = text.lines.iter().flat_map(|line| &line.runs);
        for run in runs.filter(|run| lent(run.face_index)) {
            let (face, size) = (run.face_index, run.size_bits);
            let glyphs = run.glyphs.iter().map(|glyph| glyph.gid);
            wanted.extend(glyphs.map(|glyph| LetterKey { face, size, glyph }));
        }
    }
    let mut seen = QuickSet::default();
    wanted.retain(|key| seen.insert(*key));
    wanted
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_gpu_device::{Format, ShaderKey, Size};
    use exact_painted::{Clip, Figure, Picture, Vector};
    use exact_scene::{GlyphLines, Item, Kind, Node, Producer, Tables};
    use exact_uniform::Renderer;

    fn drawing(node: u32) -> Drawing {
        Drawing {
            node,
            rectangle: (10., 20., 30., 40.),
            paint: None,
            patterns: 0,
            decor: None,
            text: None,
            glyphs: None,
            font: None,
            heading: None,
            colour: None,
            roles: Default::default(),
            figure: None,
            drawn_by_role: None,
            unread: None,
            clip: Clip::Unclipped,
            within: None,
            faded: None,
        }
    }

    fn filled(node: u32) -> Drawing {
        let mut drawing = drawing(node);
        let paint = drawing.paint.get_or_insert_default();
        (paint.background_light, paint.background_dark) = (0xff0000ff, 0x00ff00ff);
        drawing
    }

    fn ahead() -> Ahead {
        let look = Look {
            scheme: Scheme::Dark,
            scale: 2.,
            by: [0.; 2],
            fill: None,
            fields: false,
            face: false,
        };
        let tiles = Tiles::new(Renderer::new(ShaderKey([0; 32]), Format::Rgba8Unorm, 1));
        Ahead {
            look,
            palette: None,
            tiles,
        }
    }

    /// What is made ahead of a page with a filled box and this.
    fn made(besides: Drawing) -> Option<Ahead> {
        ahead().show(&Snapshot::default(), &[filled(1), besides], &[])
    }

    #[cfg(exact_native)]
    fn moving_boxes() -> Tables {
        use exact_scene::{Paint, Side, Transform};

        let mut page = Tables::default();
        for node in 1..=3 {
            page.roots.push(node);
            page.items.push(Item {
                node: Node::new(node, 1, Kind::Box as u32, 0, 5., 6., 8., 8.),
                children: vec![],
            });
            let paint = Paint {
                node,
                background_light: 0xff0000ff,
                ..Default::default()
            };
            Paint::of_mut(&mut page.sides).insert(node.into(), (paint, String::new()));
            let transform = Transform {
                node,
                tx: 10.,
                ty: -3.,
                scale: 1.,
                scale_y: 1.,
                axis_z: 1.,
                angle: if node == 3 { 45. } else { 0. },
                ..Default::default()
            };
            Transform::of_mut(&mut page.sides).insert(node.into(), (transform, String::new()));
        }
        page
    }

    #[cfg(exact_native)]
    #[test]
    fn a_host_move_and_a_turn_keep_their_surfaces_at_the_limit() {
        let revision = Producer::new(1, 1)
            .unwrap()
            .next(moving_boxes())
            .unwrap()
            .unwrap();
        let mut texts = Texts::default();
        let mut scene = Snapshot::default();
        texts.apply(&mut scene, &revision).unwrap();
        let parts: QuickSet<_> = exact_painted::movers(&scene).collect();
        for required in [[3, 2, 1], [1, 3, 2]] {
            let kept = limited(&scene, parts.clone(), required, 2);
            assert_eq!(kept, QuickSet::from_iter([1, 2]));
        }
        let ordinary = limited(&scene, parts.clone(), [], 2);
        assert_eq!(ordinary, QuickSet::from_iter([1, 3]));
        for host in [1, 2] {
            let kept = limited(&scene, parts.clone(), [0, host, host], 2);
            assert_eq!(kept.len(), 2);
            let nodes: Vec<_> = kept.into_iter().collect();
            let part = Part {
                apart: &nodes,
                ..Part::default()
            };
            let rows = read(&mut texts, &scene, part).unwrap().display;
            assert_eq!(rows[host as usize - 1].unread, Some(APART));
            assert_eq!(rows[2].unread, Some(APART));
            let moved = &rows[2 - host as usize];
            assert_eq!(moved.unread, None);
            assert_eq!(moved.rectangle, (15., 3., 8., 8.));
        }
    }

    #[cfg(exact_native)]
    #[test]
    fn the_page_moves_only_plain_boxes_without_a_surface() {
        use exact_scene::Acknowledgement;

        let mut page = moving_boxes();
        let mut producer = Producer::new(1, 1).unwrap();
        let mut scene = Snapshot::default();
        let mut texts = Texts::default();
        let part = Part {
            apart: &[1],
            ..Part::default()
        };
        for (revision, tx) in [(1, 10.), (2, 20.)] {
            page.sides.transforms.get_mut(&2).unwrap().0.tx = tx;
            let next = producer.next(page.clone()).unwrap().unwrap();
            texts.apply(&mut scene, &next).unwrap();
            let rows = read(&mut texts, &scene, part).unwrap().display;
            assert_eq!(rows[0].unread, Some(APART));
            assert_eq!(rows[1].unread, None);
            assert_eq!(rows[1].rectangle, (5. + tx, 3., 8., 8.));
            assert_eq!(rows[2].unread, Some(exact_painted::TRANSFORM));
            producer
                .acknowledge(&Acknowledgement {
                    session: 1,
                    generation: 1,
                    revision,
                })
                .unwrap();
        }
    }

    #[cfg(exact_native)]
    #[test]
    fn the_page_draws_translated_siblings_in_order_as_the_group_changes() {
        use exact_scene::{Acknowledgement, ClipRect, Paint, PaintOrder, Side, Transform, flag};

        let mut page = Tables::default();
        page.roots.push(1);
        page.items.push(Item {
            node: Node::new(1, 1, Kind::Box as u32, 0, 0., 0., 16., 8.),
            children: (2..=101).collect(),
        });
        let clip = ClipRect {
            node: 1,
            x: 0.,
            y: 0.,
            width: 16.,
            height: 8.,
        };
        ClipRect::of_mut(&mut page.sides).insert(1, (clip, String::new()));
        let top = PaintOrder {
            node: 2,
            rank: 1,
            ..Default::default()
        };
        PaintOrder::of_mut(&mut page.sides).insert(2, (top, String::new()));
        for node in 2..=101 {
            page.items.push(Item {
                node: Node::new(node, 1, Kind::Box as u32, 0, 0., 0., 8., 8.),
                children: vec![],
            });
            let paint = Paint {
                node,
                background_light: 0x223344ff,
                ..Default::default()
            };
            Paint::of_mut(&mut page.sides).insert(node.into(), (paint, String::new()));
            let transform = Transform {
                node,
                tx: 10.,
                ty: 3.,
                scale: 1.,
                scale_y: 1.,
                axis_z: 1.,
                ..Default::default()
            };
            Transform::of_mut(&mut page.sides).insert(node.into(), (transform, String::new()));
        }
        let mut producer = Producer::new(1, 1).unwrap();
        let mut scene = Snapshot::default();
        let mut texts = Texts::default();
        let last = page.sides.transforms.remove(&101).unwrap();
        for (index, shared) in [false, true, true, false].into_iter().enumerate() {
            if shared {
                page.sides.transforms.insert(101, last.clone());
            } else {
                page.sides.transforms.remove(&101);
            }
            let tx = 10. + index as f32;
            page.sides.transforms.get_mut(&2).unwrap().0.tx = tx;
            let next = producer.next(page.clone()).unwrap().unwrap();
            texts.apply(&mut scene, &next).unwrap();
            let apart = surfaces(&scene, true, std::iter::empty());
            assert_eq!(apart.len(), if shared { 0 } else { 99 });
            assert_eq!(
                surfaces(&scene, false, std::iter::empty()).len(),
                99 + usize::from(shared)
            );
            assert_eq!(surfaces(&scene, true, [101].into_iter()).len(), 100);
            let nodes: Vec<_> = apart.into_iter().collect();
            let part = Part {
                apart: &nodes,
                ..Part::default()
            };
            let read = read(&mut texts, &scene, part).unwrap();
            let top = read.display.last().unwrap();
            assert_eq!(top.node, 2);
            if shared {
                assert_eq!(top.unread, None);
                assert_eq!(top.rectangle, (tx, 3., 8., 8.));
                assert_eq!(top.within, Some(1));
                assert_eq!(read.clippers[0].clip, (0., 0., 16., 8.));
            } else {
                assert_eq!(top.unread, Some(APART));
            }
            producer
                .acknowledge(&Acknowledgement {
                    session: 1,
                    generation: 1,
                    revision: index as u64 + 1,
                })
                .unwrap();
        }
        page.sides.transforms.insert(101, last);
        page.items[1].node.flags |= flag::PRESSABLE;
        let next = producer.next(page).unwrap().unwrap();
        texts.apply(&mut scene, &next).unwrap();
        assert_eq!(surfaces(&scene, true, std::iter::empty()).len(), 100);
    }

    #[test]
    fn a_first_scene_is_made_ahead_unless_it_has_letters_of_the_host() {
        let own = [(Face::of(0).index(), &[1][..])];
        let lent = [(Face::lent(0).index(), &[1][..])];
        for (runs, makes) in [(own, true), (lent, false)] {
            let mut page = Tables::default();
            page.roots.push(1);
            page.items.push(Item {
                node: Node {
                    node: 1,
                    generation: 1,
                    kind: Kind::Text as u32,
                    width: 30.,
                    height: 40.,
                    ..Node::default()
                },
                children: vec![],
            });
            let line = GlyphLines {
                node: 1,
                ..GlyphLines::default()
            };
            page.sides.glyph_lines.insert(1, (line, wire(&runs)));
            let revision = Producer::new(1, 1).unwrap().next(page).unwrap().unwrap();
            let mut first = First::read(&revision, Some(ahead())).unwrap();
            assert_eq!(first.page.display.len(), 1);
            let again = first.texts.read(&first.scene, Part::default());
            assert_eq!(again.unwrap().display, first.page.display);
            assert_eq!(first.letters.is_empty(), makes);
            assert_eq!(first.ahead.is_some(), makes);
        }
    }

    #[test]
    fn a_page_is_made_ahead_if_the_scene_has_all_of_it() {
        assert_eq!(made(filled(2)).unwrap().tiles.extent(), [20, 40, 80, 120]);
        let vector = Vector {
            site: 7,
            parts: vec![],
        };
        let vector = Drawing {
            figure: Some(Box::new(Figure::Vector(vector))),
            ..drawing(2)
        };
        assert!(made(vector).is_none());
        let apart = Drawing {
            unread: Some(APART),
            ..drawing(2)
        };
        assert!(made(apart).is_none());
    }

    #[test]
    fn a_picture_that_the_host_has_by_then_is_lacking() {
        let picture = Picture {
            kind: 0,
            source: "a".into(),
            fit: 0,
            tint: None,
            stand_in: None,
        };
        let page = made(Drawing {
            figure: Some(Box::new(Figure::Picture(picture))),
            ..drawing(2)
        });
        let screen = Size {
            width: 800,
            height: 600,
        };
        let mut pictures = Pictures::default();
        let tiles = page.unwrap().tiles;
        for has in [false, true] {
            assert_eq!(tiles.lacks(screen, [0; 2], &pictures, |_| [0; 2]), has);
            pictures.insert("a", [8, 8]);
        }
    }

    /// A line with these faces and glyphs, as the scene has it.
    fn wire(runs: &[(u32, &[u16])]) -> String {
        let runs = runs.iter().map(|&(face_index, glyphs)| exgl::ExglRun {
            face_index,
            size_bits: 16f32.to_bits(),
            glyphs: glyphs
                .iter()
                .map(|&gid| exgl::ExglGlyph {
                    gid,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        let line = exgl::ExglLine {
            runs: runs.collect(),
            ..Default::default()
        };
        let mut bytes = vec![];
        exgl::encode_v1(&[line], &mut bytes);
        exgl::encode_base64(&bytes)
    }

    #[test]
    fn a_revision_gives_each_letter_of_a_lent_font_once() {
        let own = Face::of(0).index();
        let [android, app] = [0, 1].map(|at| Face::lent(at).index());
        let mut revision = Revision::default();
        let mut write = |runs: &[(u32, &[u16])]| {
            let wire = wire(runs);
            revision.glyph_lines.push(GlyphLines {
                wire_offset: revision.utf8.len() as u32,
                wire_count: wire.len() as u32,
                ..GlyphLines::default()
            });
            revision.utf8.extend(wire.bytes());
        };
        write(&[(own, &[1, 2]), (android, &[3, 3, 4])]);
        write(&[(own, &[5])]);
        write(&[(app, &[3]), (android, &[4])]);
        let letters = lent(&revision).into_iter().map(|key| (key.face, key.glyph));
        let letters: Vec<_> = letters.collect();
        assert_eq!(letters, [(android, 3), (android, 4), (app, 3)]);
    }
}
