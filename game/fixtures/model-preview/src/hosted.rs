//! The mount and the shader bake use the same producers as the page.
use super::*;
use exact_game_hosted::{
    exact_game_host::{Made, Refusal, WallTime},
    HostedWorld,
};
use exact_game_web::{Adding, Origin};
use exact_gpu_device::Capabilities;

pub fn producers(renderer: &mut Renderer) {
    Preview::producers(renderer);
    reserve(&mut Adding::new(renderer)).expect("the preview fits its fixed reservation");
}

pub fn hosted(
    caps: Capabilities,
    eager: bool,
    shaders: Option<&[u8]>,
) -> Result<(HostedWorld, Uploads), Refusal> {
    let mut session = exact_game_session::Session::new(0, 0);
    if shaders.is_some() {
        session.record_shader_selections().map_err(Refusal)?;
    }
    session
        .make_with(
            || {
                Ok(Origin::of::<Preview>(
                    Preview::identity(),
                    data::encode(&Args {}),
                    1,
                    Preview::producers,
                ))
            },
            |generation, lifetime| {
                let mut renderer = Renderer::for_post(caps, generation, lifetime);
                if eager {
                    renderer.materialize_pipelines();
                }
                renderer
            },
        )
        .map_err(|why| Refusal(why.to_string()))?;
    let uploads = session
        .reserve(reserve)
        .map_err(|why| Refusal(why.to_string()))?;
    Ok((
        HostedWorld::new(session, shaders.map(<[u8]>::to_vec))?,
        uploads,
    ))
}

pub fn apple_world(
    _: &str,
    kept: Option<&[u8]>,
    at: WallTime,
    sides: exact_apple_world::Sides,
) -> Result<Made<exact_apple_world::AppleDeviceEvent>, Refusal> {
    let (mut world, uploads) = hosted(sides.capabilities, false, sides.shaders)?;
    sides.install_models(&mut world, uploads)?;
    exact_apple_world::RenderedWorld::from_hosted(world, sides, kept, at)
}
