//! Joins two versions of the same original.
//!
//! What a side changed can only be told by the original. The merged text is no
//! measure for it: it holds some of the changes already, and there the other
//! side looks as if it had changed something.
use super::diff::{Block, Region, meets};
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

/// Where lines of the original stand in the merged text. `None` when somebody
/// decided about them already, by taking a version or by writing something else.
/// `edits` leads from the original to the merged text.
fn place(o: &Range<usize>, edits: &[Block]) -> Option<Range<usize>> {
    let near = edits.partition_point(|e| e.a.end < o.start);
    let mut before = edits[..near].last();
    for e in edits[near..].iter().take_while(|e| e.a.start <= o.end) {
        let beside = e.a.end == o.start || e.a.start == o.end;
        let decided = match (o.is_empty(), e.a.is_empty()) {
            (true, true) => true,
            // Lines were added right next to the place where a side adds some:
            // most likely these ones, taken over and changed a little.
            (true, false) if beside => e.b.len() > e.a.len(),
            _ => !beside,
        };
        if decided {
            return None;
        }
        if e.a.end <= o.start {
            before = Some(e);
        }
    }
    let start = before.map_or(o.start, |e| e.b.end + o.start - e.a.end);
    Some(start..start + o.len())
}

/// Whether a comparison shows a difference at some lines of one of its sides.
fn differs(blocks: &[Block], side: impl Fn(&Block) -> &Range<usize>, lines: &Range<usize>) -> bool {
    let near = blocks.partition_point(|b| side(b).end < lines.start);
    blocks[near..].iter().take_while(|b| side(b).start <= lines.end).any(|b| !b.ignored && meets(side(b), lines))
}

/// Lists what is left to do.
///
/// `changes` are the changes both versions made to the original, `edits` leads
/// from the original to the merged text, and the last two compare the left
/// version with the merged text and the merged text with the right version.
pub fn open(changes: &[Region], edits: &[Block], left: &[Block], right: &[Block]) -> Vec<Open> {
    let one = |c: &Region| {
        let at = place(&c.r[1], edits)?;
        // What a side has in common with the merged text is there already.
        let l = c.changed[0] && differs(left, |b| &b.a, &c.r[0]);
        let r = c.changed[1] && differs(right, |b| &b.b, &c.r[2]);
        let still = if c.conflict { l && r } else { l || r };
        still.then(|| Open { at, from: [c.r[0].clone(), c.r[2].clone()], changed: c.changed, conflict: c.conflict })
    };
    changes.iter().filter(|c| !c.ignored).filter_map(one).collect()
}

/// The merged text with every open change that isn't a conflict, and how many
/// there were.
pub fn apply(open: &[Open], left: &[String], merged: &[String], right: &[String]) -> (Vec<String>, usize) {
    let (mut out, mut at, mut done) = (Vec::with_capacity(merged.len()), 0, 0);
    for o in open.iter().filter(|o| !o.conflict) {
        out.extend_from_slice(&merged[at..o.at.start]);
        out.extend_from_slice(if o.changed[0] { &left[o.from[0].clone()] } else { &right[o.from[1].clone()] });
        at = o.at.end;
        done += 1;
    }
    out.extend_from_slice(&merged[at..]);
    (out, done)
}
