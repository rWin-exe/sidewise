//! Writes a comparison as a web page or as a patch.
use super::diff::{compare, Diff, Kind, Region, Rules, Side};
use super::runs::Effort;
use std::fmt::Write;
use std::ops::Range;

/// Equal lines shown around a change, as in most patch files.
const AROUND: usize = 3;

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn marked(line: &str, marks: &[Range<usize>]) -> String {
    let (mut s, mut at) = (String::new(), 0);
    for r in marks.iter().filter(|r| !r.is_empty()) {
        let _ = write!(s, "{}<b>{}</b>", escape(&line[at..r.start]), escape(&line[r.clone()]));
        at = r.end;
    }
    s + &escape(&line[at..])
}

pub struct Report<'a> {
    pub names: Vec<String>,
    pub sides: Vec<Side<'a>>,
    pub regions: &'a [Region],
    pub diffs: &'a [Diff],
    pub rules: &'a Rules,
    /// Changed, new and missing, as `#rrggbbaa`.
    pub colors: [String; 3],
    pub whole: bool,
}

/// A page with the texts side by side that opens in any browser and prints well.
pub fn html(r: &Report) -> String {
    let n = r.sides.len();
    let mut s = String::new();
    let count = r.regions.iter().filter(|x| !x.ignored).count();
    let title = escape(&r.names.join(" – "));
    let _ = write!(
        s,
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title>\n<style>\n\
         body{{font:14px system-ui,sans-serif;margin:24px;color:#1c1c1c;background:#fff}}\n\
         h1{{font-size:18px;margin:0 0 4px}} p{{color:#666;margin:0 0 16px}}\n\
         table{{border-collapse:collapse;width:100%;table-layout:fixed;font:12px/1.45 ui-monospace,Consolas,monospace}}\n\
         th{{text-align:left;padding:6px 8px;background:#eef0f4;font:600 13px system-ui,sans-serif;word-break:break-all}}\n\
         td{{padding:0 8px;vertical-align:top;white-space:pre-wrap;word-break:break-word}}\n\
         td.n{{width:44px;padding:0 6px;text-align:right;color:#8a8f98;background:#f6f7f9;user-select:none}} col.n{{width:56px}}\n\
         tr.gap td{{background:#eef0f4;color:#666;text-align:center;padding:3px}}\n\
         .m{{background:{}}} .a{{background:{}}} .d{{background:{}}} .c{{box-shadow:inset 3px 0 #e00}}\n\
         b{{font-weight:inherit;background:rgba(0,120,215,.28);border-radius:2px}} .a b{{background:rgba(60,170,0,.3)}} .d b{{background:rgba(230,40,80,.28)}}\n\
         @media print{{body{{margin:0}} *{{-webkit-print-color-adjust:exact;print-color-adjust:exact}}}}\n\
         </style></head><body>\n<h1>{title}</h1>\n<p>{count} difference{}</p>\n<table><colgroup>",
        r.colors[0],
        r.colors[1],
        r.colors[2],
        if count == 1 { "" } else { "s" },
    );
    s.push_str(&"<col class=\"n\"><col>".repeat(n));
    s.push_str("</colgroup><tr>");
    for name in &r.names {
        let _ = write!(s, "<th colspan=\"2\">{}</th>", escape(name));
    }
    s.push_str("</tr>\n");

    let mut pos = [0usize; 3];
    let same = |s: &mut String, pos: [usize; 3], k: usize| {
        s.push_str("<tr>");
        for (p, side) in r.sides.iter().enumerate() {
            let _ = write!(s, "<td class=\"n\">{}</td><td>{}</td>", pos[p] + k + 1, escape(&side.lines[pos[p] + k]));
        }
        s.push_str("</tr>\n");
    };
    let shown: Vec<&Region> = r.regions.iter().collect();
    for g in 0..=shown.len() {
        let last = g == shown.len();
        let start = if last { r.sides[0].lines.len() } else { shown[g].r[0].start };
        let equal = start - pos[0];
        let (head, tail) = (if g == 0 { 0 } else { AROUND }, if last { 0 } else { AROUND });
        if r.whole || equal <= head + tail + 1 {
            (0..equal).for_each(|k| same(&mut s, pos, k));
        } else {
            (0..head).for_each(|k| same(&mut s, pos, k));
            let _ = writeln!(s, "<tr class=\"gap\"><td colspan=\"{}\">{} equal lines</td></tr>", n * 2, equal - head - tail);
            (equal - tail..equal).for_each(|k| same(&mut s, pos, k));
        }
        if last {
            break;
        }
        let x = shown[g];
        let rows = (0..n).map(|p| x.r[p].len()).max().unwrap_or(0);
        for k in 0..rows {
            s.push_str("<tr>");
            for p in 0..n {
                let l = x.r[p].start + k;
                if l >= x.r[p].end {
                    s.push_str("<td class=\"n\"></td><td></td>");
                    continue;
                }
                let class = if x.ignored { "" } else { region_class(x, n, p) };
                let hard = if x.conflict { " c" } else { "" };
                let marks = if x.ignored { vec![] } else { line_marks(r, p, l) };
                let _ = write!(s, "<td class=\"n\">{}</td><td class=\"{class}{hard}\">{}</td>", l + 1, marked(&r.sides[p].lines[l], &marks));
            }
            s.push_str("</tr>\n");
        }
        pos = [x.r[0].end, x.r[1].end, x.r[2].end];
    }
    s.push_str("</table>\n</body></html>\n");
    s
}

fn region_class(x: &Region, n: usize, p: usize) -> &'static str {
    if n == 2 {
        return match x.kind {
            Kind::Modified => "m",
            Kind::OnlyRight => "a",
            Kind::OnlyLeft => "d",
        };
    }
    // Both outer sides are compared towards the middle, as on screen.
    let g = match p {
        0 if !x.changed[0] => return "",
        2 if !x.changed[1] => return "",
        1 => !x.changed[0] as usize,
        _ => p / 2,
    };
    match (x.r[g * 2].is_empty(), x.r[1].is_empty()) {
        (true, _) => "a",
        (_, true) => "d",
        _ => "m",
    }
}

fn line_marks(r: &Report, p: usize, l: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if p > 0 {
        out.extend(r.diffs[p - 1].marks(r.sides[p - 1], r.sides[p], 1, l, r.rules));
    }
    if p + 1 < r.sides.len() {
        out.extend(r.diffs[p].marks(r.sides[p], r.sides[p + 1], 0, l, r.rules));
    }
    out.sort_by_key(|r| (r.start, r.end));
    // Marks from both neighbours may overlap.
    out.dedup_by(|b, a| {
        let joined = b.start <= a.end;
        if joined {
            a.end = a.end.max(b.end);
        }
        joined
    });
    out
}

/// A patch in the common "unified" form. It holds every difference, also those
/// the current rules hide, so that applying it gives exactly the second text.
pub fn patch(names: [&str; 2], a: &str, b: &str) -> String {
    let cut = |s: &str| -> Vec<String> { s.split_inclusive('\n').map(String::from).collect() };
    let (a, b) = (cut(a), cut(b));
    let rules = Rules { similar_lines: false, ..Rules::default() };
    let blocks = compare(Side { lines: &a, spans: &[] }, Side { lines: &b, spans: &[] }, &rules, &mut Effort::default()).blocks;
    if blocks.is_empty() {
        return String::new();
    }
    // A name with spaces needs a tab behind it to show where it ends.
    let named = |n: &str| if n.contains(' ') { format!("{n}\t") } else { n.to_string() };
    let mut out = format!("--- {}\n+++ {}\n", named(names[0]), named(names[1]));
    let put = |sign: char, l: &str, body: &mut String| {
        body.push(sign);
        body.push_str(l);
        if !l.ends_with('\n') {
            body.push_str("\n\\ No newline at end of file\n");
        }
    };
    let mut g = 0;
    while g < blocks.len() {
        // Changes that are close together share one piece.
        let mut end = g + 1;
        while end < blocks.len() && blocks[end].a.start <= blocks[end - 1].a.end + 2 * AROUND {
            end += 1;
        }
        let (first, last) = (&blocks[g], &blocks[end - 1]);
        let before = AROUND.min(first.a.start);
        let after = AROUND.min(a.len() - last.a.end);
        let (a0, b0) = (first.a.start - before, first.b.start - before);
        let (ca, cb) = (last.a.end + after - a0, last.b.end + after - b0);
        let place = |start: usize, n: usize| if n == 0 { start } else { start + 1 };
        let _ = writeln!(out, "@@ -{},{ca} +{},{cb} @@", place(a0, ca), place(b0, cb));
        let mut at = a0;
        for x in &blocks[g..end] {
            a[at..x.a.start].iter().for_each(|l| put(' ', l, &mut out));
            a[x.a.clone()].iter().for_each(|l| put('-', l, &mut out));
            b[x.b.clone()].iter().for_each(|l| put('+', l, &mut out));
            at = x.a.end;
        }
        a[at..at + after].iter().for_each(|l| put(' ', l, &mut out));
        g = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::diff::regions2;
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.split('\n').map(String::from).collect()
    }

    fn both(a: &str, b: &str) -> (Vec<String>, Vec<String>, Diff) {
        let (a, b) = (lines(a), lines(b));
        let d = compare(Side { lines: &a, spans: &[] }, Side { lines: &b, spans: &[] }, &Rules::default(), &mut Effort::default());
        (a, b, d)
    }

    #[test]
    fn pages() {
        let (a, b, d) = both("one\n<two>\nthree\n4\n5\n6\n7\n8\n9\n10\n11\n12\n", "one\n<too>\nthree\n4\n5\n6\n7\n8\n9\n10\n11\n12\nnew\n");
        let regions = regions2(&d);
        let r = Report {
            names: vec!["a & b".into(), "c".into()],
            sides: vec![Side { lines: &a, spans: &[] }, Side { lines: &b, spans: &[] }],
            regions: &regions,
            diffs: std::slice::from_ref(&d),
            rules: &Rules::default(),
            colors: ["#00f", "#0f0", "#f00"].map(String::from),
            whole: false,
        };
        let s = html(&r);
        assert!(s.contains("a &amp; b – c") && s.contains("2 differences") && s.contains("&lt;t<b>w</b>o&gt;") && s.contains("4 equal lines"));
        assert!(!s.contains("<two>"));
        assert!(!html(&Report { whole: true, ..r }).contains("equal lines"));
    }

    #[test]
    fn patches() {
        let (a, b) = ("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n", "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk\n");
        assert_eq!(patch(["x", "y"], a, b), "--- x\n+++ y\n@@ -1,5 +1,5 @@\n a\n-b\n+B\n c\n d\n e\n@@ -8,3 +8,4 @@\n h\n i\n j\n+k\n");
        assert_eq!(patch(["x", "y"], a, a), "");
        assert!(patch(["my x", "y"], a, b).starts_with("--- my x\t\n+++ y\n"));
    }

    /// The system's own `patch` program must rebuild the right file.
    #[test]
    fn patches_apply() {
        let dir = crate::disk::tests::folder("patch");
        std::fs::create_dir_all(&dir).unwrap();
        if std::process::Command::new("patch").arg("--version").output().is_err() {
            return;
        }
        let mut seed = 5u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..60 {
            let mut make = || -> String {
                let v: Vec<String> = (0..rnd(30)).map(|i| if rnd(4) == 0 { format!("x{}", rnd(9)) } else { format!("line {i}") }).collect();
                v.join("\n") + if rnd(3) == 0 { "" } else { "\n" }
            };
            let (x, y) = (make(), make());
            let (f, p) = (dir.join("f.txt"), dir.join("p.diff"));
            std::fs::write(&f, &x).unwrap();
            std::fs::write(&p, patch(["f.txt", "f.txt"], &x, &y)).unwrap();
            if x == y {
                continue;
            }
            let out = std::process::Command::new("patch").args(["--quiet", "--no-backup-if-mismatch", "-F0"]).arg(&f).arg(&p).output().unwrap();
            let now = std::fs::read_to_string(&f).unwrap_or_default();
            assert_eq!(now, y, "round {round}: {}\n{}", String::from_utf8_lossy(&out.stdout), std::fs::read_to_string(&p).unwrap());
        }
    }
}
