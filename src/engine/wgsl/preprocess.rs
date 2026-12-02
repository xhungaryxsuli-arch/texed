//! WGSL előfeldolgozó: `include "fájl.wgsl";` és struct a structban (`Outer::Inner`).
//!
//! A kimenet sima WGSL, amit a naga fordít. Hiba esetén a sorszámot az eredeti fájlra
//! képezzük vissza (`Preprocessed::origin`).
//!
//! ```wgsl
//! include "common.wgsl";               // egyszer töltődik be, relatív a bekérő fájlhoz
//!
//! struct Sprite {
//!     struct Vertex { @location(0) pos: vec2<f32>, @location(1) uv: vec2<f32> }
//!     struct Out { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> }
//! }                                    // mezők nélküli struct = tiszta névtér, nem kerül a kimenetbe
//!
//! fn vs_main(v: Sprite::Vertex) -> Sprite::Out { ... }
//! ```
//!
//! Átírás: a beágyazott struct kiemelődik `Outer__Inner` néven, az `A::B::C` útvonalak `A__B__C`-vé
//! alakulnak. Egy struct törzsében a beágyazott struct simán a nevén is elérhető (`frustum: Frustum`).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

/// Egy kimeneti sor eredete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub file: u32,
    /// 1-től számolt sor az eredeti fájlban.
    pub line: u32,
}

#[derive(Debug)]
pub struct Preprocessed {
    pub text: String,
    pub files: Vec<String>,
    /// A fájlok eredeti tartalma (a `files` indexeivel).
    pub sources: Vec<String>,
    line_origins: Vec<Origin>,
}

/// Egy kimeneti pozíció az eredeti forrásban.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub file: String,
    pub line: u32,
    /// 1-től számolt oszlop és hossz, csak akkor, ha a sor az előfeldolgozás után is azonos az eredetivel.
    pub column: Option<(u32, u32)>,
}

impl Preprocessed {
    /// A kimenet `line`. (1-től számolt) sorának eredete.
    pub fn origin(&self, line: u32) -> Option<(&str, u32)> {
        let o = self.line_origins.get(line.checked_sub(1)? as usize)?;
        Some((self.files.get(o.file as usize)?.as_str(), o.line))
    }

    /// A kimenet `line`/`column` pozíciójának (hossza `length`) megfelelő hely az eredeti fájlban.
    /// Az oszlopot csak akkor adja vissza, ha a sor az átírás nélkül maradt.
    pub fn locate(&self, line: u32, column: u32, length: u32) -> Option<Located> {
        let o = self.line_origins.get(line.checked_sub(1)? as usize)?;
        let original = self.sources.get(o.file as usize)?.lines().nth(o.line as usize - 1)?;
        let generated = self.text.lines().nth(line as usize - 1)?;
        Some(Located {
            file: self.files.get(o.file as usize)?.clone(),
            line: o.line,
            column: (original == generated).then_some((column, length.max(1))),
        })
    }
}

#[derive(Debug)]
pub struct PreprocessError {
    pub file: String,
    pub line: u32,
    pub message: String,
}

impl fmt::Display for PreprocessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

impl std::error::Error for PreprocessError {}

pub type Resolver<'a> = dyn FnMut(&Path) -> std::io::Result<String> + 'a;

/// Előfeldolgozás. A `root_name` a gyökérforrás megjelenített neve és (include-feloldáshoz) útvonala.
pub fn preprocess(
    root_name: &str,
    root_source: &str,
    resolve: &mut Resolver,
) -> Result<Preprocessed, PreprocessError> {
    let mut files = vec![root_name.to_owned()];
    let mut sources = vec![root_source.to_owned()];
    let mut seen = HashSet::new();
    seen.insert(PathBuf::from(root_name));
    let mut lines = Vec::new();
    expand_includes(root_source, 0, Path::new(root_name), resolve, &mut files, &mut sources, &mut seen, &mut lines)?;

    let joined: String = lines.iter().map(|(text, _)| format!("{text}\n")).collect();
    let origins: Vec<Origin> = lines.iter().map(|(_, o)| *o).collect();
    let tokens = tokenize(&joined, &origins);

    let transformed = transform(&tokens, &files)?;
    Ok(render(&transformed, files, sources))
}

