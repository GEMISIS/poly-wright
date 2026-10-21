//! The `to-open` builtin: JSON naming something to open (`{"path"}`,
//! `{"href"}`, a path string, or already a request) as an `open+json`
//! request, so it pipes into an `open` sink
//! ([`crate::open::request_from_json`]).

use super::{emit, fail, single};
use crate::host::{
    CancelToken, Named, Transform, TransformCall, TransformError, TransformErrorKind,
};
use crate::mime::Mime;

/// `to-open`.
pub(super) struct ToOpen {
    /// The output port and type.
    pub(super) out: (String, Mime),
}

impl Transform for ToOpen {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let request = crate::open::request_from_json(&single(call)?)
            .map_err(|why| fail(TransformErrorKind::Runtime, why))?;
        Ok(vec![emit(&self.out.0, &self.out.1, &request)])
    }
}
