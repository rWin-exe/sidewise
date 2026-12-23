//! A small colorizer that also tells the comparison where comments are.
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Comment,
    Text,
    Number,
    Keyword,
    Tag,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub tok: Tok,
}

/// How the parts of a file are nested, for the structure list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    None,
    Braces,
    Indented,
    Basic,
    Pascal,
    Markup,
}

struct Grammar {
    name: &'static str,
    ends: &'static str,
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    /// Quotes that end on the same line.
    quotes: &'static str,
    /// Texts that may run over several lines: start and end.
    long: &'static [(&'static str, &'static str)],
    /// A quote that may also run on over several lines.
    lasting: Option<char>,
    /// A backslash keeps a quote from ending the text.
    escapes: bool,
    fold_case: bool,
    words: &'static str,
    shape: Shape,
}

const PLAIN: Grammar = Grammar {
    name: "Plain text",
    ends: "",
    line: &[],
    block: &[],
    quotes: "",
    long: &[],
    lasting: None,
    escapes: false,
    fold_case: false,
    words: "",
    shape: Shape::None,
};

/// Well-known files that are named without an ending.
const SETTINGS_FILES: &str = "makefile gnumakefile dockerfile containerfile justfile gemfile rakefile podfile vagrantfile procfile cmakelists.txt \
     .gitignore .gitattributes .gitconfig .gitmodules .dockerignore .npmignore .npmrc .editorconfig .env .bashrc .bash_profile .bash_aliases \
     .profile .zshrc .zprofile .inputrc .curlrc .wgetrc config credentials fstab hosts pkgbuild";

const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];

