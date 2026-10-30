//! An item's values bound to the project's own files, so the code reads
//! what a panel tunes without ever reading PolyWright's records.
//!
//! The project's code never reads `.polywright/`: that folder is
//! PolyWright's, and a game that parses its item records breaks the day
//! their layout changes. A value the code needs lives in the project
//! instead, in one of two ways, picked per project by how it is built:
//!
//! - **A values file.** The item's part in [`VALUES_SLOT`], which every
//!   kind takes: a JSON object whose members named after the item's fields
//!   hold their values (`{"speed": 120, "hit_points": 3}`), at
//!   [`values_path`] by default. It suits a project that ships data files
//!   and loads them at run time (a Godot or web game). Setting such a
//!   field rewrites that member in place, in the same change and log entry
//!   (one undo puts both back); a change to the file from anywhere else
//!   (another program, a panel's text editor, a value set inside the part)
//!   is taken into the fields, or, when it doesn't fit them, flagged as
//!   [`drift`].
//! - **A constant in code.** A field bound to a named constant in a
//!   source file ([`ConstantBinding`], on the item's record), for a
//!   project whose values are compiled in. Setting the field rewrites just
//!   that constant's literal ([`rewrite_constant`]): exactly one
//!   definition must be found, and the code must still hold the value the
//!   item had, or the change is refused with why. A coder declares one
//!   with a [`MARKER`] on the constant's line, which PolyWright reads when
//!   the task lands ([`markers`]).
//!
//! [`drift`] says where an item and its files disagree, for the gap
//! review and the file watcher.

use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::item::ItemRecord;
use crate::kind::{Contract, ContractRef, KindCatalog, PartSlot};

/// The part slot every kind takes for an item's values file.
pub const VALUES_SLOT: &str = "values";

/// The type a values file has.
pub const VALUES_MIME: &str = "application/json";

/// What a coder writes on a constant's line to bind it to an item's field:
/// `polywright: character/frog-hero.speed`, in the language's comment.
pub const MARKER: &str = "polywright:";

/// The slot [`VALUES_SLOT`] names, for a kind that declares none of its own.
static VALUES_PART: LazyLock<PartSlot> = LazyLock::new(|| PartSlot {
    name: VALUES_SLOT.to_owned(),
    accepts: vec![VALUES_MIME.to_owned()],
    many: false,
    description: "The item's values, as the project's code reads them: a JSON object of its \
                  fields."
        .to_owned(),
    purpose: None,
    contract: Some(ContractRef::current(Contract::Values)),
    spec: serde_json::Map::new(),
});

/// The slot every kind takes for its items' values files.
pub fn values_slot() -> &'static PartSlot {
    &VALUES_PART
}

/// Where the values file of `kind`'s item `id` goes by default:
/// `data/<kind>/<id>.json`.
pub fn values_path(kind: &str, id: &str) -> String {
    format!("data/{kind}/{id}.json")
}

/// One of an item's fields bound to a named constant in a source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstantBinding {
    /// The field, by name (a top-level field of the item).
    pub field: String,
    /// The source file, relative to the project root.
    pub path: ProjectPath,
    /// The constant, as the code names it.
    pub name: String,
}

/// A constant a coder bound with a [`MARKER`]: the item (`kind/id`), its
/// field and the constant's name, as the line says them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// The item, `kind/id`.
    pub item: String,
    /// The field.
    pub field: String,
    /// The constant defined on the marker's line.
    pub name: String,
}

/// Whether `c` can be part of a name in code.
fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where the literal of `name`'s one definition in `text` is, or why it
/// can't be changed: no definition with a plain value, or more than one.
pub fn constant_literal(text: &str, name: &str) -> Result<Range<usize>, String> {
    let found = definitions(text, name);
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("defines no {name} with a plain value")),
        many => Err(format!(
            "defines {name} {} times, so which one to change is unclear",
            many.len()
        )),
    }
}

/// The literals of every definition of `name` in `text`.
fn definitions(text: &str, name: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices(name) {
        let before = text.get(..at).and_then(|text| text.chars().next_back());
        let end = at + name.len();
        let after = text.get(end..).unwrap_or_default();
        if before.is_some_and(ident) || after.chars().next().is_some_and(ident) {
            continue;
        }
        let line = text.get(..at).and_then(|text| text.rfind('\n'));
        let prefix = text
            .get(line.map_or(0, |at| at + 1)..at)
            .unwrap_or_default();
        if let Some(literal) = defined(prefix, after) {
            found.push(end + literal.start..end + literal.end);
        }
    }
    found
}

