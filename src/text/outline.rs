//! Lists the parts of a file: types, functions, fields, imports, elements.
//! It reads by the shape of the code and never fails on unfinished code.
mod basic;
mod braces;
mod markup;
mod rules;

use super::syntax::{Highlight, Lang, Shape, Span, Tok};
use std::ops::Range;

/// Parts nested deeper than this are not listed.
const DEEPEST: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub what: &'static str,
    pub depth: usize,
    pub lines: Range<usize>,
}

/// The line without its comments; texts become empty ones.
fn bare(line: &str, spans: &[Span]) -> String {
    let mut s = String::new();
    let mut at = 0;
    for sp in spans.iter().filter(|s| matches!(s.tok, Tok::Comment | Tok::Text)) {
        s.push_str(&line[at..sp.range.start]);
        s.push_str(if sp.tok == Tok::Text { "\"\"" } else { " " });
        at = sp.range.end;
    }
    s.push_str(&line[at..]);
    s
}

pub fn outline(lang: Lang, lines: &[String], colors: &Highlight) -> Result<Vec<Part>, &'static str> {
    let bare_lines = || -> Vec<String> { lines.iter().zip(&colors.spans).map(|(l, s)| bare(l, s)).collect() };
    match lang.shape() {
        Shape::Braces if lang.name() == "CSS" => Ok(rules::read(lines, colors)),
        Shape::Braces => Ok(braces::read(lang, lines, colors)),
        Shape::Indented => Ok(indented(&bare_lines(), colors)),
        Shape::Basic => Ok(basic::read(&bare_lines())),
        Shape::Pascal => Ok(pascal(&bare_lines())),
        Shape::Markup => {
            markup::read(&lines.join("\n"), lang.name() == "HTML").ok_or("This file isn't well-formed, so its structure can't be read.")
        }
        Shape::None => Err("The structure is available for code, XML and HTML files."),
    }
}

/// The word at the start of `s`.
fn word(s: &str) -> &str {
    &s[..s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len())]
}

/// Python: the parts are nested by the space in front of them.
fn indented(lines: &[String], colors: &Highlight) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut last = 0;
    // Brackets still open, and the first of the decorators above a part.
    let mut deep = 0i32;
    let mut above: Option<usize> = None;
    for (n, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        let goes_on = deep > 0 || colors.starts_in(n) == Some(Tok::Text) || n > 0 && lines[n - 1].ends_with('\\');
        for c in t.chars() {
            match c {
                '(' | '[' | '{' => deep += 1,
                ')' | ']' | '}' => deep = (deep - 1).max(0),
                _ => {}
            }
        }
        if t.trim_end().is_empty() {
            continue;
        }
        let before = std::mem::replace(&mut last, n);
        if goes_on {
            continue;
        }
        let ind = l.len() - t.len();
        while open.last().is_some_and(|o| o.0 >= ind) {
            let (_, p) = open.pop().unwrap();
            out[p].lines.end = before + 1;
        }
        if t.starts_with('@') {
            above.get_or_insert(n);
            continue;
        }
        let head = t.strip_prefix("async ").unwrap_or(t).trim_start();
        let found = match word(head) {
            k @ ("def" | "class") => {
                let name = word(head[k.len()..].trim_start());
                let what = if k == "class" {
                    "class"
                } else if open.last().is_some_and(|o| out[o.1].what == "class") {
                    "method"
                } else {
                    "function"
                };
                (!name.is_empty()).then(|| (what, name.to_string()))
            }
            "import" | "from" if ind == 0 => Some(("import", t.trim_end().trim_start_matches("import ").to_string())),
            _ => None,
        };
        let start = above.take().unwrap_or(n);
        if let Some((what, name)) = found.filter(|_| open.len() < DEEPEST) {
            out.push(Part { name, what, depth: open.len(), lines: start..n + 1 });
            open.push((ind, out.len() - 1));
        }
    }
    for (_, p) in open {
        out[p].lines.end = last + 1;
    }
    out
}