static LANGS: &[Grammar] = &[
    PLAIN,
    Grammar {
        name: "C#",
        ends: "cs csx",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"'",
        long: &[("\"\"\"", "\"\"\""), ("@\"", "\""), ("$@\"", "\"")],
        escapes: true,
        words: "abstract as async await base bool break byte case catch char checked class const continue decimal default delegate do double dynamic else enum event explicit extern false finally fixed float for foreach get goto if implicit in init int interface internal is lock long nameof namespace new null object operator out override params partial private protected public readonly record ref return sbyte sealed set short sizeof stackalloc static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using value var virtual void volatile when where while yield",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "C / C++",
        ends: "c h cc cpp cxx hpp hh hxx inl ino m mm",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"'",
        long: &[("R\"(", ")\"")],
        escapes: true,
        words: "alignas alignof auto bool break case catch char class co_await co_return co_yield concept const consteval constexpr const_cast continue decltype default delete do double dynamic_cast else enum explicit export extern false final float for friend goto if inline int long mutable namespace new noexcept nullptr operator override private protected public register reinterpret_cast requires return short signed sizeof static static_assert static_cast struct switch template this thread_local throw true try typedef typeid typename union unsigned using virtual void volatile wchar_t while define elif endif ifdef ifndef include pragma undef NULL",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "CSS",
        ends: "css scss less",
        line: &[],
        block: C_BLOCK,
        quotes: "\"'",
        escapes: true,
        words: "auto block bold center flex grid important inherit initial inline none normal solid import media font-face keyframes supports",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "Go",
        ends: "go",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"'",
        long: &[("`", "`")],
        escapes: true,
        words: "append bool break byte case chan const continue default defer else error fallthrough false float32 float64 for func go goto if import int int32 int64 interface len make map new nil package range return rune select string struct switch true type uint uint32 uint64 var",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "HTML",
        ends: "html htm xhtml vue aspx cshtml razor jsp",
        block: &[("<!--", "-->")],
        quotes: "\"'",
        shape: Shape::Markup,
        ..PLAIN
    },
    Grammar {
        name: "Java",
        ends: "java kt kts scala groovy gradle",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"'",
        long: &[("\"\"\"", "\"\"\"")],
        escapes: true,
        words: "abstract assert boolean break byte case catch char class const continue data def default do double else enum extends false final finally float for fun goto if implements import in instanceof int interface is lateinit long native new null object open override package private protected public record return sealed short static strictfp super switch synchronized this throw throws transient true try val var void volatile when while",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "JavaScript",
        ends: "js jsx mjs cjs ts tsx mts cts dart",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"'",
        long: &[("`", "`")],
        escapes: true,
        words: "abstract any as async await boolean break case catch class const constructor continue debugger declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface is keyof let namespace never new null number of package private protected public readonly return set static string super switch symbol this throw true try type typeof undefined unknown var void while with yield",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "JSON",
        ends: "json json5 jsonc ipynb webmanifest",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"",
        escapes: true,
        words: "true false null",
        ..PLAIN
    },
    Grammar {
        name: "Pascal",
        ends: "pas dpr dpk pp lpr inc dfm",
        line: &["//"],
        block: &[("{", "}"), ("(*", "*)")],
        quotes: "'",
        fold_case: true,
        words: "absolute abstract and array as asm begin boolean break byte case cardinal char class const constructor continue default destructor div do double downto dynamic else end except exit export exports external false file final finalization finally for forward function goto if implementation in inherited initialization integer interface is label library mod nil not object of on operator or out overload override packed private procedure program property protected public published raise read record repeat resourcestring result self set shl shr stored string then threadvar to true try type unit until uses var virtual while with write xor",
        shape: Shape::Pascal,
        ..PLAIN
    },
    Grammar {
        name: "PHP",
        ends: "php phtml php5 php7",
        line: &["//", "#"],
        block: C_BLOCK,
        quotes: "\"'",
        escapes: true,
        words: "abstract and array as break callable case catch class clone const continue declare default do echo else elseif empty endfor endforeach endif endswitch endwhile enum extends false final finally fn for foreach function global goto if implements include include_once instanceof insteadof interface isset list match namespace new null or print private protected public readonly require require_once return static switch this throw trait true try unset use var while xor yield",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "Python",
        ends: "py pyw pyi",
        line: &["#"],
        quotes: "\"'",
        long: &[("\"\"\"", "\"\"\""), ("'''", "'''")],
        escapes: true,
        words: "and as assert async await break case class continue def del elif else except False finally for from global if import in is lambda match None nonlocal not or pass raise return self True try while with yield",
        shape: Shape::Indented,
        ..PLAIN
    },
    Grammar {
        name: "Rust",
        ends: "rs",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"'",
        long: &[("br#\"", "\"#"), ("br\"", "\""), ("r##\"", "\"##"), ("r#\"", "\"#"), ("r\"", "\"")],
        lasting: Some('"'),
        escapes: true,
        words: "as async await bool break char const continue crate dyn else enum extern f32 f64 false fn for i32 i64 if impl in isize let loop match mod move mut pub ref return self Self static str String struct super trait true type u8 u32 u64 unsafe use usize where while",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "Script / settings",
        ends: "sh bash zsh fish rb pl ps1 psm1 bat cmd yml yaml toml ini conf cfg properties env mk cmake dockerfile service desktop",
        line: &["#"],
        quotes: "\"'",
        escapes: true,
        words: "begin break case class continue def do done echo elif else elsif end esac exit export false fi for foreach function if in local module param require return self set then true unless until while",
        ..PLAIN
    },
    Grammar {
        name: "SQL",
        ends: "sql ddl pks pkb",
        line: &["--"],
        block: C_BLOCK,
        quotes: "'\"",
        fold_case: true,
        words: "add all alter and any as asc begin between bigint bit by case cast char check column commit constraint count create cross cursor date datetime decimal declare default delete desc distinct drop else end exec execute exists foreign from full function go grant group having identity if in index inner insert int into is join key left like limit max min not null number numeric nvarchar on or order outer primary procedure references replace return returns right rollback row select set sum table then timestamp top transaction trigger union unique update use values varchar view when where while with",
        ..PLAIN
    },
    Grammar {
        name: "Swift",
        ends: "swift",
        line: &["//"],
        block: C_BLOCK,
        quotes: "\"",
        long: &[("\"\"\"", "\"\"\"")],
        escapes: true,
        words: "as associatedtype async await break case catch class continue default defer deinit do else enum extension false fileprivate final for func get guard if import in init inout internal is lazy let mutating nil open operator override private protocol public repeat rethrows return self Self set static struct subscript super switch throw throws true try typealias unowned var weak where while",
        shape: Shape::Braces,
        ..PLAIN
    },
    Grammar {
        name: "Visual Basic",
        ends: "vb bas vbs cls frm",
        line: &["'"],
        quotes: "\"",
        fold_case: true,
        words: "addhandler addressof and andalso as boolean byref byte byval call case catch char class const continue date decimal declare default delegate dim directcast do double each else elseif end enum erase error event exit false finally for friend function get gettype global gosub goto handles if implements imports in inherits integer interface is isnot let lib like long loop me mod module mustinherit mustoverride mybase myclass namespace new next not nothing object of on operator option optional or orelse overloads overridable overrides partial private property protected public raiseevent readonly redim rem resume return select set shadows shared short single static step stop string structure sub synclock then throw to true try trycast typeof using variant when while with withevents xor",
        shape: Shape::Basic,
        ..PLAIN
    },
    Grammar {
        name: "XML",
        ends: "xml xaml svg csproj vbproj fsproj vcxproj props targets config resx xsl xslt xsd wsdl plist nuspec wxs ui",
        block: &[("<!--", "-->")],
        quotes: "\"'",
        long: &[("<![CDATA[", "]]>")],
        shape: Shape::Markup,
        ..PLAIN
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Lang(u8);

impl Lang {
    pub fn all() -> impl Iterator<Item = Lang> {
        (0..LANGS.len() as u8).map(Lang)
    }

    pub fn named(name: &str) -> Option<Lang> {
        Lang::all().find(|l| l.name() == name)
    }

    pub fn of(path: &Path) -> Lang {
        let text = |s: Option<&std::ffi::OsStr>| s.map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
        let (name, ext) = (text(path.file_name()), text(path.extension()));
        if SETTINGS_FILES.split_whitespace().any(|n| n == name) {
            return Lang::named("Script / settings").unwrap_or_default();
        }
        Lang::all().find(|l| l.grammar().ends.split(' ').any(|e| e == ext && !e.is_empty())).unwrap_or_default()
    }

    /// The language of a file whose name says nothing, from its first line.
    pub fn guess(path: Option<&Path>, first: &str) -> Lang {
        let lang = path.map_or(Lang::default(), Lang::of);
        if lang != Lang::default() {
            return lang;
        }
        let start = first.trim_start_matches('\u{feff}').trim_start();
        let name = if start.starts_with("<?xml") {
            "XML"
        } else if start.to_lowercase().starts_with("<!doctype html") {
            "HTML"
        } else if start.starts_with("<?php") {
            "PHP"
        } else if start.starts_with("#!") {
            if start.contains("python") { "Python" } else { "Script / settings" }
        } else {
            return lang;
        };
        Lang::named(name).unwrap_or_default()
    }

    fn grammar(self) -> &'static Grammar {
        &LANGS[self.0 as usize]
    }

    pub fn name(self) -> &'static str {
        self.grammar().name
    }

    pub fn shape(self) -> Shape {
        self.grammar().shape
    }

    fn words(self) -> &'static HashSet<&'static str> {
        static SETS: OnceLock<Vec<HashSet<&'static str>>> = OnceLock::new();
        &SETS.get_or_init(|| LANGS.iter().map(|g| g.words.split(' ').collect()).collect())[self.0 as usize]
    }
}

