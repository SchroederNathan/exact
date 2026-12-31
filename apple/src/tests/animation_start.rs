//! `-exact-animation-start-time` on the presenter's clock (LLP 1055.003).
use super::*;

#[test]
fn a_start_time_in_the_opening_direct_session() {
    let source = "keyframes fade:\n  from opacity=0\n  to opacity=1\ncomponent App:\n  view:\n    column:\n      box animation=\"fade 1s linear both\" -exact-animation-start-time=250\n      box animation=\"fade 1s linear both\"\n";
    let host = exact_core_engine::HostInputs {
        viewport: host_viewport(390., 700., 17.),
        platform: Box::new(StyledFixed),
        column: exact_core_plan::StyleColumn::Ios,
    };
    let mut links = exact_core_link::dynamic(host.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    let plan = contract::compile(source).unwrap();
    let engine = CoreEngine::selected(&plan, 1, host, links).unwrap();
    let mut session = Session::prepared::<false>(engine).unwrap();
    // The device has run for longer than the row can count.
    let origin = 2_f64.powi(32) + 1_000.5;
    session.commit_uptime_anchor(origin);
    session.engine().unwrap().open("/").unwrap();
    let starts = presented(&mut session).keyframe_anims;
    let starts: Vec<_> = starts.iter().map(|row| row.start).collect();
    let raw = std::ptr::from_mut(&mut session).cast();
    assert_eq!(unsafe { exact_session_clock_origin(raw) }, origin);
    assert_eq!(starts, [250, 0]);
}
