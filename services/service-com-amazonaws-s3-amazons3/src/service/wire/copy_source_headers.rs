// SPDX-License-Identifier: CC0-1.0

//! The request headers that QUALIFY a copy source, read over the request as it arrived.
//!
//! One concern of its own, beside the request document [`super::request_document`] normalizes:
//! which of those headers the operation being served takes at all. The codec drops a header no
//! member binds, so a copy carrying one would be performed as though the caller had never
//! qualified it — which is why the reading is made here, over the request's own headers, and
//! why the refusal that follows from it echoes the name and the value as sent.

use super::*;

/// The prefix every request header that QUALIFIES a copy source carries: the copy source
/// itself is `x-amz-copy-source` (`crate::state::COPY_SOURCE_ARGUMENT`) and each header saying
/// something ABOUT it — the conditions it is read under, the range a part copy takes, the
/// customer-provided key the source was stored under — spells that name followed by what it
/// qualifies.
const COPY_SOURCE_HEADER_PREFIX: &str = "x-amz-copy-source-";

/// The copy-source header `parts` carried that the operation being served binds NO member to,
/// as `(name, value)` with both spelled as the request sent them — or `None` for a request
/// whose copy-source headers that operation all takes.
///
/// Every header in that namespace ([`COPY_SOURCE_HEADER_PREFIX`]) states something about the
/// object `x-amz-copy-source` names, so one the operation binds nothing from asks the copy for
/// a qualification it has no form for — a byte range of the source where only a part copy
/// takes one, a customer-provided key spelled under a name no member carries — and S3 refuses
/// the request for that header instead of performing a copy the caller believes was qualified
/// (`crate::state::ILLEGAL_COPY_HEADER_MESSAGE` is the sentence it words it with, and the
/// `<ArgumentName>` / `<ArgumentValue>` pair beside it carries the name and the value as
/// sent).
///
/// WHICH of them an operation takes is the MODEL's answer, read through the same lookup
/// [`super::unbound_header`] reads one named header by: a whole-object copy binds the four
/// conditions and the source's own SSE-C members
/// (`smithy_query(query="operation",operation="CopyObject")`), and a part copy binds
/// `x-amz-copy-source-range` beside them (`CopySourceRange` on `UploadPartCopy`).
///
/// Taken in NAME order where a request carries more than one, so what such a request is told
/// is a property of the request rather than of the order its headers happened to arrive in. A
/// header whose value is not text no refusal can echo is left to the boundary's own reading of
/// the request.
pub(crate) fn unbound_copy_source_header(
    parts: &::http::request::Parts,
    input_schema: &Schema,
) -> Option<(String, String)> {
    parts
        .headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            name.len() > COPY_SOURCE_HEADER_PREFIX.len()
                && name
                    .get(..COPY_SOURCE_HEADER_PREFIX.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(COPY_SOURCE_HEADER_PREFIX))
                && header_member(input_schema, name).is_none()
        })
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .min_by(|(left, _), (right, _)| left.cmp(right))
}