// ======================================================================================
// include
// ======================================================================================

fn include_target(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("include")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim().strip_suffix(';').unwrap_or(rest.trim()).trim();
    rest.strip_prefix('"')?.strip_suffix('"')
}

fn expand_includes(
    source: &str,
    file_id: u32,
    path: &Path,
    resolve: &mut Resolver,
    files: &mut Vec<String>,
    sources: &mut Vec<String>,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<(String, Origin)>,
) -> Result<(), PreprocessError> {
    for (i, line) in source.lines().enumerate() {
        let origin = Origin { file: file_id, line: i as u32 + 1 };
        let Some(target) = include_target(line) else {
            out.push((line.to_owned(), origin));
            continue;
        };

        let child_path = normalize(&path.parent().unwrap_or(Path::new("")).join(target));
        // Egyszer töltődik be: az ismételt include üres sor.
        if !seen.insert(child_path.clone()) {
            out.push((String::new(), origin));
            continue;
        }
        let child_source = resolve(&child_path).map_err(|e| PreprocessError {
            file: files[file_id as usize].clone(),
            line: origin.line,
            message: format!("include \"{target}\" nem tölthető be ({}): {e}", child_path.display()),
        })?;
        let child_id = files.len() as u32;
        files.push(child_path.display().to_string());
        sources.push(child_source.clone());
        expand_includes(&child_source, child_id, &child_path, resolve, files, sources, seen, out)?;
        out.push((String::new(), origin));
    }
    Ok(())
}

/// `a/b/../c` → `a/c` (a fájlrendszer érintése nélkül).
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

// ======================================================================================
// Tokenizer (veszteségmentes: a tokenek összefűzése visszaadja a bemenetet)
// ======================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ident,
    Other,
    Punct,
    Space,
    Comment,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    text: String,
    origin: Origin,
}

impl Token {
    fn is_punct(&self, s: &str) -> bool {
        self.kind == Kind::Punct && self.text == s
    }
    fn is_ident(&self, s: &str) -> bool {
        self.kind == Kind::Ident && self.text == s
    }
    fn trivia(&self) -> bool {
        matches!(self.kind, Kind::Space | Kind::Comment)
    }
}

fn tokenize(text: &str, line_origins: &[Origin]) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut line = 0usize;

    let origin_of = |line: usize| line_origins.get(line).copied().unwrap_or(Origin { file: 0, line: 0 });

    while i < bytes.len() {
        let start = i;
        let start_line = line;
        let c = text[i..].chars().next().unwrap();
        let kind;

        if c.is_whitespace() {
            while i < bytes.len() {
                let ch = text[i..].chars().next().unwrap();
                if !ch.is_whitespace() {
                    break;
                }
                if ch == '\n' {
                    line += 1;
                }
                i += ch.len_utf8();
            }
            kind = Kind::Space;
        } else if text[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            kind = Kind::Comment;
        } else if text[i..].starts_with("/*") {
            let mut depth = 0;
            while i < bytes.len() {
                if text[i..].starts_with("/*") {
                    depth += 1;
                    i += 2;
                } else if text[i..].starts_with("*/") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    i += text[i..].chars().next().unwrap().len_utf8();
                }
            }
            kind = Kind::Comment;
        } else if c.is_ascii_alphabetic() || c == '_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            kind = Kind::Ident;
        } else if c.is_ascii_digit() {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.') {
                i += 1;
            }
            kind = Kind::Other;
        } else if text[i..].starts_with("::") {
            i += 2;
            kind = Kind::Punct;
        } else {
            i += c.len_utf8();
            kind = Kind::Punct;
        }

        tokens.push(Token { kind, text: text[start..i].to_owned(), origin: origin_of(start_line) });
    }
    tokens
}

// ======================================================================================
// Átírás: beágyazott struct kiemelése, útvonalak laposítása
// ======================================================================================

type Scope = HashMap<String, String>;

