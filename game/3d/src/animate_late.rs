//! Loading into the reserved places of an animated producer.

use super::*;
use crate::producer::models::late::{begin, room};
use crate::{Animated, LoadRefused, ModelLoad};
use exact_game_asset::morph::{motion, MorphModel};
use exact_game_asset::{Entry, Model};
use exact_game_core::data::Hasher;
use exact_game_render_core::Renderer;

impl<L: Layer> AnimationState<L> {
    /// Clip names and lengths in ticks, in record order. A ready static model
    /// has an empty list. An absent or still loading model has none.
    pub fn clips(&self, place: Model) -> Option<Vec<(String, u32)>> {
        if !self.assets().ready(place) {
            return None;
        }
        let palettes = self.0.borrow();
        let i = palettes
            .models
            .binary_search_by_key(&place.0, |m| m.handle)
            .ok()?;
        let Some(record) = &palettes.models[i].record else {
            return Some(Vec::new());
        };
        let model = record.view();
        (0..model.clip_count())
            .map(|i| {
                let clip = model.clip(i)?;
                Some((clip.name.to_owned(), clip.length))
            })
            .collect()
    }

    /// [`ModelAssets::load`] for this producer. The model may be rigid or have a
    /// skin and animations, and morph targets where the producer draws them. A
    /// model with more nodes and joints than the producer's `rows` is refused.
    /// Playback and joint turns of the owners apply to the new model.
    pub fn load(
        &self,
        renderer: &mut Renderer,
        place: Model,
        catalogue: &[u8],
        records: Vec<(u64, Vec<u8>)>,
        bound: u32,
    ) -> Result<ModelLoad<Animated>, LoadRefused> {
        let mut found = (0, [0; 2]);
        let load = begin(
            &self.1,
            renderer,
            place,
            (catalogue, records, bound),
            |arrival, digest, bytes| {
                let admitted = self.0.borrow().turns.admit(arrival, digest, bytes);
                admitted.map_err(|(why, _)| why.into())
            },
            |at, entry, record| {
                let fits = self.0.borrow_mut().fits(record);
                // The arrival compares digests later: damage is no misfit.
                found = (
                    at,
                    fits.map_err(|why| damaged(entry, record).unwrap_or(why))?,
                );
                // The place was checked for what the catalogue says.
                if found.1 != entry.origin {
                    return Err(Refused::Unlike.into());
                }
                Ok(())
            },
        )?;
        self.0.borrow_mut().turns.replace(found.0, found.1);
        Ok(load)
    }

    /// [`ModelAssets::unload`] for this producer.
    pub fn unload(&self, renderer: &mut Renderer, place: Model) -> Result<(), LoadRefused> {
        self.1.unload(renderer, place)
    }
}

fn damaged(entry: &Entry, record: &[u8]) -> Option<LoadRefused> {
    let mut hash = Hasher::new();
    hash.bytes(record);
    (hash.finish() != entry.digest).then_some(Refused::Digest.into())
}

impl<L: Layer> Palettes<L> {
    /// Refuses a record that [`Motion::open`](crate::producer::models::Motion::open)
    /// would. Returns the morph weights and words it has.
    fn fits(&mut self, record: &[u8]) -> Result<[u32; 2], LoadRefused> {
        let model = AnimatedModel::read(motion(record)?)?;
        if model.node_count() > 0 {
            let rows = model.node_count() + model.joint_count();
            let holds = self.stride - self.turns.own_rows();
            room("rows of nodes and joints", rows, holds)?;
            self.rest(model)?;
        }
        Ok(MorphModel::read(record).map_or([0; 2], |m| [m.weight_count(), m.words()]))
    }
}
