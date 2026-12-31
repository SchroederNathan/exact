//! The controls that the host draws: a checkbox, a switch, a slider, a progress bar, and what is in the
//! box of a `select` or of an input that a picker fills. The box itself is drawn as any other, and what is
//! in it is a picture that the host draws when it looks different (LLP 1172.023.007 D16).
use crate::fields::Fields;
use exact_painted::Drawing;
use exact_scene::Kind;
use exact_uniform::{Bytes, Image, Pictures, RasterKey};

#[derive(Default)]
pub struct Controls {
    faces: Fields,
    /// Those that show and have no picture, and whether the host was just asked for some.
    wanted: Vec<u32>,
    asked: bool,
}

/// Whether the host draws what is in the box of it. A text field is a view.
pub fn is_control(drawing: &Drawing) -> bool {
    let role = drawing.drawn_by_role.map(|control| control.role);
    role.is_some_and(|role| role != Kind::Field.role())
}

impl Controls {
    /// Puts its box and a picture in the place of each control. The host draws all of `moved`, the box
    /// that a surface of its own is for.
    pub fn show(
        &mut self,
        display: &mut Vec<Drawing>,
        moved: u32,
        (scale, by): (f32, [f32; 2]),
        pictures: &mut Pictures,
    ) {
        for drawing in std::mem::take(display) {
            if !is_control(&drawing) {
                display.push(drawing);
            } else if drawing.node != moved {
                let face = Drawing {
                    // No press or pointer changes it, as those change the box.
                    node: 0,
                    ..self.faces.face(&drawing, (scale, by), pictures)
                };
                display.push(Drawing {
                    drawn_by_role: None,
                    text: None,
                    glyphs: None,
                    figure: None,
                    ..drawing
                });
                display.push(face);
            }
        }
    }

    /// Takes what a surface shows.
    pub fn place(&mut self, surface: u32, images: &[Image]) {
        self.faces.place(surface, images);
    }

    pub fn holds(&self, node: u32) -> bool {
        self.faces.holds(node)
    }

    /// Takes a picture of one. Whether what shows it is to be lowered again.
    pub fn draw(
        &mut self,
        node: u32,
        size: [u32; 2],
        pixels: Vec<u8>,
        pictures: &mut Pictures,
    ) -> bool {
        self.faces.draw(node, size, pixels, pictures)
    }

    /// Gives a surface the pixels of those that it shows.
    pub fn give(&mut self, surface: u32, to: impl FnMut(RasterKey, Bytes)) {
        self.faces.give(surface, to);
    }

    /// Asks the host for a picture that a surface wants. Whether it is of a control.
    pub fn want(&mut self, key: &RasterKey) -> bool {
        let node = self.faces.of(key);
        self.wanted.extend(node);
        node.is_some()
    }

    /// Whether the host was asked for some since the last call.
    pub fn was_asked(&mut self) -> bool {
        std::mem::take(&mut self.asked)
    }

    /// Whether the host is to draw some before a frame shows. It is asked once for each frame.
    pub fn waits(&mut self) -> bool {
        !self.was_asked() && self.wants()
    }

    pub fn wants(&self) -> bool {
        !self.wanted.is_empty()
    }

