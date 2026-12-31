//! Resource calls that stay open for more values.

use super::*;
use exact_core_data::Capability;

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    pub fn retry_actor_read(&mut self, index: usize) -> bool {
        self.settle_intents(super::turns::refresh_rows(&[index]))
            .is_ok()
    }

    pub fn open_stream_read(&mut self, cap: Capability, lossless: bool) -> bool {
        self.data_mut()
            .is_some_and(|d| d.open_stream_read(cap, lossless))
    }

    pub fn is_lossless_actor_read(&self, cap: Capability) -> bool {
        self.data().is_some_and(|d| d.is_lossless_actor_read(cap))
    }

    /// A nonempty iterator already committed its last value and its settled flags.
    pub fn finish_actor_read(&mut self, cap: Capability) -> Result<(), ActionError> {
        use exact_core::door::{CapabilityClass, Completion};
        if self.next_sample(cap).is_none_or(|n| n <= 1) {
            return Err(ActionError::MissingRouter);
        }
        let completion = Completion {
            class: CapabilityClass::Resource,
            seq: None,
        };
        self.core
            .deliver(cap.record(), completion, |_| Ok(()))
            .map_err(ActionError::Core)?;
        self.data_mut().unwrap().spent(cap, None, Ok(()));
        Ok(())
    }
}
