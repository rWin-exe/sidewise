//! Reads XML strictly and HTML the way browsers do: forgiving.
use super::{DEEPEST, Part};

/// HTML elements that never have an end tag.
const VOID: [&str; 14] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
/// HTML elements whose content is no markup.
const RAW: [&str; 4] = ["script", "style", "textarea", "title"];
/// Attributes that tell elements of the same kind apart, the best ones first.
const NAMES: [&str; 14] = [
    "x:name",
    "name",
    "id",
    "x:key",
    "key",
    "include",
    "update",
    "remove",
    "android:id",
    "android:name",
    "project",
    "match",
    "ref",
    "class",
];

/// Tags like `<li>` end where the next one of these starts.
fn ended_by(open: &str, next: &str) -> bool {
    match open {
        "li" | "option" | "p" => open == next,
        "dt" | "dd" => matches!(next, "dt" | "dd"),
        "td" | "th" => matches!(next, "td" | "th" | "tr" | "tbody" | "tfoot"),
        "tr" => matches!(next, "tr" | "tbody" | "tfoot"),
        "thead" | "tbody" => matches!(next, "tbody" | "tfoot"),
        _ => false,
    }
}

/// The end of the tag that starts `s`; a `>` in quotes doesn't count.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    let mut before = ' ';
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '>' => return Some(i + 1),
            None if (c == '"' || c == '\'') && before == '=' => quote = Some(c),
            None => {}
        }
        if !c.is_whitespace() {
            before = c;
        }
    }
    // A quote was never closed: take the first bracket after all.
    s.find('>').map(|i| i + 1)
}

/// The value of the best attribute to call the element by.
fn title(tag: &str) -> Option<&str> {
    let mut best: Option<(usize, &str)> = None;
    let mut rest = tag;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim_end().rsplit(|c: char| c.is_whitespace() || c == '"' || c == '\'').next().unwrap_or("").to_lowercase();
        let value = rest[eq + 1..].trim_start();
        let (value, after) = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split_once(q).unwrap_or((&value[1..], "")),
            _ => value.split_at(value.find(|c: char| c.is_whitespace()).unwrap_or(value.len())),
        };
        rest = after;
        if let Some(rank) = NAMES.iter().position(|n| *n == key)
            && best.is_none_or(|b| rank < b.0)
            && !value.trim().is_empty()
        {
            best = Some((rank, value.trim()));
        }
    }
    best.map(|b| b.1)
}

/// `None` when XML isn't well formed.
pub fn read(text: &str, html: bool) -> Option<Vec<Part>> {
    let mut out: Vec<Part> = Vec::new();
    // The name of every open element and its place in the list.
    let mut open: Vec<(String, Option<usize>)> = Vec::new();
    let mut line = 0;
    let mut i = 0;
    while let Some(p) = text[i..].find('<') {
        let at = i + p;
        line += text[i..at].matches('\n').count();
        let s = &text[at..];
        let skip = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>"), ("<%", "%>"), ("<!", ">")];
        let special = skip.iter().find(|x| s.starts_with(x.0) && (html || x.0 != "<%"));
        let real = special.is_some() || s[1..].starts_with(|c: char| c.is_alphabetic() || matches!(c, '/' | '_' | ':'));
        let len = match special {
            Some(x) => s.find(x.1).map(|n| n + x.1.len()),
            None if real => tag_end(s),
            None => None,
        };
        let len = match len {
            Some(n) => n,
            None if !html => return None,
            // A lonely "<" is text, and what never ends hides the rest.
            None => {
                if special.is_some() {
                    break;
                }
                i = at + 1;
                continue;
            }
        };
        let last = line + s[..len].matches('\n').count();
        let mut end = at + len;
        let tag = &s[1..len - 1];
        if special.is_some() {
            // The declaration of a document may hold brackets of its own.
            if s.starts_with("<!DOCTYPE") && s[..len].contains('[') {
                end = at + s.find("]>")? + 2;
            }
        } else if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            let hit = if html {
                open.iter().rposition(|o| o.0.eq_ignore_ascii_case(name))
            } else {
                open.len().checked_sub(1).filter(|k| open[*k].0 == name)
            };
            match hit {
                Some(k) => {
                    let inner = open.split_off(k);
                    for (n, (_, part)) in inner.into_iter().enumerate() {
                        if let Some(p) = part {
                            // Elements without an end of their own stop before this one.
                            out[p].lines.end = if n == 0 { last + 1 } else { (line + 1).max(out[p].lines.end) };
                        }
                    }
                }
                None if html => {}
                None => return None,
            }
        } else {
            let name: String = tag.chars().take_while(|c| !c.is_whitespace() && *c != '/').collect();
            let low = name.to_lowercase();
            while html && open.last().is_some_and(|o| ended_by(&o.0.to_lowercase(), &low)) {
                if let Some((_, Some(p))) = open.pop() {
                    out[p].lines.end = (line + 1).max(out[p].lines.end);
                }
            }
            let part = (open.len() < DEEPEST).then(|| {
                let shown = title(&tag[name.len()..]).map_or(name.clone(), |t| format!("{name} “{t}”"));
                out.push(Part { name: shown, what: "element", depth: open.len(), lines: line..last + 1 });
                out.len() - 1
            });
            if !tag.ends_with('/') && !(html && VOID.contains(&low.as_str())) {
                if html && RAW.contains(&low.as_str()) {
                    let close = format!("</{low}");
                    let found = text[end..]
                        .char_indices()
                        .find(|(k, c)| *c == '<' && text[end + k..].get(..close.len()).is_some_and(|t| t.eq_ignore_ascii_case(&close)));
                    end = found.map_or(text.len(), |(k, _)| end + k);
                }
                open.push((name, part));
            }
        }
        line += text[at..end].matches('\n').count();
        i = end;
    }
    if !html {
        return open.is_empty().then_some(out);
    }
    let last = text.matches('\n').count() + 1;
    open.iter().filter_map(|o| o.1).for_each(|p| out[p].lines.end = last);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::list;
    use super::*;

    #[test]
    fn xml() {
        let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE a [ <!ELEMENT b (c)> ]>\n<a>\n<b id=\"q\"\n note='a > b'/>\n<c Condition = \"x\" Include='y'>\n</c>\n<![CDATA[ <no> ]]></a>";
        assert_eq!(list("XML", s), ["element a 3-8", ".element b “q” 4-5", ".element c “y” 6-7"]);
        for bad in ["<a><b></a>", "<a>", "</a>", "<a", "a < b", "<!-- a"] {
            assert!(read(bad, false).is_none(), "{bad}");
        }
        assert_eq!(read("", false).unwrap().len(), 0);
    }

    #[test]
    fn html() {
        assert_eq!(list("HTML", "<!DOCTYPE html>\n<p>a<br>b</p>").len(), 2);
        let s = "<UL class=x>\n<li>one\n<li>two < 3\n</ul>\n<script>if (a<b) \"</p>\"\n</script>\n</b>\n<div data-id=1 id=2><%= a > 1 %>\n<table><tr><td>1<td>2<tr><td>3</table>\n<div>";
        assert_eq!(
            list("HTML", s),
            [
                "element UL “x” 1-4",
                ".element li 2-3",
                ".element li 3-4",
                "element script 5-6",
                "element div “2” 8-10",
                ".element table 9-9",
                "..element tr 9-9",
                "...element td 9-9",
                "...element td 9-9",
                "..element tr 9-9",
                "...element td 9-9",
                ".element div 10-10"
            ]
        );
    }
}
