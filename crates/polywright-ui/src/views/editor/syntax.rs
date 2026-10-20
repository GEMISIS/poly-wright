//! Syntax highlighting for the editor: a small tokenizer for each family of
//! languages, picked by the file's name.
//!
//! It colors what a reader scans for (keywords, types, calls, strings,
//! numbers, comments, tags, keys and headings) and leaves everything else
//! plain, never failing on code it does not understand. Every marker it
//! looks for is ASCII, so the ranges it returns always fall on character
//! boundaries. A crate such as `syntect` would bring a regex engine and
//! megabytes of grammars for the same few colors.

use std::ops::Range;

/// What a highlighted run of text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Token {
    /// A keyword of the language, such as `fn` or `return`.
    Keyword,
    /// A type, a class, or a Rust lifetime.
    Type,
    /// A function being called or defined, or a macro.
    Function,
    /// A string or character literal, or inline code in Markdown.
    String,
    /// A number, or a constant such as `true` or `null`.
    Number,
    /// A comment, or a Markdown quote.
    Comment,
    /// An operator or a bracket.
    Punctuation,
    /// A markup tag's name, or a CSS selector.
    Tag,
    /// An attribute, a key of a JSON, TOML or YAML file, a CSS property or
    /// a shell variable.
    Attribute,
    /// A Markdown heading.
    Heading,
}

/// A family of languages the editor highlights alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Language {
    /// Rust.
    Rust,
    /// JavaScript and TypeScript.
    Script,
    /// JavaScript and TypeScript with JSX tags.
    Jsx,
    /// Python.
    Python,
    /// Go.
    Go,
    /// C, C++, Java, C#, Kotlin, Swift and their kin.
    CLike,
    /// Shell scripts, Dockerfiles and `.env` files.
    Shell,
    /// SQL.
    Sql,
    /// JSON, with or without comments.
    Json,
    /// TOML and INI.
    Toml,
    /// YAML.
    Yaml,
    /// Markdown.
    Markdown,
    /// HTML, XML and SVG.
    Markup,
    /// CSS and its dialects.
    Css,
    /// Anything else: shown plain.
    Plain,
}

/// The language of the file at `path`, by its name.
pub(crate) fn language(path: &str) -> Language {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name {
        "Dockerfile" | "Makefile" | ".env" => return Language::Shell,
        "Cargo.lock" => return Language::Toml,
        _ => {}
    }
    let extension = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    match extension.to_ascii_lowercase().as_str() {
        "rs" => Language::Rust,
        "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" => Language::Script,
        "jsx" | "tsx" => Language::Jsx,
        "py" | "pyi" => Language::Python,
        "go" => Language::Go,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "java" | "kt" | "kts" | "swift"
        | "cs" | "scala" | "dart" | "m" | "mm" => Language::CLike,
        "sh" | "bash" | "zsh" | "fish" | "env" => Language::Shell,
        "sql" => Language::Sql,
        "json" | "jsonc" | "json5" | "webmanifest" => Language::Json,
        "toml" | "ini" | "cfg" => Language::Toml,
        "yaml" | "yml" => Language::Yaml,
        "md" | "markdown" | "mdx" => Language::Markdown,
        "html" | "htm" | "xhtml" | "xml" | "svg" | "vue" | "plist" => Language::Markup,
        "css" | "scss" | "sass" | "less" => Language::Css,
        _ => Language::Plain,
    }
}

/// The language a Markdown fence's info string names, such as `ts`.
fn fenced(info: &str) -> Language {
    match info {
        "rust" => Language::Rust,
        "javascript" | "typescript" => Language::Script,
        "python" => Language::Python,
        "shell" | "console" => Language::Shell,
        other => language(&format!("x.{other}")),
    }
}

/// The highlighted runs of `text` in `language`, in order, without
/// overlaps. What lies between them is plain.
pub(crate) fn tokens(language: Language, text: &str) -> Vec<(Range<usize>, Token)> {
    let mut scan = Scan::new(text);
    let end = text.len();
    match language {
        Language::Plain => {}
        Language::Markdown => markdown(&mut scan),
        Language::Markup => markup(&mut scan, end),
        Language::Css => css(&mut scan, end),
        Language::Toml => config(&mut scan, b'='),
        Language::Yaml => config(&mut scan, b':'),
        Language::Json => {
            code(&mut scan, &JSON, end, false);
            keys(&mut scan.out, text);
        }
        code_language => {
            let jsx = code_language == Language::Jsx;
            code(&mut scan, grammar(code_language), end, jsx);
        }
    }
    scan.out
}

