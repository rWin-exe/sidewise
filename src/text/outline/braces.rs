//! Reads languages with curly brackets: types, functions, fields, imports.
//!
//! The text is cut into words. Everything up to a `;`, a `{` or, in some
//! languages, the end of a line is one statement, and its first words tell
//! what it declares. Statements inside functions are mostly passed over.
use super::{DEEPEST, Part};
use crate::text::syntax::{Highlight, Lang, Tok};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Sharp,
    C,
    Go,
    /// Also Kotlin, Scala and Groovy.
    Java,
    /// JavaScript, TypeScript and Dart.
    Script,
    Php,
    Rust,
    Swift,
}
use Family::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Is {
    Name,
    Text,
    Mark,
    /// `#define` and `#include` lines, which stand for themselves.
    Macro,
    Include,
}

#[derive(Clone, Copy, Debug)]
struct Word<'a> {
    s: &'a str,
    is: Is,
    line: usize,
    last: usize,
    /// Whether there is space in front of it.
    gap: bool,
}

const MARKS: [&str; 24] = [
    "...", "=>", "->", "::", "==", "!=", "<=", ">=", "&&", "||", "??", "?.", "+=", "-=", "*=", "/=", "|=", "&=", "^=", "%=", "++", "--",
    ":=", "<-",
];

/// What stands for a pair of curly brackets inside a statement.
const PAIR: &str = "{}";

struct Cutter<'a> {
    family: Family,
    out: Vec<Word<'a>>,
    gap: bool,
    /// Outside of `<?php … ?>` there is no code.
    code: bool,
    /// Open brackets of all kinds.
    level: i64,
}

impl<'a> Cutter<'a> {
    fn push(&mut self, s: &'a str, is: Is, line: usize) {
        match s {
            "(" | "[" | "{" => self.level += 1,
            ")" | "]" | "}" => self.level -= 1,
            _ => {}
        }
        self.out.push(Word { s, is, line, last: line, gap: std::mem::replace(&mut self.gap, false) });
    }

    fn cut(&mut self, s: &'a str, line: usize) {
        let named = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        let mut i = 0;
        while let Some(c) = s[i..].chars().next() {
            let rest = &s[i..];
            if !self.code {
                let Some(p) = rest.find("<?") else { return };
                i += p + 2;
                i += ["php", "="].iter().find(|k| s[i..].starts_with(**k)).map_or(0, |k| k.len());
                self.code = true;
                continue;
            }
            if c.is_whitespace() {
                self.gap = true;
                i += c.len_utf8();
                continue;
            }
            if self.family == Php && rest.starts_with("?>") {
                self.push(";", Is::Mark, line);
                self.code = false;
                i += 2;
                continue;
            }
            let private = c == '#' && self.family == Script;
            let lifetime = c == '\'' && self.family == Rust;
            let len = if named(c) || private || lifetime {
                let from = if named(c) { 0 } else { 1 };
                from + rest[from..].find(|c| !named(c)).unwrap_or(rest.len() - from)
            } else {
                MARKS.iter().find(|m| rest.starts_with(**m)).map_or(c.len_utf8(), |m| m.len())
            };
            let is = if (named(c) && !c.is_ascii_digit()) || (private && len > 1) { Is::Name } else { Is::Mark };
            self.push(&rest[..len], is, line);
            i += len;
        }
    }
}

/// Objective-C lines that start with "@" and hold nothing to list.
const AT: [&str; 14] = [
    "interface",
    "implementation",
    "protocol",
    "end",
    "property",
    "class",
    "import",
    "synthesize",
    "dynamic",
    "optional",
    "required",
    "public",
    "private",
    "protected",
];

fn words<'a>(family: Family, lines: &'a [String], colors: &Highlight) -> Vec<Word<'a>> {
    let code = family != Php || !lines.iter().any(|l| l.contains("<?"));
    let mut c = Cutter { family, out: Vec::new(), gap: true, code, level: 0 };
    // The open `#if`s with the brackets open at each, and the one being
    // skipped: either it is never true, or its other branch was read already.
    let mut ifs: Vec<i64> = Vec::new();
    let mut skip: Option<(usize, bool)> = None;
    let mut goes_on = false;
    for (n, line) in lines.iter().enumerate() {
        let inside = colors.starts_in(n);
        let t = line.trim_start();
        if goes_on {
            goes_on = line.trim_end().ends_with('\\');
            if let Some(w) = c.out.last_mut().filter(|w| w.is == Is::Macro && skip.is_none()) {
                w.last = n;
            }
            continue;
        }
        if matches!(family, C | Sharp) && inside.is_none() && t.starts_with('#') {
            goes_on = family == C && line.trim_end().ends_with('\\');
            let d = t[1..].trim_start();
            let key = super::word(d);
            let rest = d[key.len()..].trim();
            let this = ifs.len();
            match key {
                "if" | "ifdef" | "ifndef" => {
                    ifs.push(c.level);
                    if skip.is_none() && key == "if" && matches!(rest, "0" | "false") {
                        skip = Some((ifs.len(), true));
                    }
                }
                "else" | "elif" => match skip {
                    Some((k, true)) if k == this => skip = None,
                    // Brackets opened in one branch are opened in the other, too.
                    None if ifs.last().is_some_and(|l| *l != c.level) => skip = Some((this, false)),
                    _ => {}
                },
                "endif" => {
                    if skip.is_some_and(|s| s.0 == this) {
                        skip = None;
                    }
                    ifs.pop();
                }
                "define" if skip.is_none() && family == C => c.push(super::word(rest), Is::Macro, n),
                "include" | "import" if skip.is_none() && family == C => {
                    let end = rest.get(1..).and_then(|r| r.find(['>', '"'])).map_or(rest.len(), |p| p + 2);
                    c.push(&rest[..end], Is::Include, n);
                }
                _ => {}
            }
            continue;
        }
        if skip.is_some() {
            continue;
        }
        if family == C && inside.is_none() && t.starts_with('@') && AT.contains(&super::word(&t[1..])) {
            if line.trim_end().ends_with('{') {
                c.push("{", Is::Mark, n);
            }
            continue;
        }
        c.gap = true;
        let mut at = 0;
        for sp in colors.spans[n].iter().filter(|s| matches!(s.tok, Tok::Comment | Tok::Text)) {
            c.cut(&line[at..sp.range.start], n);
            at = sp.range.end;
            if sp.tok == Tok::Comment {
                c.gap = true;
            } else if inside == Some(Tok::Text) && sp.range.start == 0 {
                c.out.iter_mut().last().into_iter().for_each(|w| w.last = n);
                c.gap = false;
            } else if c.code {
                c.push(&line[sp.range.clone()], Is::Text, n);
            }
        }
        c.cut(&line[at..], n);
    }
    c.out
}

/// The place behind the bracket that closes the one at `i`.
fn past(h: &[Word], i: usize) -> usize {
    let mut deep = 0;
    for (k, w) in h.iter().enumerate().skip(i) {
        match w.s {
            "(" | "[" | "{" => deep += 1,
            ")" | "]" | "}" => {
                deep -= 1;
                if deep <= 0 {
                    return k + 1;
                }
            }
            _ => {}
        }
    }
    h.len()
}

/// The place behind `<…>` at `i`, when it looks like type arguments.
fn past_types(h: &[Word], i: usize) -> Option<usize> {
    let mut deep = 0;
    let mut k = i;
    while k < h.len().min(i + 500) {
        match h[k].s {
            "<" => deep += 1,
            ">" => {
                deep -= 1;
                if deep == 0 {
                    return Some(k + 1);
                }
            }
            "(" | "[" | "{" => {
                k = past(h, k);
                continue;
            }
            ")" | "]" | "}" | ";" | "&&" | "||" => return None,
            _ => {}
        }
        k += 1;
    }
    None
}

