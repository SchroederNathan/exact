//! `truncationchange` in a window that paints itself.
use super::*;

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Tell each text on screen that has not heard it whether it is cut. Returns whether one was
    /// told. If an action makes a frame due, the texts after it wait until that one shows.
    pub fn report_cuts(&mut self) -> Result<bool, String> {
        if self.stale || self.unshown.is_some() || self.awaiting_display {
            return Ok(false);
        }
        let Some(mut cuts) = self.cuts.take() else {
            return Ok(false);
        };
        let due = cuts.due(&self.engine, &self.snapshot);
        let told = !due.is_empty();
        let mut result = Ok(told);
        for (text, cut) in due {
            cuts.tell(text, cut);
            let sent = self.engine.terminal_truncation(text.0);
            if let Err(why) = sent.and_then(|()| self.settle()) {
                result = Err(why);
                break;
            }
            if self.stale {
                break;
            }
        }
        self.cuts = Some(cuts);
        result
    }
}