/// What a code language's tokenizer looks for.
struct Grammar {
    /// What starts a comment to the end of the line.
    line: &'static [&'static str],
    /// What opens and closes a block comment.
    block: Option<(&'static str, &'static str)>,
    /// The quotes a string can open with.
    quotes: &'static [u8],
    /// Whether `"""` and `'''` open strings that run over lines.
    triple: bool,
    /// Whether `'a` is a lifetime and `name!` a macro, as in Rust.
    rust: bool,
    /// Whether `$name` is a variable, as in a shell.
    variables: bool,
    /// Whether keywords are found whatever their case, as in SQL.
    any_case: bool,
    /// The keywords, separated by spaces.
    keywords: &'static str,
    /// The constants, colored as numbers, separated by spaces.
    constants: &'static str,
}

const RUST: Grammar = Grammar {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'",
    triple: false,
    rust: true,
    variables: false,
    any_case: false,
    keywords: "as async await break const continue crate dyn else enum extern fn for if impl in \
        let loop match mod move mut pub ref return self Self static struct super trait \
        type unsafe use where while",
    constants: "true false None Some Ok Err",
};

const SCRIPT: Grammar = Grammar {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'`",
    triple: false,
    rust: false,
    variables: false,
    any_case: false,
    keywords: "abstract as async await break case catch class const continue debugger declare \
        default delete do else enum export extends finally for from function get if \
        implements import in instanceof interface keyof let namespace new of private \
        protected public readonly return set static super switch this throw try type \
        typeof var void while with yield",
    constants: "true false null undefined NaN Infinity",
};

const PYTHON: Grammar = Grammar {
    line: &["#"],
    block: None,
    quotes: b"\"'",
    triple: true,
    rust: false,
    variables: false,
    any_case: false,
    keywords: "and as assert async await break class continue def del elif else except finally \
        for from global if import in is lambda nonlocal not or pass raise return self \
        try while with yield",
    constants: "True False None",
};

const GO: Grammar = Grammar {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'`",
    triple: false,
    rust: false,
    variables: false,
    any_case: false,
    keywords: "break case chan const continue default defer else fallthrough for func go goto \
        if import interface map package range return select struct switch type var",
    constants: "true false nil iota",
};

const C_LIKE: Grammar = Grammar {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'",
    triple: false,
    rust: false,
    variables: false,
    any_case: false,
    keywords: "abstract auto break case catch class const continue default delete do else enum \
        extends extern final for fun func guard if implements import include interface \
        let namespace new override package private protected public return sizeof static \
        struct switch template this throw throws try typedef using val var virtual void \
        while",
    constants: "true false null nullptr nil NULL",
};

const SHELL: Grammar = Grammar {
    line: &["#"],
    block: None,
    quotes: b"\"'",
    triple: false,
    rust: false,
    variables: true,
    any_case: false,
    keywords: "case do done elif else esac export fi for function if in local return then until \
        while FROM RUN COPY CMD ENV WORKDIR EXPOSE ENTRYPOINT ARG",
    constants: "true false",
};

const SQL: Grammar = Grammar {
    line: &["--"],
    block: Some(("/*", "*/")),
    quotes: b"'\"",
    triple: false,
    rust: false,
    variables: false,
    any_case: true,
    keywords: "add alter and as asc by create default delete desc distinct drop exists foreign \
        from group having in index insert into is join key left limit not on or order \
        primary references select set table unique update values where",
    constants: "true false null",
};

const JSON: Grammar = Grammar {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"",
    triple: false,
    rust: false,
    variables: false,
    any_case: false,
    keywords: "",
    constants: "true false null",
};

/// The grammar of a code language.
fn grammar(language: Language) -> &'static Grammar {
    match language {
        Language::Rust => &RUST,
        Language::Python => &PYTHON,
        Language::Go => &GO,
        Language::CLike => &C_LIKE,
        Language::Shell => &SHELL,
        Language::Sql => &SQL,
        _ => &SCRIPT,
    }
}

