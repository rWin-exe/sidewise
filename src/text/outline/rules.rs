//! Reads style sheets: every rule with the selector in front of it.
use super::{DEEPEST, Part};
use crate::text::syntax::{Highlight, Tok};

pub fn read(lines: &[String], colors: &Highlight) -> Vec<Part> {
    let mut r = Reader { out: Vec::new(), open: Vec::new(), head: String::new(), start: 0, deep: 0 };
    for (n, line) in lines.iter().enumerate() {
        let mut at = 0;
        let mut done = false;
        for sp in colors.spans[n].iter().filter(|s| matches!(s.tok, Tok::Comment | Tok::Text)) {
            done = r.code(&line[at..sp.range.start], n);
            if done {
                break;
            }
            if sp.tok == Tok::Text {
                r.sign(&line[sp.range.clone()], n);
            }
            at = sp.range.end;
        }
        if !done {
            r.code(&line[at..], n);
        }
        r.sign(" ", n);
    }
    for p in r.open.into_iter().flatten() {
        r.out[p].lines.end = lines.len();
    }
    r.out
}

struct Reader {
    out: Vec<Part>,
    /// Open brackets; `None` for one inside a name, as in `.a-#{$b}`.
    open: Vec<Option<usize>>,
    head: String,
    start: usize,
    deep: usize,
}

impl Reader {
    fn sign(&mut self, s: &str, n: usize) {
        if self.head.trim().is_empty() {
            self.head.clear();
            self.start = n;
        }
        self.head.push_str(s);
    }

    /// True when a `//` comment hides the rest of the line.
    fn code(&mut self, s: &str, n: usize) -> bool {
        for (i, c) in s.char_indices() {
            match c {
                '/' if s[i + 1..].starts_with('/') && self.deep == 0 && !s[..i].ends_with(':') => return true,
                '(' => self.deep += 1,
                ')' => self.deep = self.deep.saturating_sub(1),
                '{' if self.head.ends_with('#') => self.open.push(None),
                '{' => {
                    let depth = self.open.iter().flatten().count();
                    let name = self.head.split_whitespace().collect::<Vec<_>>().join(" ");
                    let named = !name.is_empty() && depth < DEEPEST;
                    if named {
                        self.out.push(Part { name, what: "rule", depth, lines: self.start..n + 1 });
                    }
                    self.open.push(named.then(|| self.out.len() - 1));
                    self.head.clear();
                    self.deep = 0;
                    continue;
                }
                '}' => {
                    if let Some(Some(p)) = self.open.pop() {
                        self.out[p].lines.end = n + 1;
                        self.head.clear();
                        continue;
                    }
                }
                ';' if self.deep == 0 => {
                    self.head.clear();
                    continue;
                }
                _ => {}
            }
            self.sign(c.encode_utf8(&mut [0; 4]), n);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::list;

    #[test]
    fn style_sheets() {
        let s = "@import \"a\";\nbody,\n  p > a[href=\"{\"] { color: red; b: url(data:a;b) }\n// a { b\n@media (max-width: 9px) {\n  .a-#{$b} { c: d } /* { */\n}\n.z{}";
        assert_eq!(
            list("CSS", s),
            ["rule body, p > a[href=\"{\"] 2-3", "rule @media (max-width: 9px) 5-7", ".rule .a-#{$b} 6-6", "rule .z 8-8"]
        );
    }
}