/// Procedures, functions and types of a Pascal unit.
fn pascal(lines: &[String]) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    // The part being read, with the number of blocks still open inside it.
    let mut open: Vec<(usize, usize, bool)> = Vec::new();
    let mut body = false;
    for (n, l) in lines.iter().enumerate() {
        let low = l.to_lowercase();
        let t = low.trim();
        if word(t) == "implementation" || word(t) == "program" {
            body = true;
        }
        let head = t.strip_prefix("class ").unwrap_or(t);
        let kind = ["procedure", "function", "constructor", "destructor"]
            .iter()
            .find(|k| head.starts_with(*k) && head[k.len()..].starts_with(' '));
        let words: Vec<&str> = t.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
        // Lower case may take more or fewer bytes in some languages.
        let raw = if l.trim().len() == t.len() { l.trim() } else { t };
        if let (Some(k), true) = (kind, body) {
            let raw = &raw[t.len() - head.len() + k.len()..];
            let name = raw.trim().split(['(', ':', ';']).next().unwrap_or("").trim().to_string();
            // "forward" announces a routine whose body comes later.
            if words.contains(&"forward") || words.contains(&"external") {
                continue;
            }
            out.push(Part { name, what: "function", depth: open.len(), lines: n..n + 1 });
            open.push((out.len() - 1, 0, false));
        } else if t.contains('=')
            && !open.iter().any(|o| !o.2)
            && ["class", "record", "interface", "object"].iter().any(|k| words.iter().skip(1).any(|w| w == k))
            && !t.ends_with("class;")
        {
            let what = if words.contains(&"record") { "record" } else { "class" };
            out.push(Part { name: raw.split('=').next().unwrap_or("").trim().to_string(), what, depth: open.len(), lines: n..n + 1 });
            if !t.ends_with(");") {
                open.push((out.len() - 1, 1, true));
            }
            continue;
        }
        for w in words {
            let Some(o) = open.last_mut() else { break };
            match w {
                "begin" | "case" | "try" | "asm" if !o.2 => o.1 += 1,
                "end" => {
                    o.1 = o.1.saturating_sub(1);
                    if o.1 == 0 {
                        out[o.0].lines.end = n + 1;
                        open.pop();
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn read(lang: &str, s: &str) -> Vec<Part> {
        let l: Vec<String> = s.split('\n').map(String::from).collect();
        let lang = Lang::named(lang).unwrap();
        outline(lang, &l, &Highlight::new(lang, &l)).unwrap()
    }

    /// The parts as short lines: depth, kind, name and place.
    pub fn list(lang: &str, s: &str) -> Vec<String> {
        read(lang, s)
            .iter()
            .map(|p| format!("{}{} {} {}-{}", ".".repeat(p.depth), p.what, p.name, p.lines.start + 1, p.lines.end))
            .collect()
    }

    #[test]
    fn python() {
        let s = "import os\nfrom a import (b,\nc)\n\n@one\n@two(3)\nclass A:\n    \"\"\"Says\nsomething\n    \"\"\"\n    def f(self,\na):\n        pass\n\n    async def g(self):\n        x = [\n1]\n\nx = 1\ndef h(): pass";
        assert_eq!(
            list("Python", s),
            ["import os 1-1", "import from a import (b, 2-3", "class A 5-17", ".method f 11-13", ".method g 15-17", "function h 20-20"]
        );
    }

    #[test]
    fn pascal_units() {
        let s = "interface\ntype\n  TBox = class(TObject)\n    procedure Open;\n  end;\nimplementation\nprocedure TBox.Open;\nbegin\n  if a then begin\n    b;\n  end;\nend;\nfunction Sum(a: Integer): Integer;\nbegin\nend;";
        assert_eq!(list("Pascal", s), ["class TBox 3-5", "function TBox.Open 7-12", "function Sum 13-15"]);
        assert_eq!(list("Pascal", "= class\nimplementation\n=record").len(), 0);
    }
}