/// What is still open at the end of a line.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Open {
    #[default]
    Nothing,
    Comment(u8),
    Text(u8),
    /// A text in lasting quotes.
    Quote,
}

/// The colors of a whole text, kept up to date line by line.
#[derive(Clone, Default, Debug)]
pub struct Highlight {
    lang: Lang,
    pub spans: Vec<Vec<Span>>,
    ends: Vec<Open>,
}

impl Highlight {
    pub fn new(lang: Lang, lines: &[String]) -> Highlight {
        let mut open = Open::Nothing;
        let mut h = Highlight { lang, spans: Vec::with_capacity(lines.len()), ends: Vec::with_capacity(lines.len()) };
        for l in lines {
            h.spans.push(one_line(lang, l, &mut open));
            h.ends.push(open);
        }
        h
    }

    /// What a line is still part of when it starts: a comment or a text.
    pub fn starts_in(&self, n: usize) -> Option<Tok> {
        match self.ends[n.checked_sub(1)?] {
            Open::Nothing => None,
            Open::Comment(_) => Some(Tok::Comment),
            Open::Text(_) | Open::Quote => Some(Tok::Text),
        }
    }

    /// Follows an edit: `old` lines at `at` became `new` lines.
    pub fn update(&mut self, lines: &[String], at: usize, old: usize, new: usize) {
        self.spans.splice(at..at + old, std::iter::repeat_with(Vec::new).take(new));
        self.ends.splice(at..at + old, std::iter::repeat_n(Open::Nothing, new));
        let mut open = if at == 0 { Open::Nothing } else { self.ends[at - 1] };
        for (n, line) in lines.iter().enumerate().skip(at) {
            let was = self.ends[n];
            self.spans[n] = one_line(self.lang, line, &mut open);
            self.ends[n] = open;
            // Behind the edit nothing changes once a line ends as it did before.
            if n >= at + new && was == open {
                break;
            }
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The place behind the quote `c` that ends the text in `s`.
fn text_end(s: &str, c: char, escapes: bool) -> Option<usize> {
    let mut esc = false;
    for (k, d) in s.char_indices() {
        if esc {
            esc = false;
        } else if d == '\\' && escapes {
            esc = true;
        } else if d == c {
            return Some(k + c.len_utf8());
        }
    }
    None
}

/// The length of a JavaScript pattern such as `/a[/]b/g` at the start of
/// `s`, unless the slash more likely divides something in `before`.
fn pattern(s: &str, before: &str) -> Option<usize> {
    let before = before.trim_end();
    let word = &before[before.rfind(|c: char| !is_word(c)).map_or(0, |p| p + before[p..].chars().next().map_or(1, char::len_utf8))..];
    let fits = match before.chars().next_back() {
        None => true,
        Some(c) if is_word(c) => {
            ["return", "typeof", "case", "in", "of", "delete", "void", "throw", "else", "do", "yield", "await"].contains(&word)
        }
        Some(c) => "(,=:[!&|?{;+-*%~^".contains(c),
    };
    if !fits {
        return None;
    }
    let (mut esc, mut set) = (false, false);
    for (k, c) in s.char_indices().skip(1) {
        match c {
            _ if esc => esc = false,
            '\\' => esc = true,
            '[' => set = true,
            ']' => set = false,
            '/' if !set => {
                let flags = s[k + 1..].find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len() - k - 1);
                return (k > 1).then_some(k + 1 + flags);
            }
            _ => {}
        }
    }
    None
}

fn one_line(lang: Lang, s: &str, open: &mut Open) -> Vec<Span> {
    let g = lang.grammar();
    let mut out: Vec<Span> = Vec::new();
    if lang == Lang::default() {
        return out;
    }
    let markup = g.shape == Shape::Markup;
    let mut i = 0;
    while i < s.len() {
        let (tok, end) = match *open {
            Open::Quote => {
                let stop = text_end(&s[i..], g.lasting.unwrap_or('"'), g.escapes);
                if stop.is_some() {
                    *open = Open::Nothing;
                }
                let stop = stop.map_or(s.len(), |n| i + n);
                out.push(Span { range: i..stop, tok: Tok::Text });
                i = stop;
                continue;
            }
            Open::Nothing => (Tok::Text, ""),
            Open::Comment(k) => (Tok::Comment, g.block[k as usize].1),
            Open::Text(k) => (Tok::Text, g.long[k as usize].1),
        };
        if !end.is_empty() {
            let stop = match s[i..].find(end) {
                Some(p) => {
                    *open = Open::Nothing;
                    i + p + end.len()
                }
                None => s.len(),
            };
            out.push(Span { range: i..stop, tok });
            i = stop;
            continue;
        }
        let rest = &s[i..];
        let c = rest.chars().next().unwrap();
        if c == ' ' || c == '\t' {
            i += 1;
            continue;
        }
        // Texts that start with a letter, such as r"…", must not be behind one.
        let long = g.long.iter().position(|l| rest.starts_with(l.0)).filter(|_| !is_word(c) || !s[..i].ends_with(is_word));
        if is_word(c) && long.is_none() {
            let mut n = rest.find(|x: char| !(is_word(x) || (x == '-' && g.name == "CSS"))).unwrap_or(rest.len());
            // C++ writes large numbers as 1'000'000.
            while g.name == "C / C++"
                && c.is_ascii_digit()
                && rest[n..].starts_with('\'')
                && rest[n + 1..].starts_with(|x: char| x.is_ascii_hexdigit())
            {
                n += 1 + rest[n + 1..].find(|x: char| !is_word(x)).unwrap_or(rest.len() - n - 1);
            }
            let w = &rest[..n];
            let tok = if c.is_ascii_digit() {
                Some(Tok::Number)
            } else if markup {
                s[..i].trim_end_matches('/').ends_with('<').then_some(Tok::Tag)
            } else {
                let known = if g.fold_case { lang.words().contains(w.to_lowercase().as_str()) } else { lang.words().contains(w) };
                known.then_some(Tok::Keyword)
            };
            if let Some(tok) = tok {
                out.push(Span { range: i..i + n, tok });
            }
            i += n;
            continue;
        }
        // Long texts first: three quotes are more than one.
        if let Some(k) = long {
            *open = Open::Text(k as u8);
            let start = i;
            i += g.long[k].0.len();
            let stop = match s[i..].find(g.long[k].1) {
                Some(p) => {
                    *open = Open::Nothing;
                    i + p + g.long[k].1.len()
                }
                None => s.len(),
            };
            out.push(Span { range: start..stop, tok: Tok::Text });
            i = stop;
            continue;
        }
        if let Some(k) = g.block.iter().position(|b| rest.starts_with(b.0)) {
            let after = i + g.block[k].0.len();
            let stop = match s[after..].find(g.block[k].1) {
                Some(p) => after + p + g.block[k].1.len(),
                None => {
                    *open = Open::Comment(k as u8);
                    s.len()
                }
            };
            out.push(Span { range: i..stop, tok: Tok::Comment });
            i = stop;
            continue;
        }
        if g.line.iter().any(|m| rest.starts_with(m)) {
            out.push(Span { range: i..s.len(), tok: Tok::Comment });
            break;
        }
        if c == '/' && g.name == "JavaScript" {
            if let Some(n) = pattern(rest, &s[..i]) {
                out.push(Span { range: i..i + n, tok: Tok::Text });
                i += n;
                continue;
            }
        }
        let quote = g.quotes.contains(c)
            && match g.name {
                // A single quote may also start a lifetime; a letter closes soon.
                "Rust" if c == '\'' => rest[1..].starts_with('\\') || rest.chars().nth(2) == Some('\''),
                // Between the tags quotes are ordinary signs.
                _ if markup => s[..i].trim_end().ends_with('='),
                _ => true,
            };
        if quote {
            let end = text_end(&rest[1..], c, g.escapes);
            if end.is_none() && g.lasting == Some(c) {
                *open = Open::Quote;
            }
            let j = end.map_or(s.len(), |n| i + 1 + n);
            out.push(Span { range: i..j, tok: Tok::Text });
            i = j;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::random;

    fn lines(s: &str) -> Vec<String> {
        s.split('\n').map(String::from).collect()
    }

    #[test]
    fn comments_and_strings() {
        let h = Highlight::new(Lang::named("C#").unwrap(), &lines("a \"//no\" // yes\n/* one\ntwo */ b\n@\"x\ny\" int"));
        assert_eq!((h.spans[0][0].tok, h.spans[0][1].range.clone()), (Tok::Text, 9..15));
        assert_eq!((h.spans[1][0].tok, h.spans[2][0].range.clone()), (Tok::Comment, 0..6));
        assert_eq!((h.spans[4][0].clone(), h.spans[4][1].tok), (Span { range: 0..2, tok: Tok::Text }, Tok::Keyword));
        let r = Highlight::new(Lang::named("Rust").unwrap(), &lines("fn f<'a>(x: &'a str) { 'x' }"));
        assert_eq!(r.spans[0].iter().filter(|s| s.tok == Tok::Text).count(), 1);
        let p = Highlight::new(Lang::named("Pascal").unwrap(), &lines("{ note }\nBegin x := 'a'; // end"));
        assert_eq!(p.spans.concat().iter().map(|s| s.tok).collect::<Vec<_>>(), [Tok::Comment, Tok::Keyword, Tok::Text, Tok::Comment]);
    }

    #[test]
    fn languages_are_recognized() {
        let of = |n: &str| Lang::of(Path::new(n)).name();
        assert_eq!(
            (of("a.CS"), of("b.tsx"), of("web.config"), of("a.unknown"), of("LICENSE")),
            ("C#", "JavaScript", "XML", "Plain text", "Plain text")
        );
        for n in ["x/Dockerfile", "Makefile", ".gitignore", "CMakeLists.txt", ".git/config", "app.dockerfile"] {
            assert_eq!(of(n), "Script / settings", "{n}");
        }
        assert_eq!(Lang::guess(None, "#!/usr/bin/env python3").name(), "Python");
        assert_eq!(Lang::guess(Some(Path::new("a.sql")), "<?xml").name(), "SQL");
        assert_eq!(Lang::all().map(Lang::name).collect::<HashSet<_>>().len(), LANGS.len());
    }

    /// The texts found in one line.
    fn texts(lang: &str, s: &str) -> Vec<String> {
        let h = Highlight::new(Lang::named(lang).unwrap(), &[s.to_string()]);
        h.spans[0].iter().filter(|x| x.tok == Tok::Text).map(|x| s[x.range.clone()].to_string()).collect()
    }

    #[test]
    fn special_texts() {
        assert_eq!(texts("JavaScript", "a = b.replace(/[/\"]+/g, x) / 2 / c"), ["/[/\"]+/g"]);
        assert_eq!(texts("JavaScript", "x = (a + b) / c / d; return /'/.test(y)"), ["/'/"]);
        assert_eq!(texts("HTML", "<p title='a \"b\"'>it's \"so\"</p>"), ["'a \"b\"'"]);
        assert_eq!(texts("C / C++", "x = 1'000'000; y = 0xFF'FF; c = 'a'; s = R\"(a\"b)\";"), ["'a'", "R\"(a\"b)\""]);
        assert_eq!(texts("Rust", "f(r#\"a\"b\"#, 'x', '\\'', &'a str, br\"\\\")"), ["r#\"a\"b\"#", "'x'", "'\\''", "br\"\\\""]);
        let h = Highlight::new(Lang::named("Rust").unwrap(), &lines("a(\"one\ntwo \\\" {\nend\", 5)"));
        assert_eq!((h.starts_in(0), h.starts_in(1), h.starts_in(2)), (None, Some(Tok::Text), Some(Tok::Text)));
        assert_eq!((h.spans[2][0].range.clone(), h.spans[2][1].tok), (0..4, Tok::Number));
    }

    /// After any edit the colors must be the same as if read afresh.
    #[test]
    fn following_edits() {
        follows("C#", ["a", "/* b", "c */", "@\"d", "e\"", "\"\"\" x", "", "int f; // g"]);
        follows("Rust", ["a", "/* b", "c */", "\"d", "e\"", "r#\" x", "", "\"# let f; // g"]);
    }

    fn follows(lang: &str, some: [&str; 8]) {
        let lang = Lang::named(lang).unwrap();
        let mut next = random(77);
        let mut text: Vec<String> = (0..12).map(|i| some[i % some.len()].to_string()).collect();
        let mut h = Highlight::new(lang, &text);
        for _ in 0..3000 {
            let at = next(text.len());
            let old = next((text.len() - at).min(4) + 1);
            let new = next(4);
            if text.len() - old + new == 0 || text.len() > 60 && new > old {
                continue;
            }
            text.splice(at..at + old, (0..new).map(|_| some[next(some.len())].to_string()));
            h.update(&text, at, old, new);
            let fresh = Highlight::new(lang, &text);
            assert_eq!((&h.spans, &h.ends), (&fresh.spans, &fresh.ends));
        }
    }
}