/// Where the literal is in `after`, the text just past a name whose line
/// starts with `prefix`, when the name is defined there with a plain
/// value: `const NAME: float = 1.0`, `NAME := 1`, `let NAME = "a"`,
/// `#define NAME 1`. Its line holds only words before it (keywords such as
/// `const`, `pub(crate)` or `@export`), so `self.speed = 1` is no
/// definition.
fn defined(prefix: &str, after: &str) -> Option<Range<usize>> {
    let define = prefix.trim() == "#define";
    let words = prefix
        .chars()
        .all(|c| ident(c) || c.is_whitespace() || "@()".contains(c));
    if !(define || words) {
        return None;
    }
    let mut at = skip_space(after, 0);
    if define {
        // `#define NAME 1`: a space, then the value.
        (at > 0).then_some(())?;
    } else {
        let rest = after.get(at..).unwrap_or_default();
        if rest.starts_with(':') && !rest.starts_with(":=") {
            // A type: `: float`, up to the `=` on the same line.
            let typed = rest.get(1..).unwrap_or_default();
            let stop = typed.find(['=', '\n', ';', ','])?;
            typed
                .get(stop..)
                .unwrap_or_default()
                .starts_with('=')
                .then_some(())?;
            at += 1 + stop;
        }
        let rest = after.get(at..).unwrap_or_default();
        let op = match () {
            _ if rest.starts_with(":=") => 2,
            _ if rest.starts_with("==") || rest.starts_with("=>") => return None,
            _ if rest.starts_with('=') => 1,
            _ => return None,
        };
        at = skip_space(after, at + op);
    }
    let len = literal_len(after.get(at..).unwrap_or_default())?;
    Some(at..at + len)
}

/// `at` in `text`, past spaces and tabs (never a line's end).
fn skip_space(text: &str, at: usize) -> usize {
    let rest = text.get(at..).unwrap_or_default();
    at + rest.len() - rest.trim_start_matches([' ', '\t']).len()
}

/// How long the plain literal `text` starts with is: a number, a switch
/// or a quoted text on one line.
fn literal_len(text: &str) -> Option<usize> {
    let first = text.chars().next()?;
    if first == '"' || first == '\'' {
        let mut escaped = false;
        for (at, c) in text.char_indices().skip(1) {
            match c {
                '\n' => return None,
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if c == first => return Some(at + 1),
                _ => {}
            }
        }
        return None;
    }
    for word in ["true", "false", "True", "False"] {
        let past = text.get(word.len()..).and_then(|rest| rest.chars().next());
        if text.starts_with(word) && !past.is_some_and(ident) {
            return Some(word.len());
        }
    }
    number_len(text)
}

/// How long the number `text` starts with is: `-12`, `1_000`, `0.5`,
/// `1e3`; a suffix after it (`1.0f`, `2u8`) is kept, not taken. A number
/// in another base (`0x1f`) is none.
fn number_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = usize::from(bytes.first() == Some(&b'-'));
    let digits = |from: usize| {
        let run = bytes.get(from..).unwrap_or_default();
        run.iter()
            .take_while(|b| b.is_ascii_digit() || **b == b'_')
            .count()
    };
    let whole = digits(at);
    if whole == 0 || !bytes.get(at).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    if bytes.get(at) == Some(&b'0') && bytes.get(at + 1).is_some_and(|b| b"xXbBoO".contains(b)) {
        return None;
    }
    at += whole;
    if bytes.get(at) == Some(&b'.') && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
        at += 1 + digits(at + 1);
    }
    if bytes.get(at).is_some_and(|b| b"eE".contains(b)) {
        let sign = usize::from(bytes.get(at + 1).is_some_and(|b| b"+-".contains(b)));
        let power = digits(at + 1 + sign);
        if power > 0 {
            at += 1 + sign + power;
        }
    }
    Some(at)
}

/// The value the literal `text` writes: a number, a switch or a text.
pub fn literal_value(text: &str) -> Option<Value> {
    match text {
        "true" | "True" => return Some(Value::Bool(true)),
        "false" | "False" => return Some(Value::Bool(false)),
        _ => {}
    }
    if let Some(inner) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        let parsed = serde_json::from_str(text).ok();
        return Some(parsed.unwrap_or_else(|| Value::String(inner.to_owned())));
    }
    if let Some(inner) = text
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        return Some(Value::String(
            inner.replace("\\'", "'").replace("\\\\", "\\"),
        ));
    }
    serde_json::from_str::<serde_json::Number>(&text.replace('_', ""))
        .ok()
        .map(Value::Number)
}

