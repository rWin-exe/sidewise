//! Compares two files part by part: which class, function or element of one
//! belongs to which of the other, wherever in the file it stands.
use super::diff::hash_text;
use super::outline::Part;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Same,
    Changed,
    OnlyLeft,
    OnlyRight,
    Moved,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub what: &'static str,
    pub depth: usize,
    pub state: State,
    pub a: Option<Range<usize>>,
    pub b: Option<Range<usize>>,
}

/// Gives any range of lines a number that is the same for the same text.
struct Texts {
    sums: Vec<u64>,
    powers: Vec<u64>,
}

const STEP: u64 = 0x9E37_79B9_7F4A_7C15;

impl Texts {
    fn new(lines: &[String]) -> Texts {
        let (mut sums, mut powers) = (vec![0u64], vec![1u64]);
        for (i, l) in lines.iter().enumerate() {
            sums.push(sums[i].wrapping_mul(STEP).wrapping_add(hash_text(l.trim()) | 1));
            powers.push(powers[i].wrapping_mul(STEP));
        }
        Texts { sums, powers }
    }

    fn of(&self, r: &Range<usize>) -> u64 {
        self.sums[r.end].wrapping_sub(self.sums[r.start].wrapping_mul(self.powers[r.len()]))
    }
}

/// One file with its parts as a tree.
struct Tree<'a> {
    parts: &'a [Part],
    texts: Texts,
    /// The parts directly inside each part; the last entry holds the outermost.
    inside: Vec<Vec<usize>>,
    partner: Vec<Option<usize>>,
}

impl<'a> Tree<'a> {
    fn new(parts: &'a [Part], lines: &[String]) -> Tree<'a> {
        let mut inside = vec![Vec::new(); parts.len() + 1];
        let mut path: Vec<usize> = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            path.truncate(p.depth);
            inside[path.last().copied().unwrap_or(parts.len())].push(i);
            path.push(i);
        }
        Tree { parts, texts: Texts::new(lines), inside, partner: vec![None; parts.len()] }
    }

    fn text(&self, i: usize) -> u64 {
        self.texts.of(&self.parts[i].lines)
    }
}

/// The name without parameters and type arguments.
fn stem(name: &str) -> &str {
    let s = name.split(['(', '<', '{']).next().unwrap_or(name).trim_end();
    if s.is_empty() { name } else { s }
}

/// Pairs parts that share a key, in the order in which they come. With
/// `alone` only those whose key is found once on both sides.
fn pair<K: std::hash::Hash + Eq>(a: &mut Tree, b: &mut Tree, (ia, ib): (&[usize], &[usize]), alone: bool, key: impl Fn(&Tree, usize) -> K) {
    let mut places: HashMap<K, (Vec<usize>, Vec<usize>)> = HashMap::new();
    for i in ia.iter().filter(|i| a.partner[**i].is_none()) {
        places.entry(key(a, *i)).or_default().0.push(*i);
    }
    for j in ib.iter().filter(|j| b.partner[**j].is_none()) {
        places.entry(key(b, *j)).or_default().1.push(*j);
    }
    for (l, r) in places.into_values() {
        if alone && (l.len(), r.len()) != (1, 1) {
            continue;
        }
        for (i, j) in l.into_iter().zip(r) {
            a.partner[i] = Some(j);
            b.partner[j] = Some(i);
        }
    }
}

/// Like `pair`, but only for parts that stand between the same neighbours.
fn pair_between<K: std::hash::Hash + Eq>(a: &mut Tree, b: &mut Tree, (ia, ib): (&[usize], &[usize]), key: impl Fn(&Tree, usize) -> K) {
    let mut free: HashMap<K, BTreeSet<usize>> = HashMap::new();
    for j in ib.iter().filter(|j| b.partner[**j].is_none()) {
        free.entry(key(b, *j)).or_default().insert(*j);
    }
    let mut above = usize::MAX;
    let mut ends = Vec::with_capacity(ia.len());
    for i in ia.iter().rev() {
        ends.push(above);
        above = a.partner[*i].unwrap_or(above);
    }
    let mut below = 0;
    for i in ia {
        let end = ends.pop().unwrap_or(usize::MAX);
        if let Some(j) = a.partner[*i] {
            below = j + 1;
        } else if let Some(set) = free.get_mut(&key(a, *i)).filter(|_| below < end) {
            if let Some(j) = set.range(below..end).next().copied() {
                set.remove(&j);
                a.partner[*i] = Some(j);
                b.partner[j] = Some(*i);
                below = j + 1;
            }
        }
    }
}

/// Which entries of `v` belong to a longest rising sequence.
fn rising(v: &[usize]) -> Vec<bool> {
    // The place of the smallest end for every length, and what comes before.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::new();
    for (i, x) in v.iter().enumerate() {
        let k = ends.partition_point(|e| v[*e] < *x);
        before.push(k.checked_sub(1).map(|k| ends[k]));
        if k == ends.len() {
            ends.push(i);
        } else {
            ends[k] = i;
        }
    }
    let mut out = vec![false; v.len()];
    let mut at = ends.last().copied();
    while let Some(i) = at {
        out[i] = true;
        at = before[i];
    }
    out
}

