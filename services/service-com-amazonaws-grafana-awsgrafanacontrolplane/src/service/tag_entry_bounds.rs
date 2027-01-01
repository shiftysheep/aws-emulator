// SPDX-License-Identifier: CC0-1.0

//! How the layer in front of this service's handlers answers a request whose TAG COLLECTION
//! carries a value outside the window the model publishes for it.
//!
//! `TagValue`'s `@length` is a constraint on a map's VALUE SHAPE, so the walk ahead of the
//! handlers does report it — at the offending ENTRY (`tags.<key>`) with the one bound it broke,
//! which is not where the tagging layer states it. That layer states the clause at the
//! COLLECTION member, quoting the whole map the request carried and nesting every requirement a
//! value has to satisfy, so the report is built here, from the request, rather than from the
//! violations alone: the walk reports one entry and the clause quotes the collection.
//!
//! The report ITSELF is [`crate::state::tag_entry_report`], the one place this service builds
//! one, so the collection a request is refused for is worded the same whether this layer weighed
//! it (a value outside its window, which the walk reports) or the handler did (a KEY outside
//! its window, which no walk ahead of a handler reports at all). The CODE is the one this
//! layer refuses a body with ([`::service_common::front_door::BAD_REQUEST_EXCEPTION`]): the
//! collection was weighed where the body was.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_common::front_door::BAD_REQUEST_EXCEPTION;
use ::service_common::submitted_collections::submitted_map_entries;
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Refused, Violation};

/// The member both writers of a collection of this service bind it to on the wire, which is
/// the first segment of the path the walk reports an offending entry at (`<map member>.<key>`).
const TAGS_MEMBER: &str = "tags";

/// The refusal the tagging layer states for the collection `req` carries, or `None` when the
/// refusal is not that layer's — in which case the request is left to the layers that answer
/// for the body.
///
/// It is that layer's when the request breaks a modelled constraint at an ENTRY of the tag
/// collection and nothing else — a body that breaks a class from each side is left whole to one
/// voice — and when the collection it carried does break one of the windows that layer holds an
/// entry to. The collection is read back from the request because the clause quotes it whole.
pub fn tag_entry_refusal(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
) -> Option<Refused> {
    let only_the_tag_collection = !refused.is_empty()
        && refused.iter().all(|(violation, _)| {
            violation
                .path
                .split_once('.')
                .is_some_and(|(member, _)| member == TAGS_MEMBER)
        });
    if !only_the_tag_collection {
        return None;
    }
    let entries = submitted_map_entries(req.body().bytes().unwrap_or_default(), TAGS_MEMBER)?;
    let report = crate::state::tag_entry_report(
        entries
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
    )?;
    Some(Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message: report,
    })
}