/// A tokenizer's place in the text, and the runs found so far.
struct Scan<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    out: Vec<(Range<usize>, Token)>,
}

impl<'a> Scan<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            at: 0,
            out: Vec::new(),
        }
    }

    /// The byte at `at`, or 0 past the end.
    fn byte(&self, at: usize) -> u8 {
        self.bytes.get(at).copied().unwrap_or(0)
    }

    /// Whether the text at the scan starts with `what`.
    fn looking_at(&self, what: &str) -> bool {
        self.bytes
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with(what.as_bytes()))
    }

    /// Mark `from..to` as `token`, and move to `to`.
    fn mark(&mut self, from: usize, to: usize, token: Token) {
        if to > from {
            self.out.push((from..to, token));
        }
        self.at = to;
    }

    /// Where the line the scan is on ends, before its `\n`, at most `end`.
    fn line_end(&self, end: usize) -> usize {
        self.find_from(self.at, b"\n", end)
    }

    /// Where `what` next starts at or after `from`, or `end`.
    fn find_from(&self, from: usize, what: &[u8], end: usize) -> usize {
        let window = self.bytes.get(from..end).unwrap_or(&[]);
        window
            .windows(what.len())
            .position(|part| part == what)
            .map_or(end, |at| from + at)
    }

    /// Where the identifier starting at `from` ends.
    fn word_end(&self, from: usize) -> usize {
        let mut to = from;
        while ident(self.byte(to)) {
            to += 1;
        }
        to
    }

    /// The text from `from` to `to`.
    fn slice(&self, from: usize, to: usize) -> &'a str {
        self.text.get(from..to).unwrap_or_default()
    }

    /// The first byte at or after `from` that is not a space or a tab.
    fn next_solid(&self, from: usize) -> u8 {
        let mut at = from;
        while matches!(self.byte(at), b' ' | b'\t') {
            at += 1;
        }
        self.byte(at)
    }

    /// Mark a string opened by `quote` at the scan, running to its closing
    /// quote (past escapes), or to the end of the line unless `lines`.
    fn string(&mut self, quote: &[u8], lines: bool, end: usize) {
        let from = self.at;
        let mut at = from + quote.len();
        let to = loop {
            if at >= end {
                break end;
            }
            let byte = self.byte(at);
            if byte == b'\\' {
                at += 2;
            } else if self
                .bytes
                .get(at..)
                .is_some_and(|rest| rest.starts_with(quote))
            {
                break at + quote.len();
            } else if byte == b'\n' && !lines {
                break at;
            } else {
                at += 1;
            }
        };
        self.mark(from, to.min(end), Token::String);
    }

    /// Mark a number starting at the scan: digits, letters, `_` and `.`,
    /// so `0x1F`, `1_000`, `1.5e3` and `10px` are whole.
    fn number(&mut self) {
        let from = self.at;
        let mut to = from;
        while ident(self.byte(to)) || self.byte(to) == b'.' {
            to += 1;
        }
        self.mark(from, to, Token::Number);
    }

    /// Tokenize `from..to` as `language`, a part of the text in another
    /// language: a Markdown fence's code, or a page's script or style.
    fn embed(&mut self, language: Language, from: usize, to: usize) {
        let found = tokens(language, self.slice(from, to));
        let shifted = found
            .into_iter()
            .map(|(range, token)| (range.start + from..range.end + from, token));
        self.out.extend(shifted);
    }
}

/// Whether `byte` can be part of an identifier. Bytes of characters past
/// ASCII count, so a name in any script stays whole.
fn ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// Whether `byte` can start an identifier.
fn ident_start(byte: u8) -> bool {
    ident(byte) && !byte.is_ascii_digit()
}

/// The operators colored as punctuation; braces are followed on their own.
const PUNCTUATION: &[u8] = b"()[];,.:=<>+-*/%&|^!?~@";

/// Where JSX text and the code inside it nest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nest {
    /// The children of an element: plain text up to a tag or a `{`.
    Text,
    /// Code inside `{}` in an element's children, opened at this brace
    /// depth.
    Code(usize),
}