/// The first of these marks that is not inside brackets.
fn find(h: &[Word], marks: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < h.len() {
        match h[i].s {
            s if marks.contains(&s) => return Some(i),
            "(" | "[" => i = past(h, i),
            "<" => i = past_types(h, i).unwrap_or(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// The words as one line, spaced as they were.
fn text(h: &[Word]) -> String {
    let mut s = String::new();
    for (i, w) in h.iter().enumerate() {
        if i > 0 && w.gap && !matches!(h[i - 1].s, "(" | "[") && !matches!(w.s, ")" | "]" | ",") {
            s.push(' ');
        }
        s.push_str(w.s);
    }
    s
}

/// A name in capitals, as macros have.
fn loud(w: &Word) -> bool {
    w.is == Is::Name && !w.s.contains(|c: char| c.is_lowercase())
}

fn joint(s: &str) -> bool {
    matches!(s, "." | "::" | "\\" | "~")
}

/// The end of a name such as `a.b::c` that starts at `i`.
fn chain(h: &[Word], i: usize) -> usize {
    let mut k = i;
    while k < h.len() && h[k].is == Is::Name {
        k += 1;
        if !(h.get(k).is_some_and(|w| joint(w.s)) && h.get(k + 1).is_some_and(|w| w.is == Is::Name)) {
            break;
        }
        k += 1;
    }
    k
}

/// Words that may come in front of a declaration in one of the languages.
const BEFORE: &[&str] = &[
    "abstract",
    "actual",
    "annotation",
    "async",
    "case",
    "companion",
    "consteval",
    "constexpr",
    "constinit",
    "convenience",
    "crossinline",
    "data",
    "declare",
    "default",
    "dynamic",
    "expect",
    "explicit",
    "export",
    "extern",
    "external",
    "file",
    "fileprivate",
    "final",
    "fixed",
    "implicit",
    "indirect",
    "infix",
    "inline",
    "inner",
    "internal",
    "lateinit",
    "lazy",
    "mutable",
    "mutating",
    "native",
    "new",
    "nonisolated",
    "nonmutating",
    "open",
    "optional",
    "override",
    "partial",
    "private",
    "protected",
    "pub",
    "public",
    "readonly",
    "ref",
    "register",
    "required",
    "sealed",
    "static",
    "strictfp",
    "suspend",
    "synchronized",
    "tailrec",
    "thread_local",
    "transient",
    "unowned",
    "unsafe",
    "value",
    "virtual",
    "volatile",
    "weak",
    "auto",
];

/// Words in front of a bracket that never are the name of a function.
const CONTROL: [&str; 24] = [
    "if",
    "for",
    "foreach",
    "while",
    "switch",
    "catch",
    "return",
    "using",
    "lock",
    "match",
    "when",
    "with",
    "synchronized",
    "guard",
    "elseif",
    "else",
    "do",
    "try",
    "unless",
    "until",
    "throw",
    "sizeof",
    "function",
    "func",
];

/// C words that take brackets without being a function.
const EXTRAS: [&str; 6] = ["__attribute__", "__declspec", "alignas", "decltype", "noexcept", "throw"];

/// Where a statement stands, which decides what it may declare.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Top,
    Type,
    Code,
    /// An object or list written out, `{ a: 1, b() {} }`.
    Data,
    /// The names of an enumeration, which are not listed.
    Names,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shut {
    Brace,
    Bracket,
    /// Lasts to the end of the file, like `namespace A;`.
    Never,
}

struct Body<'a> {
    place: Place,
    owner: Option<usize>,
    shut: Shut,
    /// The statement in front of it goes on behind it.
    goes_on: bool,
    /// Whether there is space in front of its bracket.
    gap: bool,
    /// The word in front of a Go group: `const ( … )`.
    lead: Option<Word<'a>>,
    /// The statement being read, and what is known about it.
    head: Vec<Word<'a>>,
    listed: Vec<usize>,
    deep: usize,
    angle: i32,
    tried: bool,
    typed: bool,
}

type Found = (&'static str, String);

/// What a curly bracket opens.
struct Opens {
    new: Option<Found>,
    place: Place,
    goes_on: bool,
    typed: bool,
}

struct Reader<'a> {
    family: Family,
    /// The end of a line may end a statement.
    breaks: bool,
    out: Vec<Part>,
    bodies: Vec<Body<'a>>,
    last: usize,
}

pub fn read(lang: Lang, lines: &[String], colors: &Highlight) -> Vec<Part> {
    let family = match lang.name() {
        "C#" => Sharp,
        "Go" => Go,
        "Java" => Java,
        "JavaScript" => Script,
        "PHP" => Php,
        "Rust" => Rust,
        "Swift" => Swift,
        _ => C,
    };
    let words = words(family, lines, colors);
    // Kotlin and Scala end statements with the line, Java doesn't.
    let breaks = match family {
        Go | Script | Swift => true,
        Java => words.windows(2).any(|w| matches!(w[0].s, "fun" | "val" | "def") && w[1].is == Is::Name),
        _ => false,
    };
    let mut r = Reader { family, breaks, out: Vec::new(), bodies: vec![Body::new(Place::Top, None, Shut::Brace)], last: 0 };
    for (i, w) in words.iter().enumerate() {
        if r.breaks && w.line > r.last && r.ended(w) {
            r.finish();
        }
        r.word(*w, words.get(i + 1));
        r.last = w.last;
    }
    r.finish();
    let end = r.last + 1;
    for p in r.bodies.iter().filter_map(|b| b.owner) {
        r.out[p].lines.end = end;
    }
    r.out
}

impl<'a> Body<'a> {
    fn new(place: Place, owner: Option<usize>, shut: Shut) -> Body<'a> {
        Body {
            place,
            owner,
            shut,
            goes_on: false,
            gap: false,
            lead: None,
            head: Vec::new(),
            listed: Vec::new(),
            deep: 0,
            angle: 0,
            tried: false,
            typed: false,
        }
    }

    fn clear(&mut self) {
        self.head.clear();
        self.listed.clear();
        (self.deep, self.angle, self.tried, self.typed) = (0, 0, false, false);
    }

    fn push(&mut self, w: Word<'a>) {
        self.head.push(w);
    }
}

impl<'a> Reader<'a> {
    fn now(&mut self) -> &mut Body<'a> {
        self.bodies.last_mut().unwrap()
    }

    fn add(&mut self, (what, name): Found, lines: Range<usize>) -> Option<usize> {
        let depth = self.bodies.iter().filter(|b| b.owner.is_some()).count();
        if depth >= DEEPEST || name.is_empty() {
            return None;
        }
        self.out.push(Part { name, what, depth, lines });
        Some(self.out.len() - 1)
    }

    /// Whether the statement can't go on in the line that starts with `w`.
    fn ended(&mut self, w: &Word) -> bool {
        let breaks_all = self.family != Java;
        let now = self.bodies.last().unwrap();
        let Some(last) = now.head.last().filter(|_| now.deep == 0) else { return false };
        let open = last.is == Is::Mark
            && !matches!(last.s, ")" | "]" | PAIR | ">" | "!" | "?" | "++" | "--" | "*")
            && !last.s.starts_with(|c: char| c.is_ascii_digit());
        let more = matches!(
            w.s,
            "." | "?."
                | "?"
                | ":"
                | "="
                | "=>"
                | "->"
                | "{"
                | "|"
                | "&"
                | "+"
                | "-"
                | "/"
                | "%"
                | "||"
                | "&&"
                | "??"
                | ")"
                | "]"
                | ","
                | "extends"
                | "implements"
                | "where"
                | "throws"
                | "by"
        ) || w.s == "with" && self.family == Java;
        let h = self.strip(&now.head);
        !open
            && !more
            && !h.is_empty()
            && (breaks_all
                || matches!(
                    h[0].s,
                    "val"
                        | "var"
                        | "fun"
                        | "def"
                        | "import"
                        | "package"
                        | "class"
                        | "object"
                        | "interface"
                        | "trait"
                        | "type"
                        | "typealias"
                        | "get"
                        | "set"
                ))
    }

    fn word(&mut self, w: Word<'a>, next: Option<&Word>) {
        if matches!(w.is, Is::Macro | Is::Include) {
            let what = if w.is == Is::Macro { "macro" } else { "import" };
            self.add((what, w.s.to_string()), w.line..w.last + 1);
            return;
        }
        let family = self.family;
        let comma = w.s == "," && self.comma();
        let now = self.now();
        match w.s {
            "(" if family == Go && now.head.len() == 1 && matches!(now.head[0].s, "import" | "const" | "var" | "type") => {
                let lead = now.head[0];
                let mut b = Body::new(Place::Top, None, Shut::Bracket);
                b.lead = Some(lead);
                self.bodies.push(b);
            }
            ")" if now.deep == 0 && now.shut == Shut::Bracket => {
                self.finish();
                self.bodies.pop();
                self.now().clear();
            }
            "(" | "[" => {
                now.deep += 1;
                now.push(w);
            }
            ")" | "]" => {
                now.deep = now.deep.saturating_sub(1);
                now.push(w);
            }
            "{" => self.open(w),
            "}" => self.close(w, next),
            ";" if now.deep == 0 => {
                self.last = w.last;
                self.finish();
                let now = self.now();
                if family == Java && now.place == Place::Names {
                    now.place = Place::Type;
                }
            }
            "," if comma => self.finish(),
            ":" if family == C
                && now.place == Place::Type
                && now.deep == 0
                && now
                    .head
                    .last()
                    .is_some_and(|l| matches!(l.s, "public" | "private" | "protected" | "signals" | "slots" | "Q_SIGNALS" | "Q_SLOTS")) =>
            {
                now.clear();
            }
            _ => {
                match w.s {
                    "<" => now.angle += 1,
                    ">" => now.angle -= 1,
                    _ => {}
                }
                now.push(w);
            }
        }
    }

    /// Whether a comma ends the statement here.
    fn comma(&self) -> bool {
        let now = self.bodies.last().unwrap();
        match now.place {
            _ if now.deep > 0 => false,
            Place::Data | Place::Names => true,
            Place::Type if self.family == Script => now.angle <= 0,
            Place::Type if self.family == Rust => now.angle <= 0 && self.strip(&now.head).get(1).is_some_and(|w| w.s == ":"),
            // The rows of a table; a long one would be read again and again.
            Place::Code => now.listed.is_empty() && now.head.last().is_some_and(|w| w.s == PAIR),
            _ => false,
        }
    }

    /// The statement without attributes and words such as "public".
    fn strip<'h>(&self, h: &'h [Word<'a>]) -> &'h [Word<'a>] {
        let mut h = h;
        while let Some(w) = h.first() {
            let next = h.get(1);
            let named = next.is_some_and(|n| n.is == Is::Name);
            let skip = match w.s {
                "[" if matches!(self.family, Sharp | C) => past(h, 0),
                "#" if self.family == Rust => {
                    let from = if next.is_some_and(|n| n.s == "!") { 2 } else { 1 };
                    if h.get(from).is_some_and(|w| w.s == "[") { past(h, from) } else { 1 }
                }
                "@" if named && next.unwrap().s != "interface" => {
                    let mut k = chain(h, 1);
                    if h.get(k).is_some_and(|w| w.s == ":") {
                        k = chain(h, k + 1);
                    }
                    if h.get(k).is_some_and(|w| w.s == "(" && !w.gap) { past(h, k) } else { k }
                }
                "template" if self.family == C && next.is_some_and(|n| n.s == "<") => past_types(h, 1).unwrap_or(h.len()),
                "extern" if next.is_some_and(|n| n.is == Is::Text) => 2,
                _ if self.family == C && loud(w) => {
                    // Macros of their own: `QT_BEGIN_NAMESPACE DECLARE(a) class B`
                    let mut end = 0;
                    while h.get(end).is_some_and(loud) {
                        end += 1;
                        if h.get(end).is_some_and(|n| n.s == "(") {
                            end = past(h, end);
                        }
                    }
                    let keys = [
                        "struct",
                        "class",
                        "union",
                        "enum",
                        "typedef",
                        "namespace",
                        "template",
                        "extern",
                        "static",
                        "inline",
                        "using",
                        "const",
                        "constexpr",
                    ];
                    if h.get(end).is_some_and(|n| keys.contains(&n.s)) { end } else { 0 }
                }
                // pub(crate), private(set)
                "pub" | "private" | "fileprivate" | "internal"
                    if matches!(self.family, Rust | Swift) && next.is_some_and(|n| n.s == "(") =>
                {
                    past(h, 1)
                }
                "class" if self.family == Swift && next.is_some_and(|n| matches!(n.s, "func" | "var" | "let")) => 1,
                "fun" if next.is_some_and(|n| n.s == "interface") => 1,
                "const" if matches!(self.family, Sharp | C) && next.is_some() => 1,
                "const" if next.is_some_and(|n| matches!(n.s, "fn" | "unsafe" | "async" | "extern" | "enum")) => 1,
                "static" if self.family == Rust && !next.is_some_and(|n| n.s == "fn") => 0,
                "auto" if self.family != C => 0,
                "case" if !next.is_some_and(|n| matches!(n.s, "class" | "object")) => 0,
                "operator" if self.family == Java && named => 1,
                "default" if self.family == C => 0,
                s if BEFORE.contains(&s) => {
                    let ok = named
                        || next.is_some_and(|n| {
                            n.is == Is::Text
                                || matches!(n.s, "*" | "[" | "@" | "#" | "~" | "&" | "::")
                                || n.s == "(" && self.family == Sharp
                                || n.s == "<" && self.family == Java
                        });
                    ok as usize
                }
                _ => 0,
            };
            if skip == 0 {
                break;
            }
            h = &h[skip.min(h.len())..];
        }
        h
    }

    /// `import { a, b } from …`: here the brackets hold names only.
    fn importing(&self, h: &[Word<'a>]) -> bool {
        let h = self.strip(h);
        let key = match self.family {
            Rust | Php => "use",
            Script => "import",
            _ => return false,
        };
        h.first().is_some_and(|w| w.s == key) && !h.get(1).is_some_and(|w| w.s == "(")
    }

    /// Ends the statement and lists what it declared.
    fn finish(&mut self) {
        let end = self.last + 1;
        let now = self.now();
        let head = std::mem::take(&mut now.head);
        let (mut listed, typed, place, lead) = (std::mem::take(&mut now.listed), now.typed, now.place, now.lead);
        let whole = now.deep == 0;
        now.clear();
        if head.is_empty() {
            return;
        }
        let h = self.strip(&head);
        if typed {
            self.name_behind(&head, &listed);
        } else if whole
            && matches!(self.family, Sharp | Php)
            && place == Place::Top
            && h.first().is_some_and(|w| w.s == "namespace")
            && h.len() > 1
        {
            // It holds for the rest of the file, or until the next one.
            if self.bodies.last().unwrap().shut == Shut::Never {
                let b = self.bodies.pop().unwrap();
                b.owner.into_iter().for_each(|p| self.out[p].lines.end = head[0].line);
            }
            let owner = self.add(("namespace", text(&h[1..])), head[0].line..end);
            self.bodies.push(Body::new(Place::Top, owner, Shut::Never));
            return;
        } else if whole {
            for found in self.declared(h, place, lead).into_iter().skip(listed.len()) {
                listed.extend(self.add(found, head[0].line..end));
            }
        }
        for p in listed {
            self.out[p].lines.end = end;
        }
    }

    /// `typedef struct { … } Name;` gives the type its name at the end.
    fn name_behind(&mut self, head: &[Word], listed: &[usize]) {
        let Some(p) = listed.first() else { return };
        if self.family != C || self.out[*p].name != "(unnamed)" {
            return;
        }
        let from = head.iter().rposition(|w| w.s == PAIR).map_or(head.len(), |k| k + 1);
        if let Some(w) = head[from..].iter().find(|w| w.is == Is::Name && !w.s.starts_with("__")) {
            self.out[*p].name = w.s.to_string();
        }
    }

    fn open(&mut self, w: Word<'a>) {
        let line = self.last.max(w.line);
        let now = self.now();
        let head = std::mem::take(&mut now.head);
        if self.importing(&head) {
            let now = self.now();
            now.head = head;
            now.deep += 1;
            now.push(w);
            return;
        }
        let start = head.first().map_or(w.line, |h| h.line);
        let opens = self.opens(&head);
        let mut owner = None;
        if let Some(found) = opens.new {
            owner = self.add(found, start..line + 1);
            if opens.goes_on {
                self.now().listed.extend(owner);
            }
        } else if opens.goes_on && !self.now().tried {
            // `x = {` is listed right away, so that it comes before its parts.
            let (place, lead) = (self.now().place, self.now().lead);
            let h = self.strip(&head);
            let ready = find(h, if place == Place::Data { &[":"] } else { &["="] }).is_some();
            let found = if ready { self.declared(h, place, lead) } else { Vec::new() };
            for f in found {
                let p = self.add(f, start..line + 1);
                self.now().listed.extend(p);
            }
            self.now().tried = true;
        }
        if opens.goes_on {
            owner = owner.or(self.now().listed.last().copied());
        }
        let now = self.now();
        now.head = head;
        now.typed |= opens.typed;
        if !opens.goes_on {
            now.clear();
        }
        let mut b = Body::new(opens.place, owner, Shut::Brace);
        (b.goes_on, b.gap) = (opens.goes_on, w.gap);
        self.bodies.push(b);
    }

    fn close(&mut self, w: Word<'a>, next: Option<&Word>) {
        let now = self.bodies.last().unwrap();
        if now.deep > 0 && self.importing(&now.head) {
            let now = self.now();
            now.deep -= 1;
            now.push(w);
            return;
        }
        self.finish();
        while self.bodies.len() > 1 && self.now().shut == Shut::Bracket {
            self.bodies.pop();
        }
        if self.bodies.len() == 1 || self.now().shut == Shut::Never {
            // One bracket too many.
            return;
        }
        let b = self.bodies.pop().unwrap();
        if let Some(p) = b.owner {
            self.out[p].lines.end = w.line + 1;
        }
        // C#: `int A { get; } = 5;`
        let set = self.family == Sharp && b.owner.is_some() && next.is_some_and(|n| n.s == "=");
        let now = self.now();
        if !b.goes_on {
            now.clear();
        }
        if set && !b.goes_on {
            now.listed.extend(b.owner);
            now.typed = true;
        }
        if b.goes_on || set {
            now.push(Word { s: PAIR, is: Is::Mark, gap: b.gap, ..w });
        }
    }

    /// The inside of a bracket that is part of an expression.
    fn inner(&self, h: &[Word]) -> Place {
        let made = matches!(self.family, Sharp | Java) && h.iter().rev().take(12).any(|w| w.s == "new");
        // `register(class A extends B {`: also here a class has its methods.
        let class = h.iter().rev().take(12).position(|w| w.s == "class").map(|p| h.len() - 1 - p);
        if self.family == Script
            && class.is_some_and(|k| {
                k == 0 || matches!(h[k - 1].s, "(" | "," | "=" | ":" | "=>" | "return") && !h[k..].iter().any(|w| w.s == PAIR)
            })
        {
            return Place::Type;
        }
        match h.last() {
            None => Place::Code,
            Some(w) if made && w.s != "=>" && w.s != "->" => Place::Data,
            Some(w) if w.is == Is::Name && !matches!(w.s, "return" | "default" | "yield" | "in" | "of") => Place::Code,
            Some(w) if matches!(w.s, ")" | "=>" | "->" | "]" | ">" | PAIR) => Place::Code,
            _ => Place::Data,
        }
    }

    fn opens(&self, head: &[Word<'a>]) -> Opens {
        let now = self.bodies.last().unwrap();
        let place = now.place;
        let h = self.strip(head);
        let inner = self.inner(h);
        let within = |place| Opens { new: None, place, goes_on: true, typed: false };
        let block = |place| Opens { new: None, place, goes_on: false, typed: false };
        let part = |new: Found, place| Opens { new: Some(new), place, goes_on: false, typed: false };
        if place == Place::Names {
            // In Java a constant may have a body, and the names go on after it.
            return within(if self.family == Java { Place::Code } else { Place::Names });
        }
        if now.deep > 0 {
            return within(inner);
        }
        if h.is_empty() {
            let linkage = head.last().is_some_and(|w| w.is == Is::Text);
            return block(if linkage { place } else { Place::Code });
        }
        if let Some((found, inside)) = self.a_type(h, true, now.lead) {
            let goes_on = self.family == C && inside != Place::Top || find(h, &["="]).is_some() || self.family == Go;
            return Opens { new: Some(found), place: inside, goes_on, typed: goes_on };
        }
        if place == Place::Data {
            if find(h, &[":"]).is_some() {
                return within(inner);
            }
            return match self.function(h, place, true) {
                Some(f) => part(f, Place::Code),
                None => within(inner),
            };
        }
        let value = find(h, &["=", ":="]);
        // Go writes types such as `struct{}` in the middle of a declaration.
        let go_type = self.family == Go && h.last().is_some_and(|w| matches!(w.s, "interface" | "struct"));
        if value.is_some_and(|v| h[v.saturating_sub(1)].s != "operator") || go_type {
            return within(inner);
        }
        if let Some(f) = self.function(h, place, true) {
            // C++: `A() : b{1} {`
            let init = self.family == C
                && h[0].is == Is::Name
                && find(h, &[":"]).is_some()
                && h.last().is_some_and(|w| w.is == Is::Name || w.s == ">");
            return if init { within(Place::Data) } else { part(f, Place::Code) };
        }
        if let Some(f) = self.property(h, place, now.lead) {
            return part(f, Place::Code);
        }
        if self.family == Rust && h.get(1).is_some_and(|w| w.s == "!") {
            return match h.get(2) {
                Some(n) if h[0].s == "macro_rules" => part(("macro", n.s.to_string()), Place::Names),
                // `cfg_if! { … }` often holds ordinary code.
                _ => block(place),
            };
        }
        let made = self.family == C
            && matches!(place, Place::Top | Place::Type)
            && h.len() > 1
            && h[0].is == Is::Name
            && !CONTROL.contains(&h[0].s);
        if made && h.last().is_some_and(|w| w.is == Is::Name || w.s == "]") {
            return within(Place::Data);
        }
        match inner {
            Place::Code => block(Place::Code),
            other => within(other),
        }
    }

    /// `class A`, `struct A : B`, `impl A for B`, `type A = …`.
    fn a_type(&self, h: &[Word<'a>], brace: bool, lead: Option<Word<'a>>) -> Option<(Found, Place)> {
        let h = if self.family == C && brace && h.first().is_some_and(|w| w.s == "typedef") { &h[1..] } else { h };
        let key = lead.as_ref().or(h.first())?;
        let mut i = if lead.is_some() { 0 } else { 1 };
        let mut inside = Place::Type;
        let what = match (self.family, key.s) {
            (Sharp | Script | Php | C, "namespace") => "namespace",
            (Script, "module") => "module",
            (Rust, "mod") => "module",
            (Rust | Go, "class" | "interface") => return None,
            (_, "class") => "class",
            (Go, "struct" | "enum") => return None,
            (Sharp | C | Rust | Swift, "struct") => "struct",
            (C | Rust, "union") => "union",
            (Sharp | Java | Script | Php, "interface") => "interface",
            (Java, "@") if h.get(1).is_some_and(|w| w.s == "interface") => {
                i = 2;
                "interface"
            }
            (_, "enum") => "enum",
            (Sharp | Java, "record") => "record",
            (Java | Php | Rust, "trait") => "trait",
            (Java, "object") => "object",
            (Script, "mixin") => "class",
            (Swift, "extension") => "extension",
            (Script, "extension") if h.get(1).is_some_and(|w| w.is == Is::Name) => "extension",
            (Swift, "protocol") => "protocol",
            (Swift, "actor") => "class",
            (Rust, "impl") => "impl",
            (Go | Rust | Script | Java | Swift, "type" | "typealias") => "type",
            _ => return None,
        };
        // `enum class A`, `record struct A`
        while h.get(i).is_some_and(|w| matches!(w.s, "class" | "struct")) && matches!(key.s, "enum" | "record") {
            i += 1;
        }
        let unnamed = || "(unnamed)".to_string();
        if self.family == C {
            if !brace {
                return None;
            }
            let end = find(h, &[":"]).unwrap_or(h.len()).max(i);
            let mut name = None;
            while i < end {
                let w = &h[i];
                match w.s {
                    "[" => i = past(h, i),
                    "::" => i += 1,
                    "final" => i += 1,
                    _ if w.is == Is::Name && h.get(i + 1).is_some_and(|n| n.s == "(") => {
                        if !EXTRAS.contains(&w.s) && w.s.chars().any(|c| c.is_lowercase()) {
                            return None;
                        }
                        i = past(h, i + 1);
                    }
                    _ if w.is == Is::Name => {
                        let mut k = chain(h, i);
                        if h.get(k).is_some_and(|w| w.s == "<") {
                            k = past_types(h, k)?;
                        }
                        name = Some(text(&h[i..k]));
                        i = k;
                    }
                    _ => return None,
                }
            }
            inside = match what {
                "namespace" => Place::Top,
                "enum" => Place::Names,
                _ => Place::Type,
            };
            return Some(((what, name.unwrap_or_else(unnamed)), inside));
        }
        if matches!(what, "impl" | "extension") {
            if h.get(i).is_some_and(|w| w.s == "<") {
                i = past_types(h, i)?;
            }
            let end = h[i..].iter().position(|w| w.s == "where").map_or(h.len(), |p| i + p);
            return (end > i).then(|| ((what, text(&h[i..end])), Place::Type));
        }
        let end = chain(h, i);
        if end == i {
            // These words can also be ordinary names: `record = 5`.
            let quoted = h.get(i).filter(|w| w.is == Is::Text && what == "module");
            if let Some(w) = quoted {
                return Some(((what, w.s.trim_matches(['"', '\'']).to_string()), Place::Top));
            }
            let alone = brace && (h.len() == i || h.get(i).is_some_and(|w| matches!(w.s, "extends" | ":")));
            return (alone && matches!(what, "class" | "enum" | "object" | "struct")).then(|| ((what, unnamed()), Place::Type));
        }
        let name = text(&h[i..end]);
        if what == "type" {
            let made = h.get(end).map_or("", |w| w.s);
            let what = match made {
                "struct" if self.family == Go => "struct",
                "interface" if self.family == Go => "interface",
                _ => "type",
            };
            // `type A map[string]struct{…}` is still a type, but its inside isn't.
            let direct = self.family != Go || !made.is_empty() && end + 1 == h.len();
            let known = self.family != Script || h.get(end).is_some_and(|w| matches!(w.s, "=" | "<"));
            return known.then_some(((what, name), if direct { Place::Type } else { Place::Data }));
        }
        inside = match what {
            "namespace" | "module" => Place::Top,
            "enum" if !matches!(self.family, Swift | Php) => Place::Names,
            _ => inside,
        };
        Some(((what, name), inside))
    }

    /// The first "name(…)" outside of brackets: its name and its brackets.
    fn call(&self, h: &[Word]) -> Option<(Range<usize>, Range<usize>)> {
        let mut from: Option<usize> = None;
        let mut i = 0;
        while i < h.len() {
            let w = &h[i];
            match w.s {
                "operator" if matches!(self.family, Sharp | C) => {
                    let start = from.filter(|_| i > 0 && joint(h[i - 1].s)).unwrap_or(i);
                    let mut k = i + 1;
                    if h.get(k).is_some_and(|w| w.s == "(") && h.get(k + 1).is_some_and(|w| w.s == ")") {
                        k += 2;
                    }
                    while h.get(k).is_some_and(|w| w.s != "(") {
                        k += 1;
                    }
                    return (k < h.len()).then(|| (start..k, k..past(h, k)));
                }
                "=" | "=>" => return None,
                "[" if self.family == Script && i == 0 && h.get(past(h, 0)).is_some_and(|w| w.s == "(") => {
                    let k = past(h, 0);
                    return Some((0..k, k..past(h, k)));
                }
                "(" | "[" => {
                    i = past(h, i);
                    from = None;
                    continue;
                }
                "<" => {
                    i = past_types(h, i).unwrap_or(i + 1);
                    from = None;
                    continue;
                }
                s if joint(s) => {}
                _ if w.is == Is::Name || w.is == Is::Text && self.family == Script => {
                    if i == 0 || !joint(h[i - 1].s) {
                        from = Some(i);
                    } else if from.is_none() {
                        from = Some(i - 1);
                    }
                    let mut k = i + 1;
                    if h.get(k).is_some_and(|w| w.s == "<") {
                        k = past_types(h, k).filter(|k| h.get(*k).is_some_and(|w| w.s == "(" || joint(w.s))).unwrap_or(k);
                    }
                    if h.get(k).is_some_and(|w| w.s == "?") && matches!(self.family, Script | Swift) {
                        k += 1;
                    }
                    if h.get(k).is_some_and(|w| w.s == "(") {
                        let end = past(h, k);
                        if self.family != C {
                            return Some((from.unwrap()..k, k..end));
                        }
                        if EXTRAS.contains(&w.s) {
                            i = end;
                            from = None;
                            continue;
                        }
                        // `EXPORT(int) name(…)`: the second one counts.
                        let more = h.get(end).filter(|w| {
                            w.is == Is::Name
                                && !w.s.starts_with('_')
                                && !matches!(w.s, "const" | "noexcept" | "override" | "final" | "volatile" | "throw" | "requires" | "try")
                        });
                        let second = more.and_then(|_| self.call(&h[end..])).filter(|c| !h[end..][c.0.start].s.starts_with('_'));
                        return Some(match second {
                            Some((a, b)) => (a.start + end..a.end + end, b.start + end..b.end + end),
                            None => (from.unwrap()..k, k..end),
                        });
                    }
                    i = k;
                    continue;
                }
                _ => from = None,
            }
            i += 1;
        }
        None
    }

    /// A function with its parameters, so that overloads stay apart.
    fn function(&self, h: &[Word], place: Place, brace: bool) -> Option<Found> {
        let what = if place == Place::Type { "method" } else { "function" };
        let key = h.first()?.s;
        let keyed = matches!((self.family, key), (Rust, "fn") | (Go | Swift, "func") | (Java, "fun" | "def") | (Script | Php, "function"))
            && !h.get(1).is_some_and(|w| w.s == ":" || w.s == "=");
        if keyed {
            let mut i = 1;
            if self.family == Java && h.get(1).is_some_and(|w| w.s == "<") {
                i = past_types(h, 1)?;
            }
            // Go: `func (b *Box) Name()`
            let mut owner = String::new();
            if self.family == Go && h.get(1).is_some_and(|w| w.s == "(") {
                i = past(h, 1);
                let names: Vec<&Word> = h[1..i].iter().take_while(|w| w.s != "[").filter(|w| w.is == Is::Name).collect();
                owner = names.last().map_or(owner, |w| format!("{}.", w.s));
            }
            while h.get(i).is_some_and(|w| matches!(w.s, "*" | "&")) && self.family != Swift {
                i += 1;
            }
            let start = i;
            while h.get(i).is_some_and(|w| {
                !matches!(w.s, "(" | "[" | ":" | "=" | "<" | "->" | PAIR) || i == start && self.family == Swift && w.s != "("
            }) {
                i += 1;
            }
            if i == start {
                return (self.family == Script && place == Place::Top && brace).then(|| (what, "default()".to_string()));
            }
            let mut name = owner.clone() + &text(&h[start..i]);
            match h.get(i).map(|w| w.s) {
                Some("<") => i = past_types(h, i).unwrap_or(i),
                Some("[") => i = past(h, i),
                _ => {}
            }
            if h.get(i).is_some_and(|w| w.s == "(") {
                name += &text(&h[i..past(h, i)]);
            }
            return Some((if owner.is_empty() { what } else { "method" }, name));
        }
        // Objective-C: `- (void)move:(int)x by:(int)y`
        if self.family == C && matches!(key, "-" | "+") && h.get(1).is_some_and(|w| w.s == "(") {
            let from = past(h, 1);
            let rest = &h[from..];
            let mut name: String = (1..rest.len()).filter(|k| rest[*k].s == ":").map(|k| format!("{}:", rest[k - 1].s)).collect();
            if name.is_empty() {
                name = rest.first()?.s.to_string();
            }
            return Some(("method", format!("{key} {name}")));
        }
        let fits = match self.family {
            Rust | Php => false,
            Go => place == Place::Type && h.get(1).is_some_and(|w| w.s == "(") && key != "func",
            Swift => place == Place::Type && matches!(key, "init" | "deinit" | "subscript"),
            Script if place == Place::Data => brace,
            Script if place == Place::Top => brace || find(h, &["=>"]).is_some(),
            _ => matches!(place, Place::Top | Place::Type),
        };
        if !fits {
            return None;
        }
        if key == "deinit" {
            return Some((what, key.to_string()));
        }
        let (name, args) = self.call(h)?;
        let last = h[name.end - 1].s;
        if CONTROL.contains(&last) && (self.family != Script || place == Place::Top)
            || matches!(last, "get" | "set" | "init") && self.breaks && self.family == Java
        {
            return None;
        }
        // Without a type in front it may be a call: `RUN(x);`
        if name.start == 0 && !brace && !matches!(self.family, Script | Go | Swift) && h[0].s != "operator" {
            let owner = self.bodies.last().unwrap().owner.map_or("", |p| self.out[p].name.as_str());
            let made = place == Place::Type
                && (h[0].s == "~" || last == owner.split('<').next().unwrap_or("") || h.get(args.end).is_some_and(|w| w.s == "=>"));
            if !made {
                return None;
            }
        }
        let mut start = name.start;
        if self.family == Script && start > 0 && matches!(h[start - 1].s, "get" | "set") {
            start -= 1;
        }
        let what = if self.family == C && !brace && place == Place::Top { "declaration" } else { what };
        Some((what, text(&h[start..name.end]) + &text(&h[args])))
    }

    /// `int Size {`, `var size: Int {`, `event Done X {`
    fn property(&self, h: &[Word], place: Place, lead: Option<Word>) -> Option<Found> {
        if !matches!(place, Place::Top | Place::Type) || lead.is_some() {
            return None;
        }
        match self.family {
            Swift | Java if matches!(h[0].s, "var" | "val" | "let") => {
                let end = chain(h, 1);
                (end > 1).then(|| ("property", text(&h[1..end])))
            }
            Sharp if place == Place::Type => {
                let end = find(h, &["=>"]).unwrap_or(h.len());
                let h = &h[..end];
                if let Some(i) = h.iter().position(|w| w.s == "this").filter(|i| h.get(i + 1).is_some_and(|w| w.s == "[")) {
                    return Some(("property", text(&h[i..])));
                }
                let mut start = end.checked_sub(1).filter(|k| h[*k].is == Is::Name)?;
                // `IBox<int>.Size` belongs together.
                while start > 1 && joint(h[start - 1].s) {
                    let mut deep = 0;
                    start -= 1;
                    while start > 0 {
                        start -= 1;
                        match h[start].s {
                            ">" => deep += 1,
                            "<" => deep -= 1,
                            _ if deep == 0 => break,
                            _ => {}
                        }
                    }
                }
                let what = if h[0].s == "event" { "event" } else { "property" };
                (start > 0).then(|| (what, text(&h[start..])))
            }
            _ => None,
        }
    }

    /// Whether the value is a function: `(a, b) => …`, `function () {…}`.
    fn is_function(&self, h: &[Word]) -> bool {
        let h = if h.first().is_some_and(|w| w.s == "async") { &h[1..] } else { h };
        match h.first() {
            Some(w) if w.s == "function" => true,
            Some(w) if w.s == "(" || w.s == "<" || w.is == Is::Name => {
                find(h, &["=>"]).is_some_and(|k| w.s != "new" && (w.is != Is::Name || k == 1))
            }
            _ => false,
        }
    }

    /// Everything a whole statement declares.
    fn declared(&self, h: &[Word<'a>], place: Place, lead: Option<Word<'a>>) -> Vec<Found> {
        let Some(first) = h.first() else { return Vec::new() };
        let one = |what, name: String| vec![(what, name)];
        let key = lead.map_or(first.s, |l| l.s);
        let rest = if lead.is_some() { h } else { &h[1..] };
        let value = find(h, &["="]);
        if place == Place::Names {
            return Vec::new();
        }
        if place == Place::Data {
            // { name: function () {…} }
            return match find(h, &[":"]) {
                Some(c) if self.family == Script && self.is_function(&h[c + 1..]) => one("method", text(&h[..c])),
                _ => Vec::new(),
            };
        }
        let imports = matches!((self.family, key), (Sharp | C, "using") | (Script | Go | Java | Swift, "import") | (Rust | Php, "use"));
        if imports && place == Place::Top && !rest.is_empty() {
            let plain = |w: &Word| w.s.trim_matches(['"', '\'', '`']).to_string();
            return match self.family {
                C if value.is_some() => one("typedef", rest[0].s.to_string()),
                Script | Go => rest.iter().rfind(|w| w.is == Is::Text).map_or(Vec::new(), |w| one("import", plain(w))),
                _ => one("import", text(rest)),
            };
        }
        if matches!(key, "package" | "return" | "goto" | "friend" | "using" | "use" | "import" | "case" | "throw")
            && rest.first().is_some_and(|w| w.is != Is::Mark)
        {
            return Vec::new();
        }
        if (place != Place::Code || self.family != Java)
            && let Some((found, _)) = self.a_type(h, false, lead)
        {
            return vec![found];
        }
        if self.family == C && key == "typedef" {
            if let Some((name, _)) = self.call(rest)
                && name.start > 0
                && value.is_none()
                && !rest[name.end..].iter().any(|w| w.s == "*")
            {
                return one("typedef", text(&rest[name]));
            }
            return self.variables(rest, "typedef");
        }
        if self.family == Sharp && key == "delegate" {
            return self.call(rest).map_or(Vec::new(), |(name, args)| one("delegate", text(&rest[name]) + &text(&rest[args])));
        }
        if self.family == Sharp && key == "event" {
            return self.variables(rest, "event");
        }
        // Names that are given a value: `const a = 1, b = () => {…}`
        let what = if place == Place::Type { "field" } else { "variable" };
        let named = match self.family {
            Script => matches!(key, "const" | "let" | "var"),
            Go => matches!(key, "const" | "var"),
            Rust => matches!(key, "const" | "static"),
            Swift | Java => matches!(key, "let" | "var" | "val"),
            Php => key == "const",
            _ => false,
        } && rest.first().is_some_and(|w| w.is == Is::Name);
        if named {
            if let Some(v) = value.filter(|_| self.family == Script) {
                let class = h.get(v + 1).is_some_and(|w| w.s == "class");
                if class || self.is_function(&h[v + 1..]) {
                    return one(if class { "class" } else { "function" }, text(&h[1..chain(h, 1).min(v)]));
                }
            }
            return if place == Place::Code { Vec::new() } else { self.names(rest, what) };
        }
        if self.family == Script {
            // `exports.a = function () {…}`, or a field that holds a function
            if let Some(v) = value.filter(|v| self.is_function(&h[v + 1..])) {
                let end = if place == Place::Type { 1 } else { chain(h, 0) };
                let fits = first.is == Is::Name && (place == Place::Type || end == v);
                return if fits { one(if place == Place::Type { "method" } else { "function" }, text(&h[..end])) } else { Vec::new() };
            }
        }
        if let Some(f) = self.function(h, place, false) {
            return vec![f];
        }
        if place == Place::Code {
            return Vec::new();
        }
        match self.family {
            Sharp if find(h, &["=>"]).is_some() => self.property(h, place, lead).into_iter().collect(),
            Sharp | C | Java => self.variables(h, what),
            Php if place == Place::Type => {
                // `?string $a = 1, $b`: each name stands before a mark or at the end.
                let ends = |w: Option<&Word>| w.is_none_or(|w| matches!(w.s, "=" | ","));
                let first = h.iter().position(|w| w.s.starts_with('$')).unwrap_or(h.len());
                let begins = |k: usize| k == first || h[k - 1].s == ",";
                (first..h.len())
                    .filter(|k| h[*k].s.starts_with('$') && begins(*k) && ends(h.get(k + 1)))
                    .map(|k| (what, h[k].s.to_string()))
                    .collect()
            }
            Rust if place == Place::Type && h.get(1).is_some_and(|w| w.s == ":") => one(what, first.s.to_string()),
            Go if place == Place::Type => {
                // `a, b int`, or a type alone, which lends its name
                let end = chain(h, 0);
                match h.get(end) {
                    None | Some(Word { is: Is::Text, .. }) => {
                        h[..end.max(1)].iter().rfind(|w| w.is == Is::Name).map_or(Vec::new(), |w| one(what, w.s.to_string()))
                    }
                    _ if first.s == "*" => one(what, text(&h[1..chain(h, 1)])),
                    _ => self.names(h, what),
                }
            }
            Script if place == Place::Type => {
                let end = h.iter().position(|w| matches!(w.s, "=" | ":" | "?" | "!")).unwrap_or(h.len());
                let name = end.checked_sub(1).map(|k| &h[k]).filter(|w| w.is != Is::Mark);
                name.map_or(Vec::new(), |w| one(what, w.s.to_string()))
            }
            _ => Vec::new(),
        }
    }

    /// The names at the start of `a = 1, b: B = 2`.
    fn names(&self, h: &[Word], what: &'static str) -> Vec<Found> {
        let mut out = Vec::new();
        let mut i = 0;
        while h.get(i).is_some_and(|w| w.is == Is::Name) {
            if h[i].s == "mut" {
                i += 1;
                continue;
            }
            let end = chain(h, i);
            if h[i].s != "_" {
                out.push((what, text(&h[i..end])));
            }
            // Go gives the values after all names: `a, b = 1, 2`.
            let Some(next) = find(&h[end..], &[","]).filter(|n| self.family != Go || *n == 0) else { break };
            i = end + next + 1;
        }
        out
    }

    /// The names behind a type: `int a = 1, *b, c[3]`.
    fn variables(&self, h: &[Word], what: &'static str) -> Vec<Found> {
        let mut out: Vec<Found> = Vec::new();
        // `struct a;` only announces a type.
        let kind = self.family == C && h.first().is_some_and(|w| matches!(w.s, "struct" | "class" | "union" | "enum"));
        let mut names = if kind { -1 } else { 0 };
        let mut name = None;
        let mut value = false;
        let mut i = 0;
        while i <= h.len() {
            let Some(w) = h.get(i).filter(|w| w.s != ",") else {
                if let Some(n) = name.take().filter(|_| names > 1 || !out.is_empty()) {
                    out.push((what, String::from(n)));
                } else if i < h.len() && out.is_empty() {
                    break;
                }
                value = false;
                i += 1;
                continue;
            };
            match w.s {
                "=" | PAIR => value = true,
                ":" if self.family == C => value = true,
                "(" if !value && h.get(i + 1).is_some_and(|w| matches!(w.s, "*" | "^" | "&")) => {
                    // A pointer to a function: `int (*name)(int)`
                    name = h[i..past(h, i)].iter().find(|w| w.is == Is::Name).map(|w| w.s);
                    names += 2;
                    value = true;
                }
                _ if w.is == Is::Name && !value => {
                    name = Some(w.s);
                    names += !(i > 0 && joint(h[i - 1].s)) as i32;
                }
                _ => {}
            }
            i = match w.s {
                "(" | "[" => past(h, i),
                "<" => past_types(h, i).unwrap_or(i + 1),
                _ => i + 1,
            };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::list;

    #[test]
    fn c_sharp() {
        let s = r#"using System.Linq;
[assembly: Some("x")]
namespace A.B {
  [Serializable, Other(typeof(X))]
  public sealed partial class Box<T> : List<T>, IBox where T : class, new() {
    private readonly Dictionary<string, List<int>> map = new Dictionary<string, List<int>>(), other;
    const int One = 1, Two = One + 1;
    static int[] table = { 1, 2, 3 };
    public event EventHandler<X> Done;
    public delegate T Make(int a);
    [Attr("}")] public int Size { get; set; } = 5;
    public string Name => "a" + b;
    public int Full {
      get { return 1; }
    }
    public Box(int a, string b = "x;{") : base(a) { }
    ~Box() { }
    [Test]
    [Case(1, 2)]
    public async Task<(int, string)> Run<U>(Func<int, bool> f,
        [In] int b) where U : struct
    {
      if (a) { Go(); } else { }
      var x = new Foo { A = 1, B = { 2 } };
      foreach (var i in x) { int Local(int q) { return q; } }
    }
    public (int a, int b) Pair() => (1, 2);
    public static Box<T> operator +(Box<T> a, Box<T> b) => a;
    public static implicit operator int(Box<T> a) { return 1; }
    int IBox<T>.Count { get { return 1; } }
    void IBox<T>.Clear() { }
    public T this[int i] { get => map[i]; }
    protected abstract void Later(params object[] a);
    enum Color { Red, Green = 2 }
    struct S { public int X, Y; }
  }
  interface IBox { int Count { get; } void Go(); }
  record Point(int X, int Y);
}"#;
        assert_eq!(
            list("C#", s),
            [
                "import System.Linq 1-1",
                "namespace A.B 2-39",
                ".class Box 4-36",
                "..field map 6-6",
                "..field other 6-6",
                "..field One 7-7",
                "..field Two 7-7",
                "..field table 8-8",
                "..event Done 9-9",
                "..delegate Make(int a) 10-10",
                "..property Size 11-11",
                "..property Name 12-12",
                "..property Full 13-15",
                "..method Box(int a, string b = \"x;{\") 16-16",
                "..method ~Box() 17-17",
                "..method Run<U>(Func<int, bool> f, [In] int b) 18-26",
                "..method Pair() 27-27",
                "..method operator +(Box<T> a, Box<T> b) 28-28",
                "..method operator int(Box<T> a) 29-29",
                "..property IBox<T>.Count 30-30",
                "..method IBox<T>.Clear() 31-31",
                "..property this[int i] 32-32",
                "..method Later(params object[] a) 33-33",
                "..enum Color 34-34",
                "..struct S 35-35",
                "...field X 35-35",
                "...field Y 35-35",
                ".interface IBox 37-37",
                "..property Count 37-37",
                "..method Go() 37-37",
                ".record Point 38-38",
            ]
        );
        let s = "namespace A;\nusing X;\nclass B\n{\n#if A\n  void F() {\n#else\n  void G() {\n#endif\n  }\n  int a;\n}\nvar x = 1;\nConsole.WriteLine(\"{\");\nif (a) { }";
        assert_eq!(
            list("C#", s),
            ["namespace A 1-15", ".import X 2-2", ".class B 3-12", "..method F() 6-10", "..field a 11-11", ".variable x 13-13"]
        );
    }

    #[test]
    fn c_and_cpp() {
        let s = r#"#include <stdio.h> // x
#include "a.h"
#define MAX(a, b) \
  ((a) > (b) ? (a) : (b))
#if 0
int no;
#endif
extern "C" {
typedef struct { int x; } point_t;
typedef int (*callback)(int, void *);
typedef unsigned long size;
struct node;
struct node { struct node *next; int bits : 3; int (*run)(int a); };
static const int table[2][2] = { { 1, 2 }, { 3, 4 } }, *other;
EXPORT(int) start(int argc, char **argv);
extern int foo (int __x) __THROW __nonnull ((1));
struct node *find(struct node *n)
{
  for (;;) { if (n) { return 0; } }
}
MODULE("x");
}
namespace a::b {
template <typename T, class U = std::map<int, int>>
class API Box final : public Base<T> {
public:
  explicit Box(int a);
  virtual ~Box();
  Box() : x_(1), y_{2} { }
  bool operator==(const Box &o) const { return true; }
  void operator()(int a);
  std::vector<int> list() const = 0;
private slots:
  int x_{0}, y_ = 1;
  static inline std::string s = "}";
};
template <> struct hash<Box> { };
enum class Color : int { Red };
using Name = std::string;
}
void a::Box::run(int a) const noexcept { auto f = [](int b) { return b; }; }
a::Box::Box(int a) : x(a) {}
TEST(Box, Runs) { }
int number(1'000'000);"#;
        assert_eq!(
            list("C / C++", s),
            [
                "import <stdio.h> 1-1",
                "import \"a.h\" 2-2",
                "macro MAX 3-4",
                "struct point_t 9-9",
                ".field x 9-9",
                "typedef callback 10-10",
                "typedef size 11-11",
                "struct node 13-13",
                ".field next 13-13",
                ".field bits 13-13",
                ".field run 13-13",
                "variable table 14-14",
                "variable other 14-14",
                "declaration start(int argc, char **argv) 15-15",
                "declaration foo(int __x) 16-16",
                "function find(struct node *n) 17-20",
                "namespace a::b 23-40",
                ".class Box 24-36",
                "..method Box(int a) 27-27",
                "..method ~Box() 28-28",
                "..method Box() 29-29",
                "..method operator==(const Box &o) 30-30",
                "..method operator()(int a) 31-31",
                "..method list() 32-32",
                "..field x_ 34-34",
                "..field y_ 34-34",
                "..field s 35-35",
                ".struct hash<Box> 37-37",
                ".enum Color 38-38",
                ".typedef Name 39-39",
                "function a::Box::run(int a) 41-41",
                "function a::Box::Box(int a) 42-42",
                "function TEST(Box, Runs) 43-43",
                "declaration number(1'000'000) 44-44",
            ]
        );
        let q = "QT_BEGIN_NAMESPACE\nDECLARE (a, b)\nclass API Box : public A\n{\n    Q_OBJECT\n    Q_PROPERTY(int a READ a)\npublic:\n    Box(int a);\nQ_SIGNALS:\n    void done();\n};\nQT_END_NAMESPACE";
        assert_eq!(list("C / C++", q), ["class Box 1-11", ".method Box(int a) 8-8", ".method done() 10-10"]);
        assert_eq!(
            list("C / C++", "@implementation A\n- (void)go:(int)a by:(int)b {\n}\n+ (id)make { }\n@end"),
            ["method - go:by: 2-3", "method + make 4-4"]
        );
    }

    #[test]
    fn java_and_kotlin() {
        let s = "package a.b;\nimport java.util.*;\n@Entity(name = \"{\")\npublic class A<T extends B> extends C implements D {\n  private int a = 1, b;\n  static { x(); }\n  @Override\n  public <K, V> Map<K, V> get(K k) throws X {\n    new Thread(new Runnable() { public void run() { } });\n    return null;\n  }\n  A() { }\n  Object o = new Object() {\n    int z;\n  };\n  abstract void f(int... a);\n  enum E { X(1) { void q() { } }, Y; int n; E(int a) { } }\n}\n@interface Note { String value() default \"\"; }";
        assert_eq!(
            list("Java", s),
            [
                "import java.util.* 2-2",
                "class A 3-18",
                ".field a 5-5",
                ".field b 5-5",
                ".method get(K k) 7-11",
                ".method A() 12-12",
                ".field o 13-15",
                ".method f(int... a) 16-16",
                ".enum E 17-17",
                "..field n 17-17",
                "..method E(int a) 17-17",
                "interface Note 19-19",
                ".method value() 19-19",
            ]
        );
        let k = "import a.b\n\n@Foo\ndata class P(val a: Int)\nclass Q(b: Int) : R() {\n  val x = 5\n  var y: Int = 0\n    private set\n  val z by lazy { 3 }\n  companion object {\n    const val N = 1\n  }\n  override fun <T> go(a: List<T>): Int = when (a) {\n    else -> 1\n  }\n  fun two(): Int {\n    fun inner() { }\n    return 2\n  }\n}\nfun String.big() = uppercase()";
        assert_eq!(
            list("Java", k),
            [
                "import a.b 1-1",
                "class P 3-4",
                "class Q 5-20",
                ".field x 6-6",
                ".field y 7-7",
                ".property z 9-9",
                ".object (unnamed) 10-12",
                "..field N 11-11",
                ".method go(a: List<T>) 13-15",
                ".method two() 16-19",
                "..function inner() 17-17",
                "function String.big() 21-21",
            ]
        );
    }

    #[test]
    fn javascript_and_typescript() {
        let s = r#"import a, { b } from "x";
import {
  c,
} from './y'
export const LIMIT = 5, other = /[{]/
const add = (a, b) => {
  function inner() { }
  return a
}
export default function (x) { run(() => { y() }) }
module.exports.go = async function () { }
export abstract class A<T> extends B {
  private readonly x: Map<string, number> = new Map()
  static #y = 1;
  z
  constructor(private a: string) { super() }
  get size(): number { return 1 }
  async *items(a = {}) { }
  handle = (e: Event): void => {
    go()
  }
  [Symbol.iterator]() { }
  abstract later(a: string): void
}
interface P { a: string; b?(x: number): void }
type Q = { name: string, "odd": number } & P
type R = string | null
enum E { A, B }
declare module "m" { function f(a: string): void }
export default {
  data() { return { a: 1 } },
  methods: {
    one: function (a) { },
    two: (b) => 1,
    three() { }
  }
}
$(function () { var q = 1; });
function* gen() { }
const W = reg({ n: 1 }, class W extends mix(V) {
  go() { }
})
const V = class { a() { } }"#;
        assert_eq!(
            list("JavaScript", s),
            [
                "import x 1-1",
                "import ./y 2-4",
                "variable LIMIT 5-5",
                "variable other 5-5",
                "function add 6-9",
                ".function inner() 7-7",
                "function default() 10-10",
                "function module.exports.go 11-11",
                "class A 12-24",
                ".field x 13-13",
                ".field #y 14-14",
                ".field z 15-15",
                ".method constructor(private a: string) 16-16",
                ".method get size() 17-17",
                ".method items(a = {}) 18-18",
                ".method handle 19-21",
                ".method [Symbol.iterator]() 22-22",
                ".method later(a: string) 23-23",
                "interface P 25-25",
                ".field a 25-25",
                ".method b?(x: number) 25-25",
                "type Q 26-26",
                ".field name 26-26",
                ".field \"odd\" 26-26",
                "type R 27-27",
                "enum E 28-28",
                "module m 29-29",
                ".function f(a: string) 29-29",
                "function data() 31-31",
                "method one 33-33",
                "method two 34-34",
                "function three() 35-35",
                "function gen() 39-39",
                "variable W 40-42",
                ".method go() 41-41",
                "class V 43-43",
                ".method a() 43-43",
            ]
        );
    }

    #[test]
    fn go_and_rust() {
        let s = "package a\nimport (\n\t\"fmt\"\n\tq \"os\"\n)\nconst (\n\tA = iota\n\tB\n)\nvar x, y = 1, 2\ntype Box struct {\n\tsync.Mutex\n\ta, b int `json:\"a\"`\n\tf func(int) error\n}\ntype Shape interface {\n\tArea(a int) float64\n}\ntype ID string\nfunc (b *Box) Go(a interface{}, c ...int) (int, error) {\n\tif a := f(); a { }\n\tfor i := 0; i < 5; i++ { }\n}\nfunc Map[T any](v []T) struct{} { return struct{}{} }\nvar m = map[string]int{\n\t\"a\": 1,\n}";
        assert_eq!(
            list("Go", s),
            [
                "import fmt 3-3",
                "import os 4-4",
                "variable A 7-7",
                "variable B 8-8",
                "variable x 10-10",
                "variable y 10-10",
                "struct Box 11-15",
                ".field Mutex 12-12",
                ".field a 13-13",
                ".field b 13-13",
                ".field f 14-14",
                "interface Shape 16-18",
                ".method Area(a int) 17-17",
                "type ID 19-19",
                "method Box.Go(a interface{}, c ...int) 20-23",
                "function Map(v []T) 24-24",
                "variable m 25-27",
            ]
        );
        let r = r#"use std::{fmt, io::{self, Read}};
mod inner;
#[derive(Debug)]
pub(crate) struct A<'a> { pub x: HashMap<String, u8>, y: &'a str }
struct T(u8);
pub enum E { One, Two { a: u8 } }
impl<'a, T: Clone> Show for A<'a> where T: X {
    const N: usize = 5;
    pub const fn new(x: u8) -> Self { if let Some(x) = y { } A { x } }
    fn show<F>(&self, f: F) -> Vec<u8>
    where
        F: Fn(u8) -> u8, T: Y,
    {
        "multi
        } line";
    }
}
trait Q { type Item; fn next(&mut self) -> Option<u8>; }
static mut COUNT: [u8; 2] = [1, 2];
macro_rules! say { ($a:expr) => { fn no() {} }; }
thread_local! { static X: u8 = 1; }
type Z = u8;
fn main() { match a { B { c } => { } _ => {} } }"#;
        assert_eq!(
            list("Rust", r),
            [
                "import std::{fmt, io::{self, Read}} 1-1",
                "module inner 2-2",
                "struct A 3-4",
                ".field x 4-4",
                ".field y 4-4",
                "struct T 5-5",
                "enum E 6-6",
                "impl Show for A<'a> 7-17",
                ".field N 8-8",
                ".method new(x: u8) 9-9",
                ".method show(&self, f: F) 10-16",
                "trait Q 18-18",
                ".type Item 18-18",
                ".method next(&mut self) 18-18",
                "variable COUNT 19-19",
                "macro say 20-20",
                "variable X 21-21",
                "type Z 22-22",
                "function main() 23-23",
            ]
        );
    }

    #[test]
    fn php_and_swift() {
        let s = "<p>don't {</p>\n<?php\nnamespace App\\Models;\nuse A\\{B, C};\nfinal class User extends Model implements X\n{\n    use Soft;\n    const A = 1;\n    public ?string $name = 'x', $b;\n    public function __construct(private int $a = 5) { }\n    abstract protected function &go(array $x): ?int;\n}\nfunction help($a) { if ($a) { return function () { }; } }\n?>\n<b>{</b>";
        assert_eq!(
            list("PHP", s),
            [
                "namespace App\\Models 3-14",
                ".import A\\{B, C} 4-4",
                ".class User 5-12",
                "..field A 8-8",
                "..field $name 9-9",
                "..field $b 9-9",
                "..method __construct(private int $a = 5) 10-10",
                "..method go(array $x) 11-11",
                ".function help($a) 13-13",
            ]
        );
        let w = "import UIKit\n@objc(Foo)\npublic class View: UIView, P {\n    private(set) var a: Int = 0\n    let b: [String]\n    var c: Int {\n        return 1\n    }\n    init?(x: Int) { }\n    deinit { }\n    class func make<T>(_ a: T) -> View { }\n    static func == (l: View, r: View) -> Bool { true }\n    enum K { case a, b\n        func f() { } }\n}\nextension String: Q where A == B {\n    func up() -> String { self }\n}\nprotocol R { func z(); var y: Int { get } }";
        assert_eq!(
            list("Swift", w),
            [
                "import UIKit 1-1",
                "class View 2-15",
                ".field a 4-4",
                ".field b 5-5",
                ".property c 6-8",
                ".method init?(x: Int) 9-9",
                ".method deinit 10-10",
                ".method make(_ a: T) 11-11",
                ".method ==(l: View, r: View) 12-12",
                ".enum K 13-14",
                "..method f() 14-14",
                "extension String: Q 16-18",
                ".method up() 17-17",
                "protocol R 19-19",
                ".method z() 19-19",
                ".property y 19-19",
            ]
        );
    }

    /// Whatever is typed in the middle of the work must never stop it.
    #[test]
    fn broken_code() {
        let bits = [
            "{",
            "}",
            "(",
            ")",
            "[",
            "]",
            "<",
            ">",
            ";",
            ",",
            ":",
            "=",
            "=>",
            "class",
            "struct",
            "A",
            "b",
            "operator",
            "~",
            "::",
            ".",
            "\n",
            "\"",
            "/*",
            "*/",
            "#if",
            "#else",
            "@",
            "func",
            "function",
            "fn",
            "type",
            "import",
            "namespace",
            "record",
            "enum",
            "-",
            "*",
            "this",
            "event",
            "const",
            "typedef",
            "delegate",
            "impl",
            "extension",
            "End Sub",
            "Sub",
            "Property",
            "<a",
            "</a>",
            "'",
            "?",
            "!",
        ];
        let mut rnd = crate::testing::random(9);
        for _ in 0..1500 {
            let s: String = (0..rnd(40)).map(|_| format!("{}{}", bits[rnd(bits.len())], ["", " "][rnd(2)])).collect();
            let lines = s.split('\n').count();
            for lang in
                ["C#", "C / C++", "Go", "Java", "JavaScript", "PHP", "Rust", "Swift", "CSS", "Visual Basic", "Pascal", "Python", "HTML"]
            {
                for p in super::super::tests::read(lang, &s) {
                    assert!(p.lines.start < p.lines.end && p.lines.end <= lines, "{lang} {p:?}\n{s}");
                }
            }
        }
    }
}
