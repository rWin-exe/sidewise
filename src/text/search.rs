//! Finding and replacing text.
use super::doc::{Doc, Pos};
use regex::{Regex, RegexBuilder};

#[derive(Clone, PartialEq, Default, Debug)]
pub struct Query {
    pub text: String,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

/// Most places that are listed; more would only cost time.
pub const MAX_HITS: usize = 100_000;

pub type Hit = (Pos, Pos);

impl Query {
    /// `None` when there is nothing to look for.
    pub fn build(&self) -> Result<Option<Regex>, String> {
        if self.text.is_empty() {
            return Ok(None);
        }
        let mut p = if self.regex { format!("(?:{})", self.text) } else { regex::escape(&self.text) };
        if self.word {
            p = format!(r"\b{p}\b");
        }
        let r = RegexBuilder::new(&p).case_insensitive(!self.case).size_limit(1 << 22).build();
        r.map(Some).map_err(|_| "This pattern isn't valid.".to_string())
    }
}

/// The matches in one line as byte ranges; matches without any text don't count.
pub fn in_line(re: &Regex, line: &str) -> Vec<std::ops::Range<usize>> {
    re.find_iter(line).map(|m| m.range()).filter(|r| !r.is_empty()).collect()
}

pub fn find_all(re: &Regex, lines: &[String]) -> Vec<Hit> {
    let mut out = Vec::new();
    for (n, l) in lines.iter().enumerate() {
        let (mut col, mut at) = (0, 0);
        for r in in_line(re, l) {
            col += l[at..r.start].chars().count();
            let from = Pos { line: n, col };
            col += l[r.clone()].chars().count();
            at = r.end;
            out.push((from, Pos { line: n, col }));
        }
        if out.len() >= MAX_HITS {
            break;
        }
    }
    out
}

/// What the match at a byte of a line is replaced with; `$1` and the like work in
/// patterns. The pattern has to see the whole line: what stands around a match
/// may decide how far it goes.
pub fn replacement(re: &Regex, q: &Query, line: &str, at: usize, with: &str) -> String {
    let mut s = String::new();
    match re.captures_at(line, at).filter(|_| q.regex) {
        Some(c) => c.expand(with, &mut s),
        None => s.push_str(with),
    }
    s
}

/// Replaces every match; returns how many there were.
pub fn replace_all(doc: &mut Doc, re: &Regex, q: &Query, with: &str) -> usize {
    let mut count = 0;
    let mut new = Vec::with_capacity(doc.lines.len());
    for l in &doc.lines {
        let mut s = String::new();
        let mut at = 0;
        for r in in_line(re, l) {
            s.push_str(&l[at..r.start]);
            s.push_str(&replacement(re, q, l, r.start, with));
            at = r.end;
            count += 1;
        }
        s.push_str(&l[at..]);
        new.push(s);
    }
    if count > 0 {
        doc.replace_lines(0..doc.lines.len(), new);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::super::doc::Enc;
    use super::*;

    #[test]
    fn finding_and_replacing() {
        let mut q = Query { text: "Straße".into(), ..Query::default() };
        let mut d = Doc::from_text("die straße\nStraßen, STRASSE\nx1 y22", Enc::Utf8, None);
        let go = |q: &Query, d: &Doc| find_all(&q.build().unwrap().unwrap(), &d.lines);
        assert_eq!(go(&q, &d), [(Pos { line: 0, col: 4 }, Pos { line: 0, col: 10 }), (Pos { line: 1, col: 0 }, Pos { line: 1, col: 6 })]);
        q.word = true;
        assert_eq!(go(&q, &d).len(), 1);
        q = Query { text: r"([a-z])(\d+)".into(), regex: true, ..Query::default() };
        assert_eq!(replace_all(&mut d, &q.build().unwrap().unwrap(), &q, "$2-$1"), 2);
        assert_eq!(d.lines[2], "1-x 22-y");
        d.undo();
        assert_eq!(d.lines[2], "x1 y22");
        // Here the letter behind a match decides about it.
        d = Doc::from_text("foobar foo", Enc::Utf8, None);
        q.text = r"(fo+)\B".into();
        assert_eq!(replace_all(&mut d, &q.build().unwrap().unwrap(), &q, "<$1>"), 2);
        assert_eq!(d.lines[0], "<foo>bar <fo>o");
        q.text = "(".into();
        assert!(q.build().is_err());
        q = Query { text: "$1.".into(), ..Query::default() };
        assert!(go(&q, &d).is_empty());
        assert_eq!(replacement(&Regex::new("o").unwrap(), &q, "foo", 1, "$0"), "$0");
        assert!(Query::default().build().unwrap().is_none());
    }
}
