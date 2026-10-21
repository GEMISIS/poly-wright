//! A web page's code as a browser sees it, without a full HTML parser:
//! enough of the tokenizer to find each start tag, its attributes and the
//! raw text of `<script>` (and the other raw text elements), skipping
//! comments and end tags.
//!
//! - [`inline_scripts`]: the text of each inline `<script>` the browser
//!   runs (no `src`; a classic script, a module, an import map or
//!   speculation rules), exactly as it hashes it for a content security
//!   policy: newlines normalised to `\n`, NUL as U+FFFD.
//! - [`blocked`]: the code a policy without `'unsafe-inline'` never runs:
//!   inline event handler attributes (`onclick=`) and `javascript:` URLs.
//!
//! Two rarities are not followed: `<!--<script>` inside a script (the
//! "double escaped" state, where `</script>` doesn't end it) and
//! `<script>` inside `<svg>`, whose text is parsed as markup.

/// What [`blocked`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    /// The line it is on, from 1.
    pub line: usize,
    /// The element, lowercase, such as `button`.
    pub tag: String,
    /// The attribute, lowercase, such as `onclick` or `href`.
    pub attr: String,
    /// Whether it is an event handler (or else a `javascript:` URL).
    pub handler: bool,
}

/// The elements whose content is raw text, up to their end tag.
const RAW_TEXT: [&str; 8] = [
    "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes",
];

/// The attributes that hold a URL a `javascript:` would run from.
const URL_ATTRS: [&str; 5] = ["href", "src", "action", "formaction", "xlink:href"];

/// The script types a browser runs as JavaScript (an exact match, in any
/// letter case, after trimming).
const JS_TYPES: [&str; 16] = [
    "application/ecmascript",
    "application/javascript",
    "application/x-ecmascript",
    "application/x-javascript",
    "text/ecmascript",
    "text/javascript",
    "text/javascript1.0",
    "text/javascript1.1",
    "text/javascript1.2",
    "text/javascript1.3",
    "text/javascript1.4",
    "text/javascript1.5",
    "text/jscript",
    "text/livescript",
    "text/x-ecmascript",
    "text/x-javascript",
];

/// One start tag.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Tag<'a> {
    /// Where its `<` is.
    at: usize,
    /// Its name, lowercase.
    name: String,
    /// Its attributes, names lowercase, values with references decoded;
    /// the first of a repeated name counts.
    attrs: Vec<(String, String)>,
    /// For a raw text element, its content.
    text: Option<&'a [u8]>,
}

impl Tag<'_> {
    /// The attribute `name`'s value, if it has it.
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// Whether the browser runs it as script: an inline `<script>` of a
    /// type that executes.
    fn runs(&self) -> bool {
        if self.name != "script" || self.attr("src").is_some() {
            return false;
        }
        let kind = match (self.attr("type"), self.attr("language")) {
            (Some(kind), _) if !kind.is_empty() => kind.to_owned(),
            (None, Some(language)) if !language.is_empty() => format!("text/{language}"),
            _ => return true,
        };
        let kind = kind.trim().to_ascii_lowercase();
        JS_TYPES.contains(&kind.as_str())
            || matches!(kind.as_str(), "module" | "importmap" | "speculationrules")
    }
}

/// The text of each inline script in `html` the browser runs, as it
/// hashes it.
pub fn inline_scripts(html: &str) -> Vec<String> {
    tags(html)
        .into_iter()
        .filter(Tag::runs)
        .map(|tag| {
            text(tag.text.unwrap_or_default())
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .replace('\0', "\u{fffd}")
        })
        .collect()
}

/// Every inline event handler attribute and `javascript:` URL in `html`,
/// in order.
pub fn blocked(html: &str) -> Vec<Blocked> {
    let bytes = html.as_bytes();
    let mut found = Vec::new();
    for tag in tags(html) {
        let line = bytes[..tag.at].iter().filter(|b| **b == b'\n').count() + 1;
        for (attr, value) in &tag.attrs {
            let handler = is_handler(attr);
            if handler || (URL_ATTRS.contains(&attr.as_str()) && is_javascript_url(value)) {
                found.push(Blocked {
                    line,
                    tag: tag.name.clone(),
                    attr: attr.clone(),
                    handler,
                });
            }
        }
    }
    found
}

/// Whether `attr` names an event handler: `on` and an event's name, all
/// letters (`oncut` is the shortest, so `once` and `only` are not).
fn is_handler(attr: &str) -> bool {
    attr.len() >= 5 && attr.starts_with("on") && attr.bytes().all(|b| b.is_ascii_lowercase())
}

/// Whether `url` runs script: `javascript:` once the browser drops its
/// leading spaces and controls and the tabs and newlines inside it.
fn is_javascript_url(url: &str) -> bool {
    let kept: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .take(11)
        .collect();
    kept.eq_ignore_ascii_case("javascript:")
}

