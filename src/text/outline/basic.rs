//! Reads Visual Basic, where words such as "End Sub" close a part.
use super::{DEEPEST, Part, word};

const BEFORE: [&str; 27] = [
    "public",
    "private",
    "protected",
    "friend",
    "shared",
    "partial",
    "overrides",
    "overridable",
    "notoverridable",
    "mustoverride",
    "mustinherit",
    "notinheritable",
    "overloads",
    "shadows",
    "readonly",
    "writeonly",
    "default",
    "widening",
    "narrowing",
    "iterator",
    "async",
    "static",
    "const",
    "dim",
    "withevents",
    "custom",
    "global",
];

/// The word that opens a part, and what it opens.
const BLOCKS: [(&str, &str); 11] = [
    ("namespace", "namespace"),
    ("class", "class"),
    ("module", "module"),
    ("structure", "struct"),
    ("type", "struct"),
    ("interface", "interface"),
    ("enum", "enum"),
    ("sub", "method"),
    ("function", "method"),
    ("operator", "method"),
    ("property", "property"),
];

fn is(word: &str, key: &str) -> bool {
    word.eq_ignore_ascii_case(key)
}

/// The word at the start and what follows it.
fn cut(s: &str) -> (&str, &str) {
    let w = word(s);
    (w, s[w.len()..].trim_start())
}

/// A name with its parameters, so that overloads stay apart.
fn with_args(s: &str) -> String {
    let name = s.split(|c: char| c == '(' || c.is_whitespace()).next().unwrap_or("");
    let rest = s[name.len()..].trim_start();
    let mut deep = 0;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => deep += 1,
            ')' if deep == 1 => return format!("{name}{}", &rest[..=i]),
            ')' => deep -= 1,
            _ if deep == 0 => break,
            _ => {}
        }
    }
    name.to_string()
}

/// Whether a property has a body of its own: "Get" or "Set" comes next.
fn has_body(lines: &[(usize, usize, String)]) -> bool {
    for (_, _, l) in lines {
        let mut s = l.trim();
        while !s.is_empty() {
            let (w, rest) = cut(s);
            match w.to_lowercase().as_str() {
                "get" | "set" => return true,
                w if BEFORE.contains(&w) => s = rest,
                "" if s.starts_with('<') => match s.split_once('>') {
                    Some((_, r)) => s = r.trim_start(),
                    None => return false,
                },
                _ => return false,
            }
        }
    }
    false
}

