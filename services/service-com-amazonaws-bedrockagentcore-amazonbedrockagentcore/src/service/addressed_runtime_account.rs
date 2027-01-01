// SPDX-License-Identifier: CC0-1.0

//! The ACCOUNT a runtime call names, decided ahead of the constraint walk that judges the
//! request's own members.
//!
//! # The rule
//!
//! A runtime invocation states which account the runtime it addresses belongs to: its
//! `accountId` query is documented as "the account the runtime belongs to", and its
//! `agentRuntimeArn` label spells either the runtime's ARN or its `agentRuntimeId` (source:
//! `smithy_query(query="operation", operation="InvokeAgentRuntime")`). The resource such a call
//! addresses is therefore composed from the request ([`crate::state::addressed_runtime_arn`]),
//! and whether the caller may reach it is decided BEFORE the request's own members are judged —
//! the order AWS takes, so a caller that may not reach the agent is answered the modelled
//! `AccessDeniedException` (403) rather than told that one of its members is malformed.
//!
//! # Why a layer in front of the walk
//!
//! The framework's centralized request walk refuses every modelled constraint before any
//! handler runs, so the gate the handler behind this layer takes
//! ([`crate::state::authorize_addressed_account`]) is reached only by a request that walk
//! already served. The sibling operation of this plane reads its own request and so takes the
//! decision itself ([`crate::ops::invoke_agent_runtime_command`]); the one this layer stands in
//! front of is served by the generated sequence, which has no seam for a decision that precedes
//! it. Both ask the same question of the same composed resource, so two operations of one plane
//! cannot answer one class of request two ways.
//!
//! Nothing else is re-implemented: a request this layer does not refuse is handed to the
//! operation it wraps, which owns deserialize -> validate -> handle -> serialize and every
//! modelled error. The two members the decision needs are read from the REQUEST LINE — the
//! route's own label and its query — so no body is read here and a request of any size costs
//! this layer nothing.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, Service,
};

use crate::ops::types::{AccessDeniedException, SCHEMA_ACCESS_DENIED_EXCEPTION};

/// The `@httpQuery` the account a runtime call addresses is named in.
const ACCOUNT_ID_QUERY: &str = "accountId";

/// The status the model's `@httpError` gives `AccessDeniedException`, restated here because
/// this layer serializes the error itself rather than returning it through an operation's
/// error channel.
const ACCESS_DENIED_STATUS: u16 = 403;

/// The agent runtime `req` addresses, as the ARN the access decision is taken against.
///
/// Read from the request line alone: the route's second segment is the `agentRuntimeArn` label
/// (decoded as a non-greedy `@httpLabel` is, through the tree's one reading of one
/// — `service_common::percent_decode_path_label`), and the account is its `accountId` query.
/// `None` for a request whose route carries no such label, which this layer says nothing
/// about.
fn addressed(req: &RtRequest, endpoint_region: &str) -> Option<String> {
    let path = ::service_common::request_path(req.uri());
    let label = ::service_common::nth_path_segment(path, 1)
        .map(::service_common::percent_decode_path_label)
        .filter(|label| !label.is_empty())?;
    let account = req
        .uri()
        .split_once('?')
        .and_then(|(_, query)| ::service_common::query_parameter(query, ACCOUNT_ID_QUERY));
    Some(crate::state::addressed_runtime_arn(
        &label,
        account,
        endpoint_region,
    ))
}

/// One operation of the runtime plane, served so the access decision on the agent it addresses
/// is taken before the framework's walk judges the request's members.
///
/// Holds the SAME shared engine the operation was constructed from, because the decision reads
/// the calling principal's policies out of the one store every service of this emulator shares
/// and a decision that precedes the walk has no handler to read it in.
pub(crate) struct AddressedRuntimeAccount<Inner, Eng> {
    /// The operation — or the front already standing in front of it — this layer wraps.
    inner: Inner,
    /// See the struct docs.
    engine: ::std::sync::Arc<Eng>,
}

