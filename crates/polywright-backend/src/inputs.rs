//! Typed values for the inputs a run graph declares.
//!
//! A graph declares each input with a type (`text`, `bool`, `int`,
//! `float`, `choice`, `list`, `record`, `file`, `path` and a few that are
//! written as text). A start gives each a value of that type by name
//! ([`TaskRequest::inputs`](crate::TaskRequest::inputs)). A `file` value is
//! not the file: it names one of the request's attachments, which carries
//! the bytes.

use std::collections::BTreeMap;

use crate::TaskAttachment;

/// A number with a fraction, equal to another when their bits are: a
/// request that carries one can still be compared whole.
#[derive(Debug, Clone, Copy)]
pub struct Real(pub f64);

impl PartialEq for Real {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for Real {}

/// One value for a declared input, as its type takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputValue {
    /// Text, for a `text` input, and for a `model`, `blueprint`, `duration`
    /// or `url` input, each of which is written in words.
    Text(String),
    /// `true` or `false`, for a `bool` input.
    Bool(bool),
    /// A whole number, for an `int` or a `float` input.
    Int(i64),
    /// A number, for a `float` input.
    Float(Real),
    /// One of the options a `choice` input lists, by its word.
    Choice(String),
    /// A value per item, for a `list` input: each as the list's item type
    /// takes it, so a list of files is a list of [`InputValue::File`].
    List(Vec<InputValue>),
    /// A value per named field, for a `record` input.
    Record(BTreeMap<String, InputValue>),
    /// A file, for a `file` input: the [`TaskAttachment::name`] of one of
    /// the request's attachments.
    ///
    /// Leviath places a file given as an input's whole value in the region
    /// the input binds, and holds it to the input's `accepts`. A file named
    /// inside a list or a record goes where its own attachment says
    /// ([`TaskAttachment::region`]), so that one must say
    /// ([`place_listed_files`]).
    File(String),
    /// A path inside the task's workspace, relative to it, for a `path`
    /// input: how a file reaches a fan-out worker, which shares its
    /// parent's folder and cannot be handed an attachment.
    Path(String),
}

impl InputValue {
    /// `text` as a text value.
    pub fn text(text: &str) -> Self {
        Self::Text(text.to_string())
    }

    /// `number` as a `float` value.
    pub fn float(number: f64) -> Self {
        Self::Float(Real(number))
    }

    /// The value for a list-of-file input: one [`InputValue::File`] per
    /// attachment name, in order.
    pub fn files(names: &[&str]) -> Self {
        let files = names.iter().map(|name| Self::File((*name).to_string()));
        Self::List(files.collect())
    }

    /// The value for a `record` input from its fields, by name.
    pub fn record(fields: &[(&str, InputValue)]) -> Self {
        let fields = fields
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.clone()));
        Self::Record(fields.collect())
    }

    /// The name of every attachment it names, at any depth, in order.
    pub fn attachments(&self) -> Vec<&str> {
        match self {
            Self::File(name) => vec![name],
            Self::List(items) => items.iter().flat_map(Self::attachments).collect(),
            Self::Record(fields) => fields.values().flat_map(Self::attachments).collect(),
            _ => Vec::new(),
        }
    }

    /// The attachments it names inside a list or a record: the ones Leviath
    /// does not place in the input's own region.
    pub fn listed_attachments(&self) -> Vec<&str> {
        match self {
            Self::File(_) => Vec::new(),
            nested => nested.attachments(),
        }
    }
}

/// One declared input's value, by the input's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskInput {
    /// The input, as the graph declares it.
    pub name: String,
    /// Its value.
    pub value: InputValue,
}

impl TaskInput {
    /// `value` for the input `name`.
    pub fn new(name: &str, value: InputValue) -> Self {
        Self {
            name: name.to_string(),
            value,
        }
    }
}

/// Send each file that `inputs` name inside a list or a record to the
/// region its input binds.
///
/// `regions` says which region each input binds, by the input's name (a
/// blueprint's declared inputs say:
/// [`TypedInput::region`](polywright_core::graph_inputs::TypedInput::region)).
/// Leviath fills an input's region with a file only when the file is the
/// input's whole value; a file in a list would land in the task region
/// instead. So each such attachment that names no region of its own gets
/// its input's. An attachment that already names one, an input that binds
/// none, and a file that is an input's whole value are left as they are.
pub fn place_listed_files(
    inputs: &[TaskInput],
    regions: &BTreeMap<String, String>,
    attachments: &mut [TaskAttachment],
) {
    for input in inputs {
        let Some(region) = regions.get(&input.name) else {
            continue;
        };
        let listed = input.value.listed_attachments();
        for attachment in attachments
            .iter_mut()
            .filter(|attachment| attachment.region.is_none())
            .filter(|attachment| listed.contains(&attachment.name.as_str()))
        {
            attachment.region = Some(region.clone());
        }
    }
}

#[cfg(test)]
mod tests;