fn error_at(tok: &Token, files: &[String], message: impl Into<String>) -> PreprocessError {
    PreprocessError {
        file: files.get(tok.origin.file as usize).cloned().unwrap_or_default(),
        line: tok.origin.line,
        message: message.into(),
    }
}

fn transform(tokens: &[Token], files: &[String]) -> Result<Vec<Token>, PreprocessError> {
    let mut out = Vec::new();
    let mut i = 0;
    let scope = Scope::new();
    while i < tokens.len() {
        if tokens[i].is_ident("struct") {
            let mut decl = Vec::new();
            let mut hoisted = Vec::new();
            i = parse_struct(tokens, i, &[], &scope, &mut decl, &mut hoisted, files)?;
            out.extend(decl);
            out.extend(hoisted);
        } else if let Some((tok, next)) = rewrite_path(tokens, i, &scope, false) {
            out.push(tok);
            i = next;
        } else {
            out.push(tokens[i].clone());
            i += 1;
        }
    }
    Ok(out)
}

/// `A::B::C` → `A__B__C`; struct-törzsben a beágyazott struct puszta neve is feloldódik.
fn rewrite_path(tokens: &[Token], i: usize, scope: &Scope, in_struct_body: bool) -> Option<(Token, usize)> {
    if tokens[i].kind != Kind::Ident {
        return None;
    }
    let mut segments = vec![tokens[i].text.clone()];
    let mut j = i + 1;
    while j + 1 < tokens.len() && tokens[j].is_punct("::") && tokens[j + 1].kind == Kind::Ident {
        segments.push(tokens[j + 1].text.clone());
        j += 2;
    }

    if segments.len() == 1 {
        if !in_struct_body {
            return None;
        }
        // Mezőnév (utána `:` jön): nem írjuk át.
        let next = tokens[j..].iter().find(|t| !t.trivia());
        if next.is_some_and(|t| t.is_punct(":")) {
            return None;
        }
        let mangled = scope.get(&segments[0])?;
        return Some((Token { text: mangled.clone(), ..tokens[i].clone() }, j));
    }

    if in_struct_body && let Some(mangled) = scope.get(&segments[0]) {
        segments[0] = mangled.clone();
    }
    Some((Token { text: segments.join("__"), ..tokens[i].clone() }, j))
}

