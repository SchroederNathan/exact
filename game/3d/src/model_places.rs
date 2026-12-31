//! What a session drives of the reserved places, for both kinds of producer.

use super::late::{LoadRefused, ModelLoad};
use super::{ModelAssets, Moving};
use crate::animate::Layer;
use crate::AnimationState;
use exact_game_asset::Model;
use exact_game_render_core::{Loading, PlaceRefused, Places, Renderer};

impl From<LoadRefused> for PlaceRefused {
    fn from(why: LoadRefused) -> Self {
        match why {
            LoadRefused::Unreserved => Self::Unreserved,
            LoadRefused::Models(n) => Self::Models(n),
            LoadRefused::Room { what, needs, holds } => Self::Room { what, needs, holds },
            LoadRefused::Moving => Self::Moving,
            LoadRefused::Record(why) => Self::Record {
                code: why.code(),
                fix: why.fix(),
            },
            LoadRefused::Replaced => Self::Replaced,
        }
    }
}

macro_rules! loading {
    ($mode:ty; $($generic:tt)*) => {
        impl $($generic)* Loading for ModelLoad<$mode> {
            fn step(&mut self, renderer: &mut Renderer) -> Result<bool, PlaceRefused> {
                Ok(ModelLoad::<$mode>::step(self, renderer)?)
            }
        }
    };
}
loading!((););
loading!(M; <M: Moving>);

macro_rules! places {
    ($producer:ty; $($generic:tt)*) => {
        impl $($generic)* Places for $producer {
            fn load(
                &self,
                renderer: &mut Renderer,
                place: &str,
                catalogue: &[u8],
                records: Vec<(u64, Vec<u8>)>,
                bound: u32,
            ) -> Result<Box<dyn Loading>, PlaceRefused> {
                let place = Model::named(place);
                Ok(Box::new(self.load(renderer, place, catalogue, records, bound)?))
            }
            fn unload(&self, renderer: &mut Renderer, place: &str) -> Result<(), PlaceRefused> {
                Ok(self.unload(renderer, Model::named(place))?)
            }
        }
    };
}
places!(ModelAssets;);
places!(AnimationState<L>; <L: Layer>);
