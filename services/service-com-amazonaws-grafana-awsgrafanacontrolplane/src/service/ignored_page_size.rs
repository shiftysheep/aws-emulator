// SPDX-License-Identifier: CC0-1.0

//! The seam that takes a page size OFF the request line of the one listing that does not
//! read it.
//!
//! # The rule
//!
//! Recorded behaviour: `ListVersions` answers the WHOLE set it serves in one page and carries
//! no `nextToken`, whatever `maxResults` the request named — including values outside the
//! `@range(min: 1, max: 100)` the member publishes, which it serves rather than refuses. The
//! catalogue it publishes is small and fixed, so the member is not what the answer is cut by:
//! this listing does not read it at all.
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and its validate
//! step enforces every modelled constraint before a handler runs — so a handler that simply
//! ignores the member still never SEES a value outside the range: the walk refuses it first.
//! A listing that serves such a value therefore has to be handed a request line that does not
//! carry it, which is what this seam does.
//!
//! Nothing else about the request changes: the path, the method, the headers, the body and
//! every other query pair are carried over byte for byte, and a request naming no page size
//! at all is handed on exactly as it arrived. Every other listing of this service reads its
//! page size the way the model declares it ([`crate::state::page_size`]) and is served
//! through no seam.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The member this seam takes off the request line, as the listing's `@httpQuery` binds it
/// (`smithy_query(query="operation",operation="ListVersions")`).
const MAX_RESULTS_QUERY: &str = "maxResults";

/// One listing served with its page size taken off the request line.
pub struct IgnoredPageSize {
    /// The listing itself, behind whatever layers it is served through.
    served: Box<dyn ErasedOperation>,
}

impl IgnoredPageSize {
    /// Serve `served` with no page size on the request line it reads.
    pub(super) fn new(served: impl ErasedOperation + 'static) -> Self {
        Self {
            served: Box::new(served),
        }
    }
}

impl ErasedOperation for IgnoredPageSize {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The rebuilt request lives for the length of this call, which is the whole of
            // the one it is handed to.
            match request_without_page_size(req) {
                Some(rebuilt) => self.served.run(svc, &rebuilt, ctx).await,
                None => self.served.run(svc, req, ctx).await,
            }
        })
    }

    /// The served listing's modelled auth schemes: taking a query pair off the request line
    /// must not change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// `req` with every pair binding the page-size member dropped, or `None` when it carries
/// none — in which case there is nothing to rebuild.
///
/// A request this emulator cannot rebuild is left as it arrived, which is the one path where
/// the reading is not applied; it is traced rather than silently taken.
fn request_without_page_size(req: &RtRequest) -> Option<RtRequest> {
    let (path, query) = req.uri().split_once('?')?;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty() && !binds_page_size(pair))
        .collect();
    if kept.len() == query.split('&').filter(|pair| !pair.is_empty()).count() {
        return None;
    }
    let target = if kept.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", kept.join("&"))
    };
    let mut rebuilt = req.try_clone().or_else(|| {
        ::tracing::warn!(
            "a page size was left for the modelled walk to read: the request cannot be rebuilt"
        );
        None
    })?;
    match rebuilt.set_uri(target) {
        Ok(()) => Some(rebuilt),
        Err(_) => {
            ::tracing::warn!(
                "a page size was left for the modelled walk to read: the rewritten target does \
                 not parse"
            );
            None
        }
    }
}

/// Whether one query pair binds the page-size member.
///
/// The NAME is compared decoded, the way the protocol's own query deserializer binds a
/// member, so whichever spelling the client wrote the parameter in is the one dropped.
fn binds_page_size(pair: &str) -> bool {
    let (name, _value) = pair.split_once('=').unwrap_or((pair, ""));
    ::smithy_server_runtime::percent_decode(name) == MAX_RESULTS_QUERY
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// A request for `uri`, as the router hands one to an operation.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_uri(uri).expect("a target the test states");
        req
    }

    /// RULE: every pair binding the page-size member is taken off the request line and every
    /// other pair is carried over byte for byte; a request naming no page size is handed on
    /// as it arrived.
    ///
    /// The rows span what the rule generalises over: where in the query the pair sits, how
    /// many pairs the request carries, the value the member carries (inside the published
    /// range, outside it on either side, and no number at all), the spelling the client wrote
    /// the name in, and a request carrying no query or no page size at all.
    #[test]
    fn every_pair_binding_the_page_size_is_taken_off_the_request_line() {
        // (case, the target that arrived, the target the listing is handed)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("the only pair", "/versions?maxResults=1", Some("/versions")),
            (
                "a value below the published minimum",
                "/versions?maxResults=0",
                Some("/versions"),
            ),
            (
                "a value above the published maximum",
                "/versions?maxResults=101",
                Some("/versions"),
            ),
            (
                "a value that is no page size at all",
                "/versions?maxResults=all",
                Some("/versions"),
            ),
            (
                "the first of several pairs",
                "/versions?maxResults=1&workspace-id=g-0123456789",
                Some("/versions?workspace-id=g-0123456789"),
            ),
            (
                "the last of several pairs",
                "/versions?workspace-id=g-0123456789&nextToken=9.4&maxResults=2",
                Some("/versions?workspace-id=g-0123456789&nextToken=9.4"),
            ),
            (
                "the pair written twice",
                "/versions?maxResults=1&nextToken=9.4&maxResults=2",
                Some("/versions?nextToken=9.4"),
            ),
            (
                "the name written percent-encoded",
                "/versions?max%52esults=1",
                Some("/versions"),
            ),
            ("no page size at all", "/versions?nextToken=9.4", None),
            ("no query at all", "/versions", None),
        ];
        for (case, arrived, handed) in rows {
            let rebuilt = request_without_page_size(&request(arrived));
            let served = rebuilt.as_ref().map(|req| req.uri().to_string());
            assert_eq!(
                served.as_deref(),
                *handed,
                "case {case:?}: expected {handed:?} from {arrived:?}, got {served:?}"
            );
        }
    }
}