/// The literal that writes `value` where `old` was, in its style: a
/// number keeps its decimal point, a switch its capital, a text its
/// quotes. Only numbers, switches and texts are constants.
pub fn literal_for(value: &Value, old: &str) -> Result<String, String> {
    match value {
        Value::Bool(on) => Ok(match (old.starts_with(['T', 'F']), on) {
            (true, true) => "True",
            (true, false) => "False",
            (false, true) => "true",
            (false, false) => "false",
        }
        .to_owned()),
        Value::Number(number) => {
            let decimal = old.contains(['.', 'e', 'E']) && !old.starts_with(['"', '\'']);
            match (decimal, number.as_i64()) {
                (true, Some(whole)) => Ok(format!("{whole}.0")),
                _ => Ok(number.to_string()),
            }
        }
        Value::String(text) => match old.starts_with('\'') {
            true => Ok(format!(
                "'{}'",
                text.replace('\\', "\\\\").replace('\'', "\\'")
            )),
            false => Ok(value.to_string()),
        },
        _ => Err("a constant holds a number, a switch or a text".to_owned()),
    }
}

/// Whether `a` and `b` are the same value, a number the same whatever its
/// spelling (`120` and `120.0`).
pub fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// Why a constant can't be set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unset {
    /// The code has no one definition of it with a plain value.
    Unclear(String),
    /// The code holds another value than the item had: it changed since.
    Changed(String),
    /// The value is no number, switch or text.
    NotPlain(String),
}

impl Unset {
    /// The error code it is refused with, and why.
    pub fn split(self) -> (ErrorCode, String) {
        match self {
            Unset::Unclear(why) => (ErrorCode::BindingUnresolvable, why),
            Unset::Changed(why) => (ErrorCode::StaleWorkingCopy, why),
            Unset::NotPlain(why) => (ErrorCode::SchemaViolation, why),
        }
    }
}

/// `text` with the constant `binding` names set to `value`, when the code
/// holds exactly one definition of it whose value is `was` (the item's
/// value before; `None` when it had none); `None` when it holds `value`
/// already. Else why not.
pub fn rewrite_constant(
    text: &str,
    binding: &ConstantBinding,
    was: Option<&Value>,
    value: &Value,
) -> Result<Option<String>, Unset> {
    let literal = constant_literal(text, &binding.name).map_err(Unset::Unclear)?;
    let old = text.get(literal.clone()).unwrap_or_default();
    let now = literal_value(old);
    let holds = |value: &Value| now.as_ref().is_some_and(|now| same(now, value));
    if holds(value) {
        return Ok(None);
    }
    if let Some(was) = was
        && !holds(was)
    {
        return Err(Unset::Changed(format!(
            "has {} = {old}, but the item says {was}: the code changed since, and setting it \
             would lose that",
            binding.name
        )));
    }
    let new = literal_for(value, old).map_err(Unset::NotPlain)?;
    let mut out = String::with_capacity(text.len() + new.len());
    out.push_str(text.get(..literal.start).unwrap_or_default());
    out.push_str(&new);
    out.push_str(text.get(literal.end..).unwrap_or_default());
    Ok(Some(out))
}

/// The largest file searched for a constant, in bytes.
pub const MAX_SEARCHED: u64 = 256 * 1024;

/// How a [`ConstantBinding`] stands in the project's code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// Its constant is defined once where it is bound.
    Found,
    /// Its constant is gone from where it is bound and defined once in
    /// exactly one other file, and nowhere else: it moved there.
    Moved(ProjectPath),
    /// It can't be found once: why (said after `<field>'s constant
    /// <name>`), and the files that define it once, to pick from.
    Broken {
        /// Why, such as `is no longer in scripts/player.gd`.
        why: String,
        /// The files that define it once.
        candidates: Vec<ProjectPath>,
    },
}

/// The text of the file `path`, when it is text no larger than
/// [`MAX_SEARCHED`].
fn small_text(path: &Path) -> Option<String> {
    let small = std::fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_SEARCHED);
    small.then(|| std::fs::read_to_string(path).ok()).flatten()
}

/// How many times the bound file `path` under `root` defines `name`, or
/// `None` when it is not there as text.
pub fn defined_here(root: &Path, path: &ProjectPath, name: &str) -> Option<usize> {
    small_text(&root.join(path.as_str())).map(|text| definitions(&text, name).len())
}

