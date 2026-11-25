//! The choice of a piece's component, as a small model is asked for it
//! and as its answer is read.
//!
//! A piece whose data more than one component is made for ([`undecided`])
//! is put to a model as one narrow question ([`super::context::decision_text`])
//! under [`INSTRUCTIONS`]. Its reply is read by [`read`]: the first JSON
//! object in it, held to the candidates and their options
//! ([`super::check`]). A reply that can't be read, or that chooses what
//! the data can't be shown by, is an error, and the asker takes
//! [`general`]: the component the data gets when nobody chooses.
//!
//! A fallback (the component that shows any file, or any structured
//! value: [`ComponentInfo::fallback`]) is always among the candidates, but
//! is no reason to ask: a picture is shown as a picture without a model
//! being asked whether it should be a plain file instead ([`asked`]).
//!
//! Nothing here calls a model. The app asks in its own code and the
//! bake-off asks every candidate model; both use these words and this
//! reading, so what is measured is what ships.

use serde_json::{Map, Value};

use super::described::{ComponentInfo, candidates, check};
use crate::piece::{DataType, Piece, Shown};

/// What the model is told before the question.
pub const INSTRUCTIONS: &str = "\
You choose how one piece of a project's data is shown to the person working on it.

The question names the project, the kind of item, the piece with what it holds, sample values \
when items have any, the kind's other pieces, and the candidate components, the general one \
first.

Choose the candidate whose `Use for` fits what the piece holds, going by what the piece is \
described as and its sample values rather than by its name alone. When no candidate clearly \
fits better than the first, choose the first. Set an option only when the chosen candidate \
lists it, and to one of its values when it lists values.

Answer with one JSON object and nothing else:
{\"component\": \"<a candidate's id>\", \"options\": {\"<option>\": \"<value>\"}, \"hint\": \"<one \
short line telling a person what to put in the piece>\"}
Leave `options` empty when no option applies.";

/// How many sample values a question carries at most.
pub const SAMPLES: usize = 3;

/// How many characters of a sample value a question carries at most.
pub const SAMPLE_CHARS: usize = 200;

/// The cap on an answer's length, in tokens: a short JSON object, with
/// room for a model that thinks first.
pub const MAX_TOKENS: u32 = 1024;

/// How many characters of a hint are kept.
pub const HINT_CHARS: usize = 160;

/// What was chosen for a piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// The component, with its options.
    pub shown: Shown,
    /// What to put in the piece, when the answer said.
    pub hint: Option<String>,
}

/// The components made for `data`, the one it gets when none is chosen
/// first: its candidates without the fallbacks
/// ([`ComponentInfo::fallback`]).
pub fn made_for(data: &DataType) -> Vec<&'static ComponentInfo> {
    let fitting = candidates(data).into_iter();
    fitting.filter(|info| !info.fallback()).collect()
}

/// Whether a model is asked which component shows `data`: only when more
/// than one component is made for it. With one, or with nothing but a
/// fallback, the first candidate is taken ([`general`]) and no call is
/// made.
pub fn asked(data: &DataType) -> bool {
    made_for(data).len() > 1
}

/// Whether `piece` has a choice nobody made: no component chosen, and
/// more than one made for its data ([`asked`]).
pub fn undecided(piece: &Piece) -> bool {
    piece.shown.is_none() && asked(&piece.data)
}

/// The component `data` gets when nobody chooses, or when a choice can't
/// be read: its first candidate, with no options.
pub fn general(data: &DataType) -> Shown {
    let first = candidates(data).into_iter().next();
    Shown {
        component: first.map(|info| info.id).unwrap_or_default().to_owned(),
        options: Map::new(),
    }
}

/// `text` cut to `most` characters, with an ellipsis when it was longer.
fn cut(text: &str, most: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}...", text.get(..at).unwrap_or_default().trim_end()),
        None => text.to_owned(),
    }
}

/// A sample value as a question carries it: its first [`SAMPLE_CHARS`]
/// characters.
pub fn sample(text: &str) -> String {
    cut(text, SAMPLE_CHARS)
}

/// The first JSON object in `reply`, whatever is written around it.
fn first_object(reply: &str) -> Option<Map<String, Value>> {
    let mut starts = reply.char_indices().filter(|(_, letter)| *letter == '{');
    starts.find_map(|(at, _)| {
        let rest = reply.get(at..).unwrap_or_default();
        let mut values = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        match values.next() {
            Some(Ok(Value::Object(object))) => Some(object),
            _ => None,
        }
    })
}

/// The choice `reply` makes for a piece holding `data`, or what is wrong
/// with it: no JSON object, no component, options that are not an object,
/// a component that can't show the data, or an option it doesn't take.
/// An option left as `null` is read as left out.
pub fn read(data: &DataType, reply: &str) -> Result<Decision, String> {
    let object = first_object(reply).ok_or("the answer holds no JSON object")?;
    let component = object
        .get("component")
        .and_then(Value::as_str)
        .ok_or("the answer names no component")?;
    let options = match object.get("options") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(options)) => options.clone(),
        Some(_) => return Err("the answer's options are not an object".to_owned()),
    };
    let shown = Shown {
        component: component.trim().to_owned(),
        options: options
            .into_iter()
            .filter(|(_, value)| !value.is_null())
            .collect(),
    };
    check(data, &shown)?;
    let hint = object
        .get("hint")
        .and_then(Value::as_str)
        .map(|hint| cut(hint, HINT_CHARS))
        .filter(|hint| !hint.is_empty());
    Ok(Decision { shown, hint })
}

#[cfg(test)]
mod tests;