/// `bytes` as text; they always start and end at an ASCII byte of a
/// `&str`, so nothing is lost.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Where `needle` (not empty) first starts in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Whether `b` is HTML's whitespace.
fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

/// Every start tag in `html`, in order.
fn tags(html: &str) -> Vec<Tag<'_>> {
    let bytes = html.as_bytes();
    let lower = bytes.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(offset) = find(&bytes[at..], b"<") {
        let start = at + offset;
        let rest = &bytes[start..];
        if let Some(comment) = rest.strip_prefix(b"<!--") {
            at = find(comment, b"-->").map_or(bytes.len(), |end| start + 4 + end + 3);
            continue;
        }
        let opens_tag = bytes.get(start + 1).is_some_and(u8::is_ascii_alphabetic);
        if !opens_tag {
            // An end tag, a doctype, `<?` or a stray `<`: up to its `>`.
            at = match bytes.get(start + 1) {
                Some(b'/' | b'!' | b'?') => {
                    find(rest, b">").map_or(bytes.len(), |end| start + end + 1)
                }
                _ => start + 1,
            };
            continue;
        }
        let (mut tag, end) = start_tag(bytes, start);
        at = end;
        if RAW_TEXT.contains(&tag.name.as_str()) {
            let close = end_tag(&lower, end, &tag.name);
            tag.text = Some(&bytes[end..close]);
            at = close;
        }
        out.push(tag);
    }
    out
}

/// The start tag whose `<` is at `start` in `bytes`, and where it ends,
/// past its `>` (or at the end).
fn start_tag(bytes: &[u8], start: usize) -> (Tag<'_>, usize) {
    let len = bytes.len();
    let mut at = start + 1;
    let name_end = (at..len)
        .find(|&i| space(bytes[i]) || matches!(bytes[i], b'/' | b'>'))
        .unwrap_or(len);
    let name = text(&bytes[at..name_end]).to_ascii_lowercase();
    at = name_end;
    let mut attrs: Vec<(String, String)> = Vec::new();
    loop {
        while at < len && (space(bytes[at]) || bytes[at] == b'/') {
            at += 1;
        }
        if at >= len || bytes[at] == b'>' {
            break;
        }
        // The first character of a name may be `=`.
        let key_start = at;
        at += 1;
        while at < len && !space(bytes[at]) && !matches!(bytes[at], b'/' | b'>' | b'=') {
            at += 1;
        }
        let key = text(&bytes[key_start..at]).to_ascii_lowercase();
        while at < len && space(bytes[at]) {
            at += 1;
        }
        let mut value = String::new();
        if bytes.get(at) == Some(&b'=') {
            at += 1;
            while at < len && space(bytes[at]) {
                at += 1;
            }
            let (raw, next) = match bytes.get(at) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let end = find(&bytes[at + 1..], &[quote]).map_or(len, |end| at + 1 + end);
                    (&bytes[at + 1..end], (end + 1).min(len))
                }
                _ => {
                    let end = (at..len)
                        .find(|&i| space(bytes[i]) || bytes[i] == b'>')
                        .unwrap_or(len);
                    (&bytes[at..end], end)
                }
            };
            value = decode(&text(raw));
            at = next;
        }
        if !attrs.iter().any(|(known, _)| *known == key) {
            attrs.push((key, value));
        }
    }
    let tag = Tag {
        at: start,
        name,
        attrs,
        text: None,
    };
    (tag, (at + 1).min(len))
}

/// Where the end tag of the raw text element `name` starts in `lower` (the
/// page in lowercase), looking from `from`: `</name`, then a space, `/` or
/// `>`; the end of the page when there is none.
fn end_tag(lower: &[u8], from: usize, name: &str) -> usize {
    let needle = format!("</{name}");
    let mut at = from;
    while let Some(offset) = find(&lower[at..], needle.as_bytes()) {
        let start = at + offset;
        let after = lower.get(start + needle.len()).copied();
        if after.is_some_and(|b| space(b) || matches!(b, b'/' | b'>')) {
            return start;
        }
        at = start + needle.len();
    }
    lower.len()
}

/// `raw` with its numeric character references and the few named ones a
/// URL hides behind (`&colon;`, `&Tab;`, `&NewLine;`, `&amp;`) decoded.
fn decode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let decoded = after
            .split_once(';')
            .filter(|(name, _)| name.len() < 12)
            .and_then(|(name, tail)| reference(name).map(|c| (c, tail)));
        match decoded {
            Some((c, tail)) => {
                out.push(c);
                rest = tail;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The character the reference `name` (between `&` and `;`) stands for.
fn reference(name: &str) -> Option<char> {
    let number = match name.strip_prefix('#') {
        Some(digits) => match digits.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => digits.parse().ok(),
        },
        None => {
            return match name {
                "colon" => Some(':'),
                "Tab" => Some('\t'),
                "NewLine" => Some('\n'),
                "amp" => Some('&'),
                _ => None,
            };
        }
    };
    number.and_then(char::from_u32)
}

#[cfg(test)]
mod tests;