/// Why a binding of `name` to `path` is broken, when the file defines it
/// `here` times (`None`: the file isn't there): said after
/// `<field>'s constant <name>`; `None` when it is defined once.
pub fn broken_here(path: &ProjectPath, here: Option<usize>) -> Option<String> {
    match here {
        Some(1) => None,
        Some(0) => Some(format!("is no longer in {path} as a plain value")),
        Some(many) => Some(format!(
            "is defined {many} times in {path}, so which one is bound is unclear"
        )),
        None => Some(format!("is no longer in {path}: the file is gone")),
    }
}

/// Every file of the project at `root` (as git sees it, PolyWright's own
/// folder left out) that defines `name`, with how many times.
pub fn defining(root: &Path, name: &str) -> Vec<(ProjectPath, usize)> {
    let walk = crate::walk::project_walk(root, None, Box::new(|_| true));
    let mut found = Vec::new();
    for entry in walk.flatten() {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Some(text) = small_text(entry.path()) else {
            continue;
        };
        let count = definitions(&text, name).len();
        let path = ProjectPath::new(&crate::walk::relative(root, entry.path()));
        if let (true, Ok(path)) = (count > 0, path) {
            found.push((path, count));
        }
    }
    found
}

/// How `binding` stands in the project at `root`: found where it is bound,
/// moved to the one other file that defines it once, or broken.
pub fn standing(root: &Path, binding: &ConstantBinding) -> Standing {
    let here = defined_here(root, &binding.path, &binding.name);
    let Some(why) = broken_here(&binding.path, here) else {
        return Standing::Found;
    };
    let elsewhere: Vec<(ProjectPath, usize)> = defining(root, &binding.name)
        .into_iter()
        .filter(|(path, _)| *path != binding.path)
        .collect();
    let candidates: Vec<ProjectPath> = elsewhere
        .iter()
        .filter(|(_, count)| *count == 1)
        .map(|(path, _)| path.clone())
        .collect();
    let gone = here.is_none_or(|count| count == 0);
    if let ([(path, 1)], true) = (elsewhere.as_slice(), gone) {
        return Standing::Moved(path.clone());
    }
    let why = match (gone, elsewhere.len()) {
        (true, 0) => format!("{why}, and no code of the project defines it"),
        (true, files) => format!("{why}; {files} files define it, so where it went is unclear"),
        (false, _) => why,
    };
    Standing::Broken { why, candidates }
}

/// A binding found where its constant is defined once now, with that
/// file's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// The binding, its file the one that defines the constant once.
    pub binding: ConstantBinding,
    /// That file's text.
    pub text: String,
}

/// `binding` checked against the project at `root` before its constant
/// is set: as it is when its constant is still where it is bound, bound
/// to the one file it moved to, else why it is broken (a guessed place
/// is never written).
pub fn locate(root: &Path, binding: &ConstantBinding) -> Result<Located, String> {
    let path = match standing(root, binding) {
        Standing::Found => binding.path.clone(),
        Standing::Moved(path) => path,
        Standing::Broken { why, .. } => return Err(why),
    };
    let text = small_text(&root.join(path.as_str())).unwrap_or_default();
    let binding = ConstantBinding {
        path,
        ..binding.clone()
    };
    Ok(Located { binding, text })
}

/// The members of the values file `bytes`, or why it holds none: it must
/// be a JSON object.
pub fn values_of(bytes: &[u8]) -> Result<Map<String, Value>, String> {
    match serde_json::from_slice(bytes) {
        Ok(Value::Object(members)) => Ok(members),
        Ok(_) => Err("isn't a JSON object".to_owned()),
        Err(error) => Err(format!("isn't JSON ({error})")),
    }
}

/// The names of the fields `record`'s kind has, in `catalog`.
fn field_names(catalog: &KindCatalog, record: &ItemRecord) -> Vec<String> {
    let schema = catalog
        .get(record.kind.as_str())
        .and_then(|kind| kind.fields.as_ref());
    let names = schema.and_then(|schema| schema["properties"].as_object());
    names
        .into_iter()
        .flat_map(|names| names.keys().cloned())
        .collect()
}

/// What is wrong with the values file `members` of `record`, whose kind's
/// fields are `names`: it names a member that is no field of the kind
/// (the file's members are the kind's fields, nothing else). `None` when
/// every member is one.
fn unknown_members(
    names: &[String],
    record: &ItemRecord,
    members: &Map<String, Value>,
) -> Option<String> {
    let unknown: Vec<&str> = members
        .keys()
        .filter(|name| !names.contains(name))
        .map(String::as_str)
        .collect();
    let (verb, fields) = match unknown.len() {
        0 => return None,
        1 => ("is", "field"),
        _ => ("are", "fields"),
    };
    Some(format!(
        "names {}, which {verb} no {fields} of {}",
        unknown.join(", "),
        record.kind
    ))
}

