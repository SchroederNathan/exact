//! The timers of a page: all of them, or the ones a selection names.
use exact_plan::TimersRow;

#[derive(Clone, Copy)]
pub(crate) struct Timers<'p> {
    pub(super) rows: &'p [TimersRow],
    pub(super) selected: Option<&'p [usize]>,
}

impl<'p> Timers<'p> {
    pub(super) fn original(&self, index: usize) -> usize {
        self.selected.map_or(index, |ids| ids[index])
    }

    pub(crate) fn indices(&self) -> std::ops::Range<usize> {
        0..self.selected.map_or(self.rows.len(), <[usize]>::len)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &'p TimersRow> + '_ {
        self.indices().map(|i| &self.rows[self.original(i)])
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.selected.is_none()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.indices().is_empty()
    }
}

impl std::ops::Index<usize> for Timers<'_> {
    type Output = TimersRow;

    fn index(&self, index: usize) -> &TimersRow {
        &self.rows[self.original(index)]
    }
}