/// Whether two parts with different names hold mostly the same parts.
fn alike(a: &Tree, b: &Tree, i: usize, j: usize) -> bool {
    let names: HashSet<&str> = b.inside[j].iter().map(|k| stem(&b.parts[*k].name)).collect();
    let shared = a.inside[i].iter().filter(|k| names.contains(stem(&a.parts[**k].name))).count();
    shared > 0 && shared * 2 >= a.inside[i].len().max(b.inside[j].len())
}

fn match_parts(a: &mut Tree, b: &mut Tree) {
    let mut work = vec![(a.parts.len(), b.parts.len())];
    while let Some((i, j)) = work.pop() {
        let (ia, ib) = (a.inside[i].clone(), b.inside[j].clone());
        let both = (&ia[..], &ib[..]);
        // The surest signs come first: same name and text, same name, the
        // same function with other parameters, a field that became a property.
        pair(a, b, both, false, |t, i| (t.parts[i].what, t.parts[i].name.to_string(), t.text(i)));
        pair_between(a, b, both, |t, i| (t.parts[i].what, t.parts[i].name.to_string()));
        pair(a, b, both, false, |t, i| (t.parts[i].what, t.parts[i].name.to_string()));
        pair(a, b, both, true, |t, i| (t.parts[i].what, stem(&t.parts[i].name).to_string()));
        pair(a, b, both, true, |t, i| stem(&t.parts[i].name).to_string());
        // A class or namespace with a new name still holds the same parts.
        let free = |t: &Tree, l: &[usize]| -> Vec<usize> {
            l.iter().copied().filter(|i| t.partner[*i].is_none() && !t.inside[*i].is_empty()).collect()
        };
        if let ([i], [j]) = (&free(a, &ia)[..], &free(b, &ib)[..]) {
            if a.parts[*i].what == b.parts[*j].what && alike(a, b, *i, *j) {
                a.partner[*i] = Some(*j);
                b.partner[*j] = Some(*i);
            }
        }
        work.extend(ia.iter().filter_map(|i| Some((*i, a.partner[*i]?))));
    }
    // What is left may have moved into another part.
    let (ia, ib): (Vec<usize>, Vec<usize>) = ((0..a.parts.len()).collect(), (0..b.parts.len()).collect());
    pair(a, b, (&ia, &ib), true, |t, i| (t.parts[i].what, t.parts[i].name.to_string()));
}

pub fn compare(a: &[Part], b: &[Part], la: &[String], lb: &[String]) -> Result<Vec<Row>, &'static str> {
    let (mut a, mut b) = (Tree::new(a, la), Tree::new(b, lb));
    match_parts(&mut a, &mut b);
    let matched = a.partner.iter().flatten().count();
    let most = a.parts.len().max(b.parts.len());
    if most > 4 && (matched as f64) < 0.1 * most as f64 {
        return Err("Over 90% of the parts have no match, so comparing by structure makes no sense here.");
    }
    let mut rows = Vec::new();
    list(&a, &b, Some(a.parts.len()), Some(b.parts.len()), &mut rows);
    Ok(rows)
}

/// Adds the parts inside of `i` and `j`, those of the right between their
/// neighbours on the left.
fn list(a: &Tree, b: &Tree, i: Option<usize>, j: Option<usize>, rows: &mut Vec<Row>) {
    let none = Vec::new();
    let (left, right) = (i.map_or(&none, |i| &a.inside[i]), j.map_or(&none, |j| &b.inside[j]));
    // What has a partner is listed with it, also when that stands elsewhere.
    let only_right = |k: usize, rows: &mut Vec<Row>| {
        if b.partner[k].is_none() {
            let p = &b.parts[k];
            rows.push(Row {
                name: p.name.clone(),
                what: p.what,
                depth: p.depth,
                state: State::OnlyRight,
                a: None,
                b: Some(p.lines.clone()),
            });
            list(a, b, None, Some(k), rows);
        }
    };
    let here: HashMap<usize, usize> = right.iter().enumerate().map(|(n, k)| (*k, n)).collect();
    let place = |k: &usize| a.partner[*k].and_then(|p| here.get(&p).copied());
    let order: Vec<usize> = left.iter().filter_map(place).collect();
    let mut stays = rising(&order).into_iter();
    let mut next = 0;
    for k in left {
        let at = place(k);
        let in_order = at.is_some() && stays.next() == Some(true);
        if let Some(n) = at.filter(|_| in_order) {
            right.get(next..n).unwrap_or(&[]).iter().for_each(|r| only_right(*r, rows));
            next = next.max(n + 1);
        }
        let p = &a.parts[*k];
        let twin = a.partner[*k].map(|j| &b.parts[j]);
        let state = match a.partner[*k] {
            None => State::OnlyLeft,
            Some(j) if a.text(*k) != b.text(j) => State::Changed,
            Some(_) if !in_order => State::Moved,
            _ => State::Same,
        };
        let name = match twin {
            Some(t) if t.name != p.name => format!("{} → {}", p.name, t.name),
            _ => p.name.clone(),
        };
        rows.push(Row { name, what: p.what, depth: p.depth, state, a: Some(p.lines.clone()), b: twin.map(|t| t.lines.clone()) });
        // What moved here from elsewhere keeps its own parts together.
        list(a, b, Some(*k), a.partner[*k], rows);
    }
    right[next..].iter().for_each(|r| only_right(*r, rows));
}