/// `record`'s fields with every member of the values file `members` taken
/// in; or why not: a member that names no field of its kind in `catalog`
/// (the file's members are the kind's fields, nothing else).
pub fn taken(
    catalog: &KindCatalog,
    record: &ItemRecord,
    members: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
    let names = field_names(catalog, record);
    if let Some(why) = unknown_members(&names, record, members) {
        return Err(why);
    }
    let mut fields = record.fields.clone();
    for name in names {
        if let Some(value) = members.get(&name) {
            fields.insert(name, value.clone());
        }
    }
    Ok(fields)
}

/// The line of a [`MARKER`]ed constant on `line`, when it is one: the item
/// and field it names, and the name the line defines.
fn marker_on(line: &str) -> Option<Marker> {
    let at = line.find(MARKER)?;
    let named = line
        .get(at + MARKER.len()..)
        .unwrap_or_default()
        .split_whitespace()
        .next()?;
    let (item, field) = named.rsplit_once('.')?;
    crate::item::ItemKey::parse(item).ok()?;
    let field = field.trim_end_matches(|c: char| !ident(c));
    (!field.is_empty() && field.chars().all(ident)).then_some(())?;
    let code = line.get(..at).unwrap_or_default();
    let mut start = None;
    for (at, c) in code.char_indices() {
        match (ident(c), start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                let name = code.get(from..at).unwrap_or_default();
                let (before, after) = code.split_at(at);
                if defined(before.get(..from).unwrap_or_default(), after).is_some() {
                    return Some(Marker {
                        item: item.to_owned(),
                        field: field.to_owned(),
                        name: name.to_owned(),
                    });
                }
                start = None;
            }
            _ => {}
        }
    }
    None
}

/// Every constant `text` binds with a [`MARKER`], in its order.
pub fn markers(text: &str) -> Vec<Marker> {
    text.lines().filter_map(marker_on).collect()
}

/// Where `record` and the files its values are bound to disagree, a line
/// each, with `read` giving a project file's bytes (`None`: not there):
/// a values file that isn't there or isn't a JSON object, a member of it
/// that is no field of the kind or whose value isn't the field's, a
/// constant that can't be found once, or whose value isn't the field's.
pub fn drift(
    catalog: &KindCatalog,
    record: &ItemRecord,
    read: &dyn Fn(&ProjectPath) -> Option<Vec<u8>>,
) -> Vec<String> {
    let key = record.key();
    let mut lines = Vec::new();
    let names = field_names(catalog, record);
    for part in record.parts.iter().filter(|part| part.slot == VALUES_SLOT) {
        let path = &part.path;
        let Some(bytes) = read(path) else {
            lines.push(format!("{key}'s values file {path} is not there"));
            continue;
        };
        let members = match values_of(&bytes) {
            Ok(members) => members,
            Err(why) => {
                lines.push(format!("{key}'s values file {path} {why}"));
                continue;
            }
        };
        if let Some(why) = unknown_members(&names, record, &members) {
            lines.push(format!("{key}'s values file {path} {why}"));
        }
        for name in &names {
            let (Some(file), item) = (members.get(name), record.fields.get(name)) else {
                continue;
            };
            if !item.is_some_and(|item| same(item, file)) {
                let item = item.map_or_else(|| "nothing".to_owned(), Value::to_string);
                lines.push(format!(
                    "{key}'s values file {path} says {name} is {file}, but the item says {item}"
                ));
            }
        }
    }
    for binding in &record.constants {
        let (path, name, field) = (&binding.path, &binding.name, &binding.field);
        let Some(text) = read(path).and_then(|bytes| String::from_utf8(bytes).ok()) else {
            lines.push(format!(
                "{key}'s {field} is bound to {name} in {path}, which is not there"
            ));
            continue;
        };
        let literal = match constant_literal(&text, name) {
            Ok(literal) => literal,
            Err(why) => {
                lines.push(format!(
                    "{key}'s {field} is bound to {name}, but {path} {why}"
                ));
                continue;
            }
        };
        let old = text.get(literal).unwrap_or_default();
        let item = record.fields.get(field);
        let agrees = literal_value(old)
            .zip(item)
            .is_some_and(|(code, item)| same(&code, item));
        if !agrees {
            let item = item.map_or_else(|| "nothing".to_owned(), Value::to_string);
            lines.push(format!(
                "{key}'s {field} is {item}, but {name} in {path} is {old}"
            ));
        }
    }
    lines
}

pub mod reads;

#[cfg(test)]
mod tests;