pub fn read(lines: &[String]) -> Vec<Part> {
    // A line that ends with "_" goes on in the next one.
    let mut whole: Vec<(usize, usize, String)> = Vec::new();
    let mut more = false;
    for (n, l) in lines.iter().enumerate() {
        let t = l.trim_end();
        let (text, goes_on) = match t.strip_suffix(" _") {
            Some(t) => (t, true),
            None => (t, t.ends_with(',')),
        };
        match whole.last_mut() {
            Some(w) if more => {
                w.1 = n;
                w.2.push(' ');
                w.2.push_str(text.trim());
            }
            _ => whole.push((n, n, text.to_string())),
        }
        more = goes_on;
    }
    let mut out: Vec<Part> = Vec::new();
    // The word that closes each open part; without a place for unnamed ones.
    let mut open: Vec<(&str, Option<usize>)> = Vec::new();
    for (i, (first, last, l)) in whole.iter().enumerate() {
        let mut s = l.trim();
        if is(word(s), "end") {
            let key = cut(cut(s).1).0;
            if let Some(k) = open.iter().rposition(|o| is(key, o.0)) {
                for (_, p) in open.split_off(k) {
                    p.into_iter().for_each(|p| out[p].lines.end = last + 1);
                }
            }
            continue;
        }
        while s.starts_with('<') {
            s = s.split_once('>').map_or("", |r| r.1.trim_start());
        }
        let owner = open.last().map(|o| o.0);
        let code = matches!(owner, Some("sub" | "function" | "operator" | "property" | "get" | "set" | "event"));
        let mut mods = 0;
        let mut no_body = is(owner.unwrap_or(""), "interface");
        while let Some(m) = BEFORE.iter().find(|b| is(word(s), b)) {
            mods += 1;
            no_body |= *m == "mustoverride";
            s = cut(s).1;
        }
        let (key, rest) = cut(s);
        let mut add = |what: &'static str, name: String, depth: usize| {
            let listed = !name.is_empty() && depth < DEEPEST;
            if listed {
                out.push(Part { name, what, depth, lines: *first..last + 1 });
            }
            listed.then(|| out.len() - 1)
        };
        let depth = open.iter().filter(|o| o.1.is_some()).count();
        if code {
            // A function without a name inside another one has its own end.
            let low = l.trim_end().to_lowercase();
            let nameless = |k: &str| {
                low.rfind(&format!("{k}(")).is_some_and(|p| {
                    low.ends_with(')')
                        && !low[p + k.len()..low.len() - 1].contains(')')
                        && !low[..p].ends_with(|c: char| c.is_alphanumeric())
                })
            };
            if nameless("sub") {
                open.push(("sub", None));
            } else if nameless("function") {
                open.push(("function", None));
            }
            continue;
        }
        if let Some((k, what)) = BLOCKS.iter().find(|b| {
            is(key, b.0)
                && rest.starts_with(|c: char| !matches!(c, '=' | '.' | '(' | ',') && !(b.0 == "type" && mods == 0 && owner.is_some()))
        }) {
            let kind = cut(rest);
            // Older versions write "Property Get Name()".
            let old = *k == "property"
                && ["get", "let", "set"].iter().any(|g| is(kind.0, g))
                && !word(kind.1).is_empty()
                && !is(word(kind.1), "as");
            let name = match *what {
                "method" => with_args(rest),
                "property" if old => format!("{} {}", kind.0, word(kind.1)),
                "property" => with_args(rest),
                "namespace" => rest.split_whitespace().next().unwrap_or("").to_string(),
                _ => word(rest).to_string(),
            };
            let part = add(what, name, depth);
            let single = no_body && matches!(*what, "method" | "property") || *what == "property" && !old && !has_body(&whole[i + 1..]);
            if !single {
                open.push((k, part));
            }
        } else if is(key, "imports") && open.is_empty() {
            add("import", rest.trim().to_string(), depth);
        } else if is(key, "event") {
            let part = add("event", word(rest).to_string(), depth);
            if is(word(l.trim()), "custom") || l.to_lowercase().contains(" custom event ") {
                open.push(("event", part));
            }
        } else if is(key, "delegate") {
            add("delegate", with_args(cut(rest).1), depth);
        } else if is(key, "declare") {
            let mut r = rest;
            while ["ptrsafe", "auto", "ansi", "unicode", "sub", "function"].iter().any(|w| is(word(r), w)) {
                r = cut(r).1;
            }
            add("declaration", word(r).to_string(), depth);
        } else if mods > 0 && !matches!(owner, Some("enum")) {
            // Fields: "x As Integer, y, z As String".
            let mut deep = 0;
            for part in s.split(|c| {
                match c {
                    '(' | '{' => deep += 1,
                    ')' | '}' => deep -= 1,
                    _ => {}
                }
                c == ',' && deep == 0
            }) {
                add("field", word(part.trim_start()).to_string(), depth);
            }
        }
    }
    for (_, p) in open {
        p.into_iter().for_each(|p| out[p].lines.end = lines.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::list;

    #[test]
    fn visual_basic() {
        let s = "Imports System\nPublic Class Box\n  Private a As Integer, B(3) As String\n  Public Property Size As Integer\n  <Old> _\n  Public ReadOnly Property Full(i As Integer) As Boolean\n    Get\n      Return True\n    End Get\n  End Property\n  Public Event Done(x As Integer)\n  Public MustOverride Sub Later()\n  Sub Go(a As Integer)\n    Dim f = Function(x)\n      Return x\n    End Function\n    Dim c As Integer\n    If a Then Exit Sub\n  End Sub\n  Interface I\n    Sub One()\n    Property Two As Integer\n  End Interface\n  Enum Color\n    Red\n  End Enum\nEnd Class";
        assert_eq!(
            list("Visual Basic", s),
            [
                "import System 1-1",
                "class Box 2-27",
                ".field a 3-3",
                ".field B 3-3",
                ".property Size 4-4",
                ".property Full(i As Integer) 5-10",
                ".event Done 11-11",
                ".method Later() 12-12",
                ".method Go(a As Integer) 13-19",
                ".interface I 20-23",
                "..method One() 21-21",
                "..property Two 22-22",
                ".enum Color 24-26"
            ]
        );
    }

    #[test]
    fn older_basic() {
        let s = "Private Type Pair\n  a As Long\nEnd Type\nPublic Declare PtrSafe Function Beep Lib \"k\" (ByVal a As Long) As Long\nPublic Property Get Name() As String\n  Name = x\nEnd Property\nPublic Property Let Name(v As String)\nEnd Property\nFunction F()\nEnd Function";
        assert_eq!(
            list("Visual Basic", s),
            ["struct Pair 1-3", "declaration Beep 4-4", "property Get Name 5-7", "property Let Name 8-9", "method F() 10-11"]
        );
    }
}