#[cfg(test)]
mod tests {
    use super::super::outline::tests::read;
    use super::*;
    use crate::testing::random;

    fn rows(lang: &str, one: &str, two: &str) -> Vec<String> {
        let lines = |s: &str| -> Vec<String> { s.split('\n').map(String::from).collect() };
        let sign = |s: State| match s {
            State::Same => "=",
            State::Changed => "~",
            State::OnlyLeft => "-",
            State::OnlyRight => "+",
            State::Moved => ">",
        };
        let r = compare(&read(lang, one), &read(lang, two), &lines(one), &lines(two)).unwrap();
        r.iter().map(|r| format!("{}{}{}", ".".repeat(r.depth), sign(r.state), r.name)).collect()
    }

    #[test]
    fn parts_find_their_partner() {
        let one = "class A {\n  int Sum(int a) {\n    if (a) { x(); }\n    return a;\n  }\n  void Old() { }\n  void B()\n  {\n  }\n  int f;\n}\nclass C\n{\n  void Goes() { }\n}";
        let two = "class A {\n  void B()\n  {\n  }\n  int Sum(long a) {\n    return a + 1;\n  }\n  void New() { }\n  int f { get; }\n  void Goes() { }\n}\nclass C\n{\n}";
        assert_eq!(rows("C#", one, two), ["~A", ".~Sum(int a) → Sum(long a)", ".-Old()", ".=B()", ".+New()", ".~f", "~C", ".>Goes()"]);
        assert_eq!(
            rows(
                "C#",
                "class A\n{\n  void B() { }\n  void C() { }\n  void D() { }\n}",
                "class A\n{\n  void D() { }\n  void B() { }\n  void C() { }\n}"
            ),
            ["~A", ".=B()", ".=C()", ".>D()"]
        );
        // A new name for the whole changes nothing about the parts.
        assert_eq!(
            rows("C#", "namespace A\n{\n  class B { }\n  class C { }\n}", "namespace X\n{\n  class B { }\n  class C { }\n}"),
            ["~A → X", ".=B", ".=C"]
        );
    }

    /// Elements without a name are told apart by what they hold.
    #[test]
    fn elements() {
        let one = "<a>\n<i>1</i>\n<i>2</i>\n<i>3</i>\n</a>";
        let two = "<a>\n<i>0</i>\n<i>1</i>\n<i>2</i>\n<i>4</i>\n</a>";
        assert_eq!(rows("XML", one, two), ["~a", ".+i", ".=i", ".=i", ".~i"]);
    }

    #[test]
    fn sequences() {
        assert_eq!(rising(&[3, 0, 1, 4, 2]), [false, true, true, false, true]);
        assert_eq!(rising(&[]), Vec::<bool>::new());
        let t = Texts::new(&["a", " b", "a", "b ", "c"].map(String::from));
        assert!(t.of(&(0..2)) == t.of(&(2..4)) && t.of(&(0..2)) != t.of(&(1..3)) && t.of(&(1..1)) == t.of(&(4..4)));
    }

    /// Every part of both files has to be in the list exactly once.
    #[test]
    fn nothing_is_lost() {
        let mut rnd = random(4);
        for round in 0..2000 {
            let mut make = || {
                let mut depth = 0;
                let (mut parts, mut lines) = (Vec::new(), Vec::new());
                for i in 0..rnd(9) {
                    depth = if i == 0 { 0 } else { rnd(depth + 2) };
                    parts.push(Part { name: format!("n{}", rnd(5)), what: ["class", "method"][rnd(2)], depth, lines: i..i + 1 });
                    lines.push(format!("{}", rnd(3)));
                }
                (parts, lines)
            };
            let ((a, la), (b, lb)) = (make(), make());
            let Ok(rows) = compare(&a, &b, &la, &lb) else { continue };
            for (side, n) in [(0, a.len()), (1, b.len())] {
                let mut seen: Vec<usize> =
                    rows.iter().filter_map(|r| if side == 0 { r.a.clone() } else { r.b.clone() }).map(|r| r.start).collect();
                seen.sort_unstable();
                assert_eq!(seen, (0..n).collect::<Vec<_>>(), "round {round}\n{a:?}\n{b:?}");
            }
        }
    }
}