impl<Inner, Eng> AddressedRuntimeAccount<Inner, Eng> {
    /// Wrap one operation, already constructed from the shared engine.
    pub(crate) fn new(inner: Inner, engine: ::std::sync::Arc<Eng>) -> Self {
        Self { inner, engine }
    }
}

impl<Inner, Eng> ErasedOperation for AddressedRuntimeAccount<Inner, Eng>
where
    Inner: ErasedOperation,
    Eng: Send + Sync + 'static,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let region = crate::state::request_region(ctx.parts());
        let denial = addressed(req, &region).and_then(|addressed| {
            crate::state::authorize_addressed_account(
                &*self.engine,
                ctx,
                "InvokeAgentRuntime",
                &addressed,
            )
            .err()
        });
        let Some(denied) = denial else {
            return self.inner.run(svc, req, ctx);
        };
        // The MODELLED error, serialized through the same protocol an operation's own error
        // channel is serialized through, so the refusal a caller reads here is the one the
        // handler behind this layer answers.
        let definition = svc.definition();
        let refused = definition
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                &denied,
                &SCHEMA_ACCESS_DENIED_EXCEPTION,
                AccessDeniedException::shape_name(),
                ACCESS_DENIED_STATUS,
            )
            // The protocol writes one string member into its own envelope, so this cannot
            // fail; a codec that somehow could not is answered in the envelope the framework
            // renders a malformed request in.
            .unwrap_or_else(|error| definition.framework_error_response(error, req));
        Box::pin(std::future::ready(refused))
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.inner.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `GET`-shaped request of this plane's invocation route, carrying `query`.
    fn request(label: &str, query: &str) -> RtRequest {
        RtRequest::try_from(
            ::http::Request::builder()
                .method("POST")
                .uri(format!(
                    "https://bedrock-agentcore.us-east-1.amazonaws.com/runtimes/{label}/invocations{query}"
                ))
                .body(::aws_smithy_types::body::SdkBody::from("{}"))
                .expect("a well-formed request"),
        )
        .expect("a runtime request")
    }

    /// RULE: the resource is composed from the request line — the route's label and its
    /// `accountId` query — so the account a call NAMES is the account the decision is taken
    /// against, whichever spelling the label used.
    ///
    /// The rows differ along what the rule generalises over: whether the label spells an ARN or
    /// an id, whether the request names an account at all, and whether the account it names is
    /// one this endpoint serves.
    #[test]
    fn the_request_line_decides_which_agent_is_addressed() {
        const ARN: &str = "arn:aws:bedrock-agentcore:us-east-1:000000000000:runtime/probe-0a1b2c3d4e";
        // (case, the label as the route carries it, the query, the ARN it addresses)
        let rows: [(&str, &str, &str, Option<&str>); 5] = [
            (
                "an id under another account",
                "probe-0a1b2c3d4e",
                "?accountId=210987654321",
                Some("arn:aws:bedrock-agentcore:us-east-1:210987654321:runtime/probe-0a1b2c3d4e"),
            ),
            (
                "an id under this account",
                "probe-0a1b2c3d4e",
                "?accountId=000000000000",
                Some(ARN),
            ),
            (
                "an id and no account at all",
                "probe-0a1b2c3d4e",
                "",
                Some("probe-0a1b2c3d4e"),
            ),
            (
                "an encoded ARN label and no account",
                "arn%3Aaws%3Abedrock-agentcore%3Aus-east-1%3A000000000000%3Aruntime%2Fprobe-0a1b2c3d4e",
                "",
                Some(ARN),
            ),
            (
                "an encoded ARN label the account query places elsewhere",
                "arn%3Aaws%3Abedrock-agentcore%3Aus-east-1%3A000000000000%3Aruntime%2Fprobe-0a1b2c3d4e",
                "?accountId=210987654321&qualifier=DEFAULT",
                Some("arn:aws:bedrock-agentcore:us-east-1:210987654321:runtime/probe-0a1b2c3d4e"),
            ),
        ];
        for (case, label, query, expected) in rows {
            let composed = addressed(&request(label, query), "us-east-1");
            assert_eq!(
                composed.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {composed:?}"
            );
        }
    }
}