/// Tokenize code from the scan up to `end` with `grammar`, finding JSX tags
/// and the text between them when `jsx`.
fn code(scan: &mut Scan<'_>, grammar: &Grammar, end: usize, jsx: bool) {
    let mut nests: Vec<Nest> = Vec::new();
    let mut braces = 0_usize;
    while scan.at < end {
        let byte = scan.byte(scan.at);
        if nests.last() == Some(&Nest::Text) {
            if byte == b'<' {
                tag(scan, end, &mut nests);
            } else if byte == b'{' {
                scan.mark(scan.at, scan.at + 1, Token::Punctuation);
                nests.push(Nest::Code(braces));
                braces += 1;
            } else {
                scan.at += 1;
            }
        } else if grammar.line.iter().any(|marker| scan.looking_at(marker)) {
            let to = scan.line_end(end);
            scan.mark(scan.at, to, Token::Comment);
        } else if let Some((open, close)) = grammar.block.filter(|(open, _)| scan.looking_at(open))
        {
            let found = scan.find_from(scan.at + open.len(), close.as_bytes(), end);
            scan.mark(scan.at, (found + close.len()).min(end), Token::Comment);
        } else if grammar.triple && (scan.looking_at("\"\"\"") || scan.looking_at("'''")) {
            scan.string(&[byte; 3], true, end);
        } else if grammar.rust && byte == b'\'' && lifetime(scan) {
            let to = scan.word_end(scan.at + 1);
            scan.mark(scan.at, to, Token::Type);
        } else if grammar.quotes.contains(&byte) {
            scan.string(&[byte], byte == b'`', end);
        } else if grammar.variables && byte == b'$' && ident_start(scan.byte(scan.at + 1)) {
            let to = scan.word_end(scan.at + 1);
            scan.mark(scan.at, to, Token::Attribute);
        } else if byte.is_ascii_digit() {
            scan.number();
        } else if ident_start(byte) {
            word(scan, grammar);
        } else if jsx && byte == b'<' && tag_starts(scan) {
            tag(scan, end, &mut nests);
        } else if byte == b'{' || byte == b'}' {
            braces = match byte {
                b'{' => braces + 1,
                _ => braces.saturating_sub(1),
            };
            if nests.last() == Some(&Nest::Code(braces)) {
                nests.pop();
            }
            scan.mark(scan.at, scan.at + 1, Token::Punctuation);
        } else if PUNCTUATION.contains(&byte) {
            scan.mark(scan.at, scan.at + 1, Token::Punctuation);
        } else {
            scan.at += 1;
        }
    }
}

/// Mark the JSX tag at the scan, and follow where it leaves the text: into
/// an element's children after an opening tag, out of them after a
/// closing one.
fn tag(scan: &mut Scan<'_>, end: usize, nests: &mut Vec<Nest>) {
    match markup_tag(scan, end) {
        Kind::Open => nests.push(Nest::Text),
        Kind::Close if nests.last() == Some(&Nest::Text) => {
            nests.pop();
        }
        Kind::Close | Kind::SelfClosing => {}
    }
}

/// Whether the `'` at the scan opens a Rust lifetime rather than a
/// character: a name follows it and no `'` closes it.
fn lifetime(scan: &Scan<'_>) -> bool {
    let name = scan.at + 1;
    ident_start(scan.byte(name)) && scan.byte(scan.word_end(name)) != b'\''
}

/// Mark the identifier at the scan: a keyword, a constant, a call, a
/// macro, a type (capitalized), or plain.
fn word(scan: &mut Scan<'_>, grammar: &Grammar) {
    let from = scan.at;
    let to = scan.word_end(from);
    let word = scan.slice(from, to);
    let is = |list: &str| {
        let mut items = list.split_whitespace();
        match grammar.any_case {
            true => items.any(|item| item.eq_ignore_ascii_case(word)),
            false => items.any(|item| item == word),
        }
    };
    let macro_call = grammar.rust && scan.byte(to) == b'!' && scan.byte(to + 1) != b'=';
    let token = if is(grammar.keywords) {
        Some(Token::Keyword)
    } else if is(grammar.constants) {
        Some(Token::Number)
    } else if scan.next_solid(to) == b'(' || macro_call {
        Some(Token::Function)
    } else if word.starts_with(|c: char| c.is_ascii_uppercase()) {
        Some(Token::Type)
    } else {
        None
    };
    match token {
        Some(token) => scan.mark(from, to, token),
        None => scan.at = to,
    }
}

