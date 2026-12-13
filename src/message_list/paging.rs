use std::ops::Range;

#[rustfmt::skip]
mod generated;
use generated::Paging::_default as Paging;

pub const INITIAL: usize = 48;
pub const PAGE: usize = 24;
pub const CAP: usize = 144;

fn range((start, end): (u64, u64)) -> Range<usize> {
    start as usize..end as usize
}

pub fn bounded_range(wanted: Range<usize>, total: usize) -> Range<usize> {
    range(Paging::Bound(
        wanted.start as u64,
        wanted.end as u64,
        total as u64,
        CAP as u64,
    ))
}

pub fn latest_range(total: usize) -> Range<usize> {
    range(Paging::Tail(0, total as u64, INITIAL as u64))
}

pub fn tail_range(start: usize, total: usize) -> Range<usize> {
    range(Paging::Tail(start as u64, total as u64, CAP as u64))
}

pub(super) fn target_range(target: usize, total: usize) -> Range<usize> {
    range(Paging::Seek(
        target as u64,
        total as u64,
        PAGE as u64,
        INITIAL as u64,
    ))
}

pub(super) fn next_range(
    current: &Range<usize>,
    total: usize,
    protected: Range<usize>,
    near_older: bool,
    near_newer: bool,
) -> Option<Range<usize>> {
    let next = range(Paging::Step(
        current.start as u64,
        current.end as u64,
        total as u64,
        protected.start as u64,
        protected.end as u64,
        near_older,
        near_newer,
        PAGE as u64,
        CAP as u64,
    ));
    (&next != current).then_some(next)
}
