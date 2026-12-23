//! Joins two versions of the same original.
//!
//! What a side changed can only be told by the original. The merged text is no
//! measure for it: it holds some of the changes already, and there the other
//! side looks as if it had changed something.
use super::diff::Region;
use super::trace::Trace;
use std::ops::Range;

/// A change to the original that the merged text doesn't hold yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    /// The lines of the merged text it belongs to. They are still the original's.
    pub at: Range<usize>,
    /// The same place in the left and in the right version.
    pub from: [Range<usize>; 2],
    /// Which of the two changed it.
    pub changed: [bool; 2],
    /// Both changed it, but not in the same way.
    pub conflict: bool,
}

/// Lists what is left to do. `changes` are the changes both versions made to the
/// original, and `trace` tells what became of its lines in the merged text.
/// Whatever was taken over or written exactly at the place of a change has decided
/// about it.
pub fn open(changes: &[Region], trace: &Trace) -> Vec<Open> {
    let one = |c: &Region| {
        Some(Open { at: trace.place(&c.r[1])?, from: [c.r[0].clone(), c.r[2].clone()], changed: c.changed, conflict: c.conflict })
    };
    changes.iter().filter(|c| !c.ignored).filter_map(one).collect()
}

/// Every open change that isn't a conflict: where it belongs in the merged text,
/// and the lines for this place.
pub fn easy<'a>(open: &[Open], left: &'a [String], right: &'a [String]) -> Vec<(Range<usize>, &'a [String])> {
    let new = |o: &Open| if o.changed[0] { &left[o.from[0].clone()] } else { &right[o.from[1].clone()] };
    open.iter().filter(|o| !o.conflict).map(|o| (o.at.clone(), new(o))).collect()
}