/// Whether the `<` at the scan opens a JSX tag: a name, `/` or `>` follows
/// it, and it stands where an expression starts: at the start of a line,
/// after an operator or a bracket, or after `return`.
fn tag_starts(scan: &Scan<'_>) -> bool {
    let next = scan.byte(scan.at + 1);
    if !(ident_start(next) || next == b'/' || next == b'>') {
        return false;
    }
    let before = scan.bytes.get(..scan.at).unwrap_or(&[]);
    let Some(at) = before.iter().rposition(|byte| !byte.is_ascii_whitespace()) else {
        return true;
    };
    let returned = before
        .get(..=at)
        .is_some_and(|code| code.ends_with(b"return"));
    let line_start = before.get(at + 1..).is_some_and(|gap| gap.contains(&b'\n'));
    b"(=>{}?:,&|;".contains(&before[at]) || returned || line_start
}

/// What kind of tag a markup or JSX tag is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `<name …>`.
    Open,
    /// `</name>`.
    Close,
    /// `<name … />`.
    SelfClosing,
}

/// Mark a tag at the scan: its brackets, its name and its attributes with
/// their values, and the code inside `{}` as JSX writes it. Returns what
/// kind it is.
fn markup_tag(scan: &mut Scan<'_>, end: usize) -> Kind {
    let closing = scan.byte(scan.at + 1) == b'/';
    let name = scan.at + 1 + usize::from(closing);
    scan.mark(scan.at, name, Token::Punctuation);
    let name_end = dashed(scan, name);
    scan.mark(name, name_end, Token::Tag);
    while scan.at < end {
        let byte = scan.byte(scan.at);
        if byte == b'>' || (byte == b'/' && scan.byte(scan.at + 1) == b'>') {
            let self_closing = byte == b'/';
            let to = scan.at + 1 + usize::from(self_closing);
            scan.mark(scan.at, to, Token::Punctuation);
            return match (closing, self_closing) {
                (true, _) => Kind::Close,
                (false, true) => Kind::SelfClosing,
                (false, false) => Kind::Open,
            };
        }
        if ident_start(byte) {
            let to = dashed(scan, scan.at);
            scan.mark(scan.at, to, Token::Attribute);
        } else if byte == b'"' || byte == b'\'' {
            scan.string(&[byte], true, end);
        } else if byte == b'{' {
            let close = matching(scan, end);
            scan.mark(scan.at, scan.at + 1, Token::Punctuation);
            code(scan, &SCRIPT, close, true);
            scan.mark(close, (close + 1).min(end), Token::Punctuation);
        } else if byte == b'=' {
            scan.mark(scan.at, scan.at + 1, Token::Punctuation);
        } else {
            scan.at += 1;
        }
    }
    Kind::Open
}

/// Where a name starting at `from` ends, taking in the `.`, `:` and `-`
/// that tag and attribute names can hold, as in `Foo.Bar`, `xlink:href`
/// and `aria-label`.
fn dashed(scan: &Scan<'_>, from: usize) -> usize {
    let mut to = scan.word_end(from);
    while matches!(scan.byte(to), b'.' | b':' | b'-') && ident(scan.byte(to + 1)) {
        to = scan.word_end(to + 1);
    }
    to
}

/// Where the `}` that closes the `{` at the scan is, or `end`.
fn matching(scan: &Scan<'_>, end: usize) -> usize {
    let mut depth = 0_usize;
    for at in scan.at..end {
        match scan.byte(at) {
            b'{' => depth += 1,
            b'}' if depth == 1 => return at,
            b'}' => depth -= 1,
            _ => {}
        }
    }
    end
}

/// Turn each JSON string followed by `:` into a key.
fn keys(out: &mut [(Range<usize>, Token)], text: &str) {
    let bytes = text.as_bytes();
    for (range, token) in out.iter_mut() {
        let after = bytes.get(range.end..).unwrap_or(&[]);
        let next = after.iter().find(|byte| !byte.is_ascii_whitespace());
        if *token == Token::String && next == Some(&b':') {
            *token = Token::Attribute;
        }
    }
}

