use exact_core_engine::CoreEngine;
use exact_engine_api::Engine;

/// What the images and drawings of the applied scene show.
#[derive(Default)]
pub(crate) struct Media {
    pub images: Vec<exact_core_engine::ImageNodeRow>,
    pub drawings: Vec<exact_core_engine::VectorNodeRow>,
    /// The engine's turn when they were read.
    turn: u64,
}

impl Media {
    /// Reads the applied revision, and says whether anything changed.
    pub(crate) fn read<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &CoreEngine<D, E, R, S>,
    ) -> Result<bool, String> {
        self.turn = engine.next_turn_index();
        let (images, drawings) = engine.image_and_vector_rows()?;
        let changed = images != self.images || drawings != self.drawings;
        (self.images, self.drawings) = (images, drawings);
        Ok(changed)
    }

    /// Reads again after a turn that published no revision, as a change of a drawing alone does.
    pub(crate) fn follow<const D: bool, const E: bool, const R: bool, const S: u32>(
        media: &mut Option<Box<Self>>,
        engine: &CoreEngine<D, E, R, S>,
    ) -> Result<bool, String> {
        let Some(media) = media else { return Ok(false) };
        Ok(media.turn != engine.next_turn_index() && media.read(engine)?)
    }
}

pub(crate) fn media_for(plan: &exact_plan::Plan) -> Option<Box<Media>> {
    plan.nodes
        .iter()
        .any(|node| {
            use exact_core_plan::vocab::NodeType;
            node.node_type == NodeType::Image as u8
                || node.node_type == NodeType::Svg as u8
                // It can have a poster.
                || cfg!(feature = "videos") && node.node_type == NodeType::Video as u8
        })
        .then(Box::default)
}