fn parse_struct(
    tokens: &[Token],
    start: usize,
    parent_path: &[String],
    parent_scope: &Scope,
    out: &mut Vec<Token>,
    hoisted: &mut Vec<Token>,
    files: &[String],
) -> Result<usize, PreprocessError> {
    let kw = &tokens[start];
    let mut i = start + 1;

    let mut header = vec![kw.clone()];
    while i < tokens.len() && tokens[i].trivia() {
        header.push(tokens[i].clone());
        i += 1;
    }
    let name_tok = tokens
        .get(i)
        .filter(|t| t.kind == Kind::Ident)
        .ok_or_else(|| error_at(kw, files, "a `struct` után névnek kell jönnie"))?;
    let mut path = parent_path.to_vec();
    path.push(name_tok.text.clone());
    let mangled = path.join("__");
    header.push(Token { text: mangled.clone(), ..name_tok.clone() });
    i += 1;
    while i < tokens.len() && tokens[i].trivia() {
        header.push(tokens[i].clone());
        i += 1;
    }
    if !tokens.get(i).is_some_and(|t| t.is_punct("{")) {
        return Err(error_at(name_tok, files, format!("`struct {}` után `{{` kell", name_tok.text)));
    }
    header.push(tokens[i].clone());
    let body_start = i + 1;

    // A záró `}` megkeresése.
    let mut depth = 1;
    let mut end = body_start;
    while end < tokens.len() {
        if tokens[end].is_punct("{") {
            depth += 1;
        } else if tokens[end].is_punct("}") {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
        end += 1;
    }
    if end >= tokens.len() {
        return Err(error_at(name_tok, files, format!("a(z) `{}` struct nincs lezárva", name_tok.text)));
    }

    // A közvetlenül beágyazott structok nevei (a törzsben előre hivatkozhatók).
    let mut scope = parent_scope.clone();
    let mut d = 0;
    let mut k = body_start;
    while k < end {
        if tokens[k].is_punct("{") {
            d += 1;
        } else if tokens[k].is_punct("}") {
            d -= 1;
        } else if d == 0 && tokens[k].is_ident("struct") {
            if let Some(n) = tokens[k + 1..end].iter().find(|t| !t.trivia()).filter(|t| t.kind == Kind::Ident) {
                scope.insert(n.text.clone(), format!("{mangled}__{}", n.text));
            }
        }
        k += 1;
    }

    // Törzs.
    let mut body = Vec::new();
    let mut k = body_start;
    while k < end {
        if tokens[k].is_ident("struct") {
            let mut nested = Vec::new();
            let mut nested_hoisted = Vec::new();
            k = parse_struct(tokens, k, &path, &scope, &mut nested, &mut nested_hoisted, files)?;
            // Opcionális záró `,` vagy `;` a beágyazott deklaráció után.
            if let Some(off) = tokens[k..end].iter().position(|t| !t.trivia())
                && (tokens[k + off].is_punct(",") || tokens[k + off].is_punct(";"))
            {
                k += off + 1;
            }
            let origin = tokens[start].origin;
            let gap = Token { kind: Kind::Space, text: "\n\n".into(), origin };
            for chunk in [nested, nested_hoisted] {
                if !chunk.is_empty() {
                    hoisted.push(gap.clone());
                    hoisted.extend(chunk);
                }
            }
        } else if let Some((tok, next)) = rewrite_path(tokens, k, &scope, true) {
            body.push(tok);
            k = next;
        } else {
            body.push(tokens[k].clone());
            k += 1;
        }
    }

    // Mezők nélküli struct = névtér: nem kerül a kimenetbe (a WGSL üres structot nem enged).
    if body.iter().any(|t| !t.trivia()) {
        out.extend(header);
        out.extend(body);
        out.push(tokens[end].clone());
    }
    Ok(end + 1)
}

fn render(tokens: &[Token], files: Vec<String>, sources: Vec<String>) -> Preprocessed {
    let mut text = String::new();
    let mut line_origins = Vec::new();
    let mut current: Option<Origin> = None;

    for tok in tokens {
        text.push_str(&tok.text);
        let mut k = 0;
        for c in tok.text.chars() {
            if current.is_none() {
                current = Some(Origin { file: tok.origin.file, line: tok.origin.line + k });
            }
            if c == '\n' {
                line_origins.push(current.take().unwrap());
                k += 1;
            }
        }
    }
    line_origins.push(current.unwrap_or(Origin { file: 0, line: 1 }));
    Preprocessed { text, files, sources, line_origins }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, includes: &[(&str, &str)]) -> Result<Preprocessed, PreprocessError> {
        let map: HashMap<PathBuf, String> =
            includes.iter().map(|(p, s)| (PathBuf::from(p), s.to_string())).collect();
        preprocess("main.wgsl", src, &mut |p| {
            map.get(p)
                .cloned()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "nincs"))
        })
    }

    fn squash(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn plain_source_is_untouched() {
        let src = "struct A { x: f32 }\nfn f() -> f32 { return 1.0e-3 + 0x1F; } // ok\n";
        assert_eq!(run(src, &[]).unwrap().text, src);
    }

    #[test]
    fn nested_struct_is_hoisted_and_paths_are_flattened() {
        let src = "struct Camera {\n    struct Frustum { near: f32, far: f32 }\n    view: mat4x4<f32>,\n    frustum: Camera::Frustum,\n}\nfn f(c: Camera) -> f32 { let f = Camera::Frustum(0.1, 9.0); return f.far; }";
        let out = run(src, &[]).unwrap().text;
        assert_eq!(
            squash(&out),
            squash(
                "struct Camera { view: mat4x4<f32>, frustum: Camera__Frustum, }
                 struct Camera__Frustum { near: f32, far: f32 }
                 fn f(c: Camera) -> f32 { let f = Camera__Frustum(0.1, 9.0); return f.far; }"
            )
        );
    }

    #[test]
    fn bare_name_resolves_inside_struct_body_and_field_names_are_kept() {
        let src = "struct S { struct Frustum { near: f32 } Frustum: Frustum, other: Frustum }";
        let out = run(src, &[]).unwrap().text;
        assert!(out.contains("Frustum: S__Frustum"), "{out}");
        assert!(out.contains("other: S__Frustum"), "{out}");
        assert!(out.contains("struct S__Frustum"), "{out}");
    }

    #[test]
    fn deeper_nesting() {
        let src = "struct A { struct B { struct C { x: f32 } c: C } b: B }";
        let out = run(src, &[]).unwrap().text;
        assert!(out.contains("struct A { b: A__B }") || squash(&out).contains("struct A { b: A__B }"), "{out}");
        assert!(squash(&out).contains("struct A__B { c: A__B__C }"), "{out}");
        assert!(squash(&out).contains("struct A__B__C { x: f32 }"), "{out}");
    }

    #[test]
    fn struct_without_fields_is_a_namespace() {
        let src = "struct Sprite {\n struct Vertex { @location(0) pos: vec2<f32> }\n}\nfn vs(v: Sprite::Vertex) {}";
        let out = run(src, &[]).unwrap().text;
        assert!(!out.contains("struct Sprite {"), "{out}");
        assert!(out.contains("struct Sprite__Vertex"), "{out}");
        assert!(out.contains("v: Sprite__Vertex"), "{out}");
    }

    #[test]
    fn comments_do_not_confuse_the_parser() {
        let src = "// struct Fake { struct X {} }\nstruct A { /* struct B { */ x: f32 }";
        let out = run(src, &[]).unwrap().text;
        assert_eq!(out.trim_end(), src);
    }

    #[test]
    fn include_is_inlined_once_and_relative() {
        let src = "include \"lib/a.wgsl\";\ninclude \"lib/a.wgsl\";\nfn main_fn() {}";
        let a = "include \"b.wgsl\";\nfn a_fn() {}";
        let b = "fn b_fn() {}";
        let out = run(src, &[("lib/a.wgsl", a), ("lib/b.wgsl", b)]).unwrap();
        assert_eq!(out.text.matches("fn a_fn").count(), 1);
        assert_eq!(out.text.matches("fn b_fn").count(), 1);
        assert!(out.text.find("b_fn").unwrap() < out.text.find("a_fn").unwrap());
    }

    #[test]
    fn missing_include_reports_file_and_line() {
        let err = run("fn a() {}\ninclude \"nincs.wgsl\";\n", &[]).unwrap_err();
        assert_eq!((err.file.as_str(), err.line), ("main.wgsl", 2));
    }

    #[test]
    fn line_origins_point_back_to_the_source_file() {
        let src = "include \"lib.wgsl\";\nfn after() {}";
        let lib = "fn one() {}\nfn two() {}";
        let out = run(src, &[("lib.wgsl", lib)]).unwrap();
        let line_of = |needle: &str| out.text.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1;
        assert_eq!(out.origin(line_of("two")), Some(("lib.wgsl", 2)));
        assert_eq!(out.origin(line_of("after")), Some(("main.wgsl", 2)));
    }

    #[test]
    fn locate_gives_a_column_only_for_unchanged_lines() {
        let src = "fn a() {}\nstruct S { struct I { x: f32 } y: S::I }\nfn b() { let z = 1; }";
        let out = run(src, &[]).unwrap();
        let line_of = |needle: &str| out.text.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1;
        let b = out.locate(line_of("fn b"), 5, 1).unwrap();
        assert_eq!((b.file.as_str(), b.line, b.column), ("main.wgsl", 3, Some((5, 1))));
        let s = out.locate(line_of("y: S__I"), 3, 1).unwrap();
        assert_eq!((s.line, s.column), (2, None));
    }

    #[test]
    fn unterminated_struct_is_an_error() {
        let err = run("struct A { x: f32", &[]).unwrap_err();
        assert!(err.message.contains("nincs lezárva"), "{err}");
    }
}