/// Tokenize a TOML, INI or YAML file, line by line: comments, `[tables]`,
/// list markers, keys before `separator`, and the values after them.
fn config(scan: &mut Scan<'_>, separator: u8) {
    let end = scan.text.len();
    while scan.at < end {
        let line_end = scan.line_end(end);
        while matches!(scan.byte(scan.at), b' ' | b'\t') {
            scan.at += 1;
        }
        let at = scan.at;
        let first = scan.byte(at);
        if first == b'#' || first == b';' {
            scan.mark(at, line_end, Token::Comment);
        } else if first == b'[' && separator == b'=' {
            scan.mark(at, line_end, Token::Type);
        } else {
            if first == b'-' && scan.byte(at + 1) == b' ' {
                scan.mark(at, at + 2, Token::Punctuation);
            }
            let key_from = scan.at;
            let key_to = scan.find_from(key_from, &[separator], line_end);
            let key = scan.slice(key_from, key_to);
            let spaced = separator == b'=' || matches!(scan.byte(key_to + 1), b' ' | b'\n' | 0);
            let is_key = key_to < line_end
                && !key.trim().is_empty()
                && !key.contains(['"', '\'', '{', '[', '#'])
                && spaced;
            if is_key {
                scan.mark(key_from, key_from + key.trim_end().len(), Token::Attribute);
                scan.mark(key_to, key_to + 1, Token::Punctuation);
            }
            value(scan, line_end);
        }
        scan.at = line_end + 1;
    }
}

/// Tokenize the value part of a config line: strings, numbers, constants,
/// and a trailing comment.
fn value(scan: &mut Scan<'_>, line_end: usize) {
    while scan.at < line_end {
        let byte = scan.byte(scan.at);
        if byte == b'#' {
            scan.mark(scan.at, line_end, Token::Comment);
        } else if byte == b'"' || byte == b'\'' {
            scan.string(&[byte], false, line_end);
        } else if byte.is_ascii_digit() {
            scan.number();
        } else if ident_start(byte) {
            let from = scan.at;
            let to = scan.word_end(from);
            let constant = matches!(
                scan.slice(from, to),
                "true" | "false" | "null" | "yes" | "no" | "on" | "off"
            );
            match constant {
                true => scan.mark(from, to, Token::Number),
                false => scan.at = to,
            }
        } else {
            scan.at += 1;
        }
    }
}

/// Tokenize Markdown, line by line: headings, quotes, list markers,
/// fenced code (highlighted in its own language), inline code and where
/// links lead.
fn markdown(scan: &mut Scan<'_>) {
    let end = scan.text.len();
    let mut fence: Option<(usize, Language)> = None;
    while scan.at < end {
        let line_from = scan.at;
        let line_end = scan.line_end(end);
        let line = scan.slice(line_from, line_end);
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if let Some(info) = trimmed.strip_prefix("```") {
            match fence.take() {
                Some((from, language)) => scan.embed(language, from, line_from),
                None => fence = Some(((line_end + 1).min(end), fenced(info.trim()))),
            }
            scan.mark(line_from, line_end, Token::Punctuation);
        } else if fence.is_none() {
            if trimmed.starts_with('#') && trimmed.trim_start_matches('#').starts_with(' ') {
                scan.mark(line_from, line_end, Token::Heading);
            } else if trimmed.starts_with('>') {
                scan.mark(line_from, line_end, Token::Comment);
            } else {
                let text = line_from + indent + list_marker(trimmed);
                scan.mark(line_from + indent, text, Token::Punctuation);
                inline(scan, text, line_end);
            }
        }
        scan.at = line_end + 1;
    }
    if let Some((from, language)) = fence {
        scan.embed(language, from, end);
    }
}

