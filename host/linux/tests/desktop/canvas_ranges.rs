//! A window with a drawing paints the ranges of its fields (LLP 1114.007).
use super::*;
use crate::desktop::{
    layers::tests::{alone, Hand},
    native::ink::pair_tests::{paints, types, FIELD, STATE, STYLE},
};
use std::sync::{Arc, Mutex};

/// Keeps the size of each circle that the app asks for.
struct Circles(Arc<Mutex<Vec<f64>>>);

impl DrawingSource for Circles {
    fn canvas_surfaces(&self) -> Vec<(String, usize)> {
        vec![("chart".into(), 1)]
    }

    fn query(
        &mut self,
        source: &str,
        args: &[exact_plan::Value],
    ) -> Result<exact_plan::Value, exact_data_seam::DataError> {
        ().query(source, args)
    }

    fn draw_2d(
        &mut self,
        _: &str,
        args: &[exact_plan::Value],
        context: &exact_canvas::Context2d,
        _: &exact_canvas::Frame,
    ) -> Result<bool, exact_canvas::DrawError> {
        let exact_plan::Value::Number(size) = args[0] else {
            panic!("the drawing takes a number");
        };
        context.fill_rect(0., 0., size, size);
        self.0.lock().unwrap().push(size);
        Ok(false)
    }
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_canvas_window_paints_ranges() {
    let source = format!(
        "{STYLE}component App:\n{STATE}  state size = 10\n  action grow:\n    size = size + 10\n  view:\n    column width=300 height=400:\n      canvas surface=chart(size) width=200 height=80\n      {FIELD}      button \"Grow\" press=grow\n"
    );
    let plan = contract::compile(&source).unwrap();
    let sizes = Arc::<Mutex<Vec<f64>>>::default();
    let drawn = sizes.clone();
    alone(
        "canvas::tests::ranges::seeded_canvas_window_paints_ranges",
        async move {
            let hand = Hand::opened("Grow").await;
            types(&hand, "ab ", "").await;
            assert_eq!(drawn.lock().unwrap().last(), Some(&10.));
            hand.click("1", "Grow").await;
            hand.eventually(|_| drawn.lock().unwrap().last() == Some(&20.))
                .await;
            paints(&hand, "ab ").await;
            hand.0.close();
        },
        |name| show_window(name, plan, Circles(sizes)),
    );
}