    /// Gives the nodes of those that the host is to draw.
    pub fn take_wanted(&mut self) -> Vec<u32> {
        self.asked = true;
        self.wanted.sort_unstable();
        self.wanted.dedup();
        std::mem::take(&mut self.wanted)
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Forgets those that the scene has no more, and gives the numbers of their pictures and of those that
    /// others took the place of.
    pub fn end(&mut self, stays: impl Fn(u32) -> bool, pictures: &mut Pictures) -> Vec<u32> {
        self.faces.keep(stays, pictures);
        self.faces.take_ended()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::{Looks, tests::drawing};
    use exact_painted::RoleDrawing;
    use exact_scene::Paint;
    use exact_uniform::{Item, Manner, Page, Scheme, Vectors, lower_rest};

    const SWITCH: u32 = 7;
    const TEXT_FIELD: u32 = 8;

    fn control(node: u32, kind: Kind) -> Drawing {
        let role = RoleDrawing {
            role: kind.role(),
            flags: 0,
        };
        let paint = Paint {
            node,
            background_light: 0x0102_03ff,
            ..Paint::default()
        };
        Drawing {
            drawn_by_role: Some(role),
            text: Some("On".into()),
            rectangle: (4.2, 8.4, 52., 32.),
            ..drawing(node, Some(paint))
        }
    }

    /// The page of a dialog that is not on a whole pixel, for the surface `top`.
    fn lowered(
        controls: &mut Controls,
        pictures: &mut Pictures,
        looks: &Looks,
        top: u32,
    ) -> (Page, Vec<String>) {
        let mut display = vec![
            control(SWITCH, Kind::Switch),
            control(TEXT_FIELD, Kind::Field),
        ];
        let (scale, by) = (2.625, [-0.3, 11.7]);
        controls.show(&mut display, top, (scale, by), pictures);
        let manner = Manner {
            scheme: Scheme::Light,
            scale,
            by,
            looks: looks.all(),
            lines: &[],
            colours: Default::default(),
        };
        let (page, refused) = lower_rest(&display, &[], pictures, &Vectors::default(), manner);
        controls.place(top, &page.images);
        (looks.show(page), refused)
    }

    #[test]
    fn a_control_is_its_box_and_a_picture_that_the_host_draws() {
        let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
        let looks = Looks::default();
        let (page, refused) = lowered(&mut controls, &mut pictures, &looks, 0);
        assert_eq!(refused, [""; 0]);
        assert!(matches!(page.items[..], [Item::Quad(_), Item::Image(_)]));
        assert!(controls.holds(SWITCH));
        let key = page.images[0].key;
        assert_eq!(key, RasterKey::whole(key.picture, [137, 84]));

        assert!(controls.want(&key) && controls.want(&key));
        assert!(!controls.want(&RasterKey::whole(key.picture + 1, [1; 2])));
        assert!(controls.waits(), "The frame waits for the host");
        assert_eq!(controls.take_wanted(), [SWITCH]);
        assert!(!controls.draw(SWITCH, key.size, vec![1; 137 * 84 * 4], &mut pictures));
        controls.give(1, |_, _| panic!("It shows on another surface"));
        let mut given = vec![];
        controls.give(0, |key, _| given.push(key));
        assert_eq!(given, [key]);

        controls.want(&key);
        controls.take_wanted();
        controls.want(&key);
        assert!(
            !controls.waits(),
            "One that the host cannot draw holds up nothing"
        );

        assert!(controls.draw(SWITCH, key.size, vec![2; 137 * 84 * 4], &mut pictures));
        assert_eq!(controls.end(|_| true, &mut pictures), [key.picture]);
        assert_eq!(controls.end(|_| false, &mut pictures).len(), 1);
        assert!(controls.is_empty() && !controls.holds(SWITCH));
    }

    #[test]
    fn a_pointer_changes_the_box_of_a_control_and_not_its_picture() {
        let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
        let red = 0xffff_0000_u32 as i32;
        let looks = Looks::read(&[SWITCH as i32, 1, red, 0, 0, 0, 0, 0]);
        let (page, _) = lowered(&mut controls, &mut pictures, &looks, 0);
        assert!(matches!(page.items[..], [Item::Quad(_), Item::Image(_)]));
        assert_eq!(page.quads[0].colour, [255, 0, 0, 255]);
    }

    #[test]
    fn the_host_draws_all_of_a_control_that_moves() {
        let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
        let looks = Looks::default();
        let (page, refused) = lowered(&mut controls, &mut pictures, &looks, SWITCH);
        assert_eq!((page.items.len(), refused), (0, vec![]));
    }
}