/// How long the list marker `line` starts with is, with its space: `- `,
/// `* `, `+ ` or `12. `; 0 when it starts with none.
fn list_marker(line: &str) -> usize {
    if ["- ", "* ", "+ "]
        .iter()
        .any(|marker| line.starts_with(marker))
    {
        return 2;
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line.get(digits..).unwrap_or_default();
    match digits > 0 && rest.starts_with(". ") {
        true => digits + 2,
        false => 0,
    }
}

/// Tokenize a Markdown line's text from `from` to `to`: inline code, and
/// where links lead.
fn inline(scan: &mut Scan<'_>, from: usize, to: usize) {
    scan.at = from;
    while scan.at < to {
        let byte = scan.byte(scan.at);
        if byte == b'`' {
            let close = scan.find_from(scan.at + 1, b"`", to);
            scan.mark(scan.at, (close + 1).min(to), Token::String);
        } else if byte == b']' && scan.byte(scan.at + 1) == b'(' {
            let close = scan.find_from(scan.at + 2, b")", to);
            scan.mark(scan.at + 1, (close + 1).min(to), Token::String);
        } else {
            scan.at += 1;
        }
    }
}

/// Tokenize HTML, XML or SVG up to `end`: comments, declarations, tags
/// with their attributes, entities, and the scripts and styles inside a
/// page, in their own languages.
fn markup(scan: &mut Scan<'_>, end: usize) {
    while scan.at < end {
        let byte = scan.byte(scan.at);
        let next = scan.byte(scan.at + 1);
        if scan.looking_at("<!--") {
            let found = scan.find_from(scan.at + 4, b"-->", end);
            scan.mark(scan.at, (found + 3).min(end), Token::Comment);
        } else if byte == b'<' && (next == b'!' || next == b'?') {
            let found = scan.find_from(scan.at, b">", end);
            scan.mark(scan.at, (found + 1).min(end), Token::Keyword);
        } else if byte == b'<' && (ident_start(next) || next == b'/') {
            let name = scan.at + 1;
            let name = scan.slice(name, scan.word_end(name)).to_ascii_lowercase();
            let inside = match (markup_tag(scan, end), name.as_str()) {
                (Kind::Open, "script") => Some(("</script", Language::Script)),
                (Kind::Open, "style") => Some(("</style", Language::Css)),
                _ => None,
            };
            if let Some((close, language)) = inside {
                let body = scan.at;
                let body_end = scan.find_from(body, close.as_bytes(), end);
                scan.embed(language, body, body_end);
                scan.at = body_end;
            }
        } else if byte == b'&' {
            let name = scan.at + 1 + usize::from(next == b'#');
            let to = scan.word_end(name);
            match to > name && scan.byte(to) == b';' {
                true => scan.mark(scan.at, to + 1, Token::Number),
                false => scan.at += 1,
            }
        } else {
            scan.at += 1;
        }
    }
}

/// Tokenize CSS up to `end`: comments, strings, at-rules, selectors
/// outside blocks, and properties, values and calls inside them.
fn css(scan: &mut Scan<'_>, end: usize) {
    let mut depth = 0_usize;
    while scan.at < end {
        let byte = scan.byte(scan.at);
        let from = scan.at;
        if scan.looking_at("/*") {
            let found = scan.find_from(from + 2, b"*/", end);
            scan.mark(from, (found + 2).min(end), Token::Comment);
        } else if byte == b'"' || byte == b'\'' {
            scan.string(&[byte], false, end);
        } else if byte == b'@' || (byte == b'!' && ident_start(scan.byte(from + 1))) {
            let to = scan.word_end(from + 1);
            scan.mark(from, to, Token::Keyword);
        } else if byte == b'{' || byte == b'}' {
            depth = match byte {
                b'{' => depth + 1,
                _ => depth.saturating_sub(1),
            };
            scan.mark(from, from + 1, Token::Punctuation);
        } else if byte.is_ascii_digit() {
            let mut to = from + 1;
            while ident(scan.byte(to)) || matches!(scan.byte(to), b'.' | b'%') {
                to += 1;
            }
            scan.mark(from, to, Token::Number);
        } else if ident_start(byte) || matches!(byte, b'.' | b'#' | b'-') {
            let to = dashed(scan, from + 1);
            let token = if depth == 0 || selector_ahead(scan, to, end) {
                Token::Tag
            } else if byte == b'#' {
                Token::Number
            } else if scan.next_solid(to) == b':' {
                Token::Attribute
            } else if scan.byte(to) == b'(' {
                Token::Function
            } else {
                Token::Number
            };
            scan.mark(from, to, token);
        } else if b":;,()>+~".contains(&byte) {
            scan.mark(from, from + 1, Token::Punctuation);
        } else {
            scan.at += 1;
        }
    }
}

/// Whether what follows `from` in a CSS block is a selector, as in a block
/// nested in `@media`: a `{` comes before any `;` or `}`.
fn selector_ahead(scan: &Scan<'_>, from: usize, end: usize) -> bool {
    let rest = scan.bytes.get(from..end).unwrap_or(&[]);
    rest.iter().find(|byte| b"{;}".contains(byte)) == Some(&b'{')
}

#[cfg(test)]
mod tests;
