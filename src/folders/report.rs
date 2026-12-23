//! Writes a folder comparison as a web page.
use super::scan::{Item, State, Tree};
use crate::text::doc::size_text;
use crate::text::export::escape;
use crate::when::date_text;
use std::fmt::Write;
use std::path::PathBuf;

/// Lists everything that differs; equal files are only counted.
pub fn html(t: &Tree, roots: &[PathBuf; 2]) -> String {
    let names = [0, 1].map(|s: usize| escape(&roots[s].display().to_string()));
    let equal = t.items.iter().filter(|i| !i.dir && i.state == State::Same).count();
    let mut s = String::new();
    let _ = write!(
        s,
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{0} – {1}</title>\n<style>\n\
         body{{font:14px system-ui,sans-serif;margin:24px;color:#1c1c1c;background:#fff}}\n\
         h1{{font-size:18px;margin:0 0 4px}} p{{color:#666;margin:0 0 16px}}\n\
         table{{border-collapse:collapse;width:100%}} th{{text-align:left;padding:6px 8px;background:#eef0f4;word-break:break-all}}\n\
         td{{padding:3px 8px;border-bottom:1px solid #eee;word-break:break-word}} td.r{{text-align:right;white-space:nowrap}}\n\
         .m{{background:#0096fa22}} .a{{background:#4beb0022}} .d{{background:#ff507822}}\n\
         </style></head><body>\n<h1>{0} – {1}</h1>\n<p>{equal} equal files are not listed.</p>\n\
         <table><tr><th>Name</th><th>State</th><th colspan=\"2\">{0}</th><th colspan=\"2\">{1}</th></tr>\n",
        names[0], names[1]
    );
    let one = |i: &Item| matches!(i.state, State::OnlyLeft | State::OnlyRight);
    // Folders that are on both sides say nothing by themselves.
    for i in t.items.iter().skip(1).filter(|i| i.state != State::Same && (!i.dir || one(i))) {
        let (class, say) = match i.state {
            State::Modified => ("m", "changed"),
            State::OnlyLeft => ("d", "only on the left"),
            State::OnlyRight => ("a", "only on the right"),
            _ => ("", "could not be compared"),
        };
        let slash = if i.dir { "/" } else { "" };
        let _ = write!(s, "<tr class=\"{class}\"><td>{}{slash}</td><td>{say}</td>", escape(&i.rel.display().to_string()));
        for m in &i.side {
            let (size, date) = match m {
                Some(m) if !i.dir => (size_text(m.size), m.time.map_or(String::new(), date_text)),
                _ => Default::default(),
            };
            let _ = write!(s, "<td class=\"r\">{size}</td><td>{date}</td>");
        }
        s.push_str("</tr>\n");
    }
    s.push_str("</table>\n</body></html>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::super::scan::tests::{both, scan};

    #[test]
    fn differences_are_listed() {
        let roots = both();
        let page = super::html(&scan(&roots, &Default::default()), &roots);
        let changed = format!("{}</td><td>changed", crate::testing::native("sub/edit.txt"));
        for part in [changed.as_str(), "new/</td><td>only on the left", "gone.txt</td><td>only on the right", "1 equal files"] {
            assert!(page.contains(part), "{part}");
        }
        assert!(!page.contains("same.txt"));
    }
}
