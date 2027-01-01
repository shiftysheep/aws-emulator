// SPDX-License-Identifier: CC0-1.0

//! How this service judges the keys a tag REMOVAL names, and how it reports one the model's
//! tag-key shape or its tag-key list does not admit.
//!
//! The centralized request walk reports a constraint an element of a collection broke at the
//! ELEMENT (`tagKeys.<position>.member`), with the one bound that element failed, and a
//! constraint the COLLECTION itself broke with the only rendering it has for a collection —
//! the size it measured. The resource-tagging layer in front of this service reports both at
//! the collection, naming it as THAT layer names it ([`REMOVED_TAG_KEYS_MEMBER`] — a member no
//! model declares, because the layer is not the model's), quoting the values that broke the
//! constraint, and nesting the key shape's WHOLE declared set of requirements where it is a
//! key that broke one. The class it answers under is `BadRequestException`, the 400 the
//! tagging operations model.
//!
//! WHY it is judged ahead of the walk: a clause states the values the request carried, and the
//! walk's violations do not carry them — a collection's own `@length` is reported with its
//! size alone. The keys arrive in the query string (`@httpQuery tagKeys`), so this layer reads
//! them from the request and hands them to the framework's OWN constraint walk, which keeps
//! every bound the model's: nothing about `TagKeys`, `TagKey` or their bounds is written down
//! here.
//!
//! Every sentence is the shared one each service answering this report states
//! (`::service_common::validation_message`, `::service_common::validation`), so this service's
//! report cannot drift from another's, nor from the model.
//!
//! Only the keys of a removal are judged here. Any other value outside a modelled constraint
//! keeps the refusal `crate::service`'s seam words that whole class with
//! ([`crate::state::INVALID_REQUEST_BODY_MESSAGE`]).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{validate, Violation};
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::validation_message as wording;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Refused, Service};

/// The member the resource-tagging layer names the keys a removal names at.
pub const REMOVED_TAG_KEYS_MEMBER: &str = "removedTagKeys";

/// The member of the request the walk reports those keys at: `UntagResource`'s own
/// `TagKeys`, as a violation path spells a member (lowerCamel).
const TAG_KEYS_MEMBER: &str = "tagKeys";

/// The one operation of this service whose request names keys for removal, as the routing key
/// a request for it resolves to.
const UNTAG_RESOURCE: &str = "UntagResource";

/// The generated input the keys are judged through: the shape whose members carry the
/// model's bounds on the list and on its keys, and the one the framework's walk is run over.
const INPUT_SCHEMA: &Schema = crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA;

/// The query parameter the model binds the keys of a removal to, read off that generated
/// input schema rather than spelled here.
///
/// `UntagResource`'s `TagKeys` is the only query-bound member of that shape
/// (`super::missing_query_parameter::tests::the_parameters_of_the_route_come_off_the_model`
/// pins it), so the one `@httpQuery` name the schema carries is that member's.
fn tag_keys_query() -> Option<&'static str> {
    INPUT_SCHEMA
        .members()
        .iter()
        .find_map(|member| member.http_query().map(|query| query.value()))
}

/// The keys `req` names for removal, in the order it names them, as the codec that
/// deserializes a query-bound list reads them: one value per occurrence of the parameter,
/// names and values decoded, through the shared reader of a query-bound member
/// (`::service_common::bound_query_parameters`) rather than a reading of the query of its own.
fn removed_keys(req: &RtRequest) -> Vec<String> {
    let Some(parameter) = tag_keys_query() else {
        return Vec::new();
    };
    ::service_common::bound_query_parameters(req.uri().split('?').nth(1).unwrap_or(""), parameter)
}

/// The report for the keys `keys` a removal names, or `None` when the model admits every one
/// of them and their number.
///
/// The bounds are the model's, applied by the framework's own constraint walk over the
/// generated input shape. Which values the clause quotes follows WHAT broke the constraint:
/// the collection's own size is broken by the collection, so the whole list is quoted, while a
/// key's own bound is broken by that key, so the offending keys are. The collection's size is
/// judged first, as the walk judges it, and one offending collection is ONE validation error
/// however many of its keys or of their bounds it broke.
fn report(keys: &[String]) -> Option<String> {
    let judged = crate::ops::types::UntagResourceInput {
        tag_keys: keys.to_vec(),
        ..Default::default()
    };
    let violations: Vec<Violation> = validate(&judged, INPUT_SCHEMA)
        .into_iter()
        .filter(|violation| {
            violation.path == TAG_KEYS_MEMBER
                || ::service_common::validation::list_of_element(&violation.path)
                    == Some(TAG_KEYS_MEMBER)
        })
        .collect();
    let clause = match violations.iter().find(|violation| violation.path == TAG_KEYS_MEMBER) {
        Some(collection) => wording::collection_clause(
            REMOVED_TAG_KEYS_MEMBER,
            // The value the member HELD, which no violation carries: restored from the
            // judged input by the shared reader, under the bounds that reader publishes.
            ::service_common::validation::submitted_lists(&judged, INPUT_SCHEMA)
                .get(TAG_KEYS_MEMBER)
                .map(String::as_str),
            &wording::requirement(collection.kind.clone()),
        ),
        None => {
            let offending: Vec<&str> = violations
                .iter()
                .map(|violation| violation.value.as_deref().unwrap_or_default())
                .collect();
            if offending.is_empty() {
                return None;
            }
            let requirements: Vec<String> =
                wording::element_constraint_set(&[INPUT_SCHEMA], TAG_KEYS_MEMBER)?
                    .into_iter()
                    .map(wording::requirement)
                    .collect();
            wording::collection_clause(
                REMOVED_TAG_KEYS_MEMBER,
                Some(&::service_common::validation::rendered_list(&offending)),
                &wording::element_set_requirement(&requirements),
            )
        }
    };
    wording::envelope_over(&[clause])
}

/// This service's refusal of `req`, when the keys it names for removal are ones the model does
/// not admit; `None` for every other request, which is served.
///
/// The envelope and the status come from the framework's refusal renderer, so this refusal is
/// rendered exactly as the ones `Service::override_refusal` words. The violation list is empty
/// because the boundary walk refused nothing — the request is refused ahead of it — and the
/// code and the report, which the renderer states instead, are the tagging layer's.
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let definition = svc.definition();
    if definition.protocol().routing_key(req).ok()? != UNTAG_RESOURCE {
        return None;
    }
    let message = report(&removed_keys(req))?;
    Some(definition.refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: ::service_common::tagging_refusal::TAG_BAD_REQUEST_ERROR_CODE.to_string(),
            message,
        }),
        req,
    ))
}

/// Serves a request through the service's envelope — so the framework still owns the whole
/// deserialize → validate → handle → serialize sequence — unless it names keys for removal the
/// model does not admit, in which case it is refused on those keys before the operation it
/// names runs.
pub struct RemovedTagKeysOperation {
    /// The wrapper this one delegates to, held in a field because
    /// [`ErasedOperation::run`] borrows the operation it runs for the whole call.
    envelope: super::enforced_bounds::EnforcedBoundsOperation,
}

impl RemovedTagKeysOperation {
    /// The wrapper, built once by the wrapper that delegates to it.
    pub fn new() -> Self {
        Self {
            envelope: super::enforced_bounds::EnforcedBoundsOperation::new(),
        }
    }
}

impl Default for RemovedTagKeysOperation {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for RemovedTagKeysOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The refusal goes through the envelope's own rewrite too, so it names its
            // exception in `code` exactly as every other failure of this service does.
            match refusal(svc, req) {
                Some(refused) => super::error_code::with_error_code(refused),
                None => self.envelope.run(svc, req, ctx).await,
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", which is the
        // operation the envelope this wrapper delegates to serves, so its model-declared
        // schemes decide and this wrapper cannot weaken them.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A removal whose query string is `query`, written on the wire as an SDK writes this
    /// operation: the ARN percent-encoded into the path label, the keys as repeated
    /// occurrences of the parameter the model binds them to.
    fn request(query: &str) -> RtRequest {
        let mut req = RtRequest::new(::aws_smithy_types::body::SdkBody::empty());
        req.set_method("DELETE").expect("a valid method");
        req.set_uri(format!(
            "/tags/arn%3Aaws%3Ainternetmonitor%3Aus-east-1%3A000000000000%3Amonitor%2Fprobe?{query}"
        ))
        .expect("a valid uri");
        req
    }

    /// `keys` as a report quotes them.
    fn quoted(keys: &[&str]) -> String {
        ::service_common::validation::rendered_list(keys)
    }

    /// The report for the keys `keys`.
    fn reported(keys: &[&str]) -> Option<String> {
        let named: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
        report(&named)
    }

    /// RULE: a key outside the bounds the model's `TagKey` shape publishes is reported at the
    /// member the tagging layer names, quoting the keys that broke a bound and nesting both
    /// of that shape's bounds — however many keys of one request broke one.
    ///
    /// The rows span what the rule generalises over: which bound a key missed (the 128
    /// characters `TagKey` admits at most, the 1 it needs at least), how many keys of one
    /// request broke one, and whether admitted keys travel beside them.
    #[test]
    fn a_key_outside_the_published_bounds_is_reported_at_the_removal_member() {
        let too_long = "k".repeat(129);
        let far_too_long = "x".repeat(400);
        // A value longer than the framework echoes whole is reported already elided, since a
        // caller controls its length and the clause quotes what the walk reported.
        let elided = format!("{}... [400 bytes]", "x".repeat(256));
        // (case, the keys the removal names, the keys the report quotes)
        for (case, keys, quotes) in [
            (
                "one key past the maximum",
                vec![too_long.as_str()],
                vec![too_long.as_str()],
            ),
            (
                "a key far past the maximum",
                vec![far_too_long.as_str()],
                vec![elided.as_str()],
            ),
            ("an empty key, below the minimum", vec![""], vec![""]),
            (
                "two offending keys in one request",
                vec![too_long.as_str(), ""],
                vec![too_long.as_str(), ""],
            ),
            (
                "an offending key beside admitted ones",
                vec!["Env", too_long.as_str(), "Team"],
                vec![too_long.as_str()],
            ),
        ] {
            let report = reported(&keys)
                .unwrap_or_else(|| panic!("case {case:?}: expected the removal's own report"));
            assert_eq!(
                report,
                format!(
                    "1 validation error detected: Value '{}' at 'removedTagKeys' failed to \
                     satisfy constraint: Member must satisfy constraint: [Member must have \
                     length less than or equal to 128, Member must have length greater than or \
                     equal to 1]",
                    quoted(&quotes)
                ),
                "case {case:?}: got {report:?}"
            );
        }
    }

    /// RULE: more keys than the model's `TagKeys` list admits is the COLLECTION's own bound,
    /// so the clause quotes the whole list the request named and states that one bound — and
    /// the collection is judged before its keys, so a request that breaks both is reported on
    /// its size.
    #[test]
    fn more_keys_than_the_list_admits_quotes_the_whole_list() {
        let many: Vec<String> = (0..201).map(|index| format!("key-{index:04}")).collect();
        let named: Vec<&str> = many.iter().map(String::as_str).collect();
        let report = reported(&named).expect("201 keys is past the published maximum");
        assert_eq!(
            report,
            format!(
                "1 validation error detected: Value '{}' at 'removedTagKeys' failed to satisfy \
                 constraint: Member must have length less than or equal to 200",
                quoted(&named)
            ),
            "got {report:?}"
        );

        // The last count the list's own bound admits is no report at all, so the bound is the
        // model's and not one off it.
        assert_eq!(
            reported(&named[..200]),
            None,
            "200 keys is inside the published maximum"
        );

        // A request that breaks the size bound AND carries an inadmissible key is reported on
        // its size: the collection is judged first.
        let mut both = named[..200].to_vec();
        both.push("");
        let report = reported(&both).expect("201 keys is past the published maximum");
        assert!(
            report.ends_with("Member must have length less than or equal to 200"),
            "expected the collection's own bound, got {report:?}"
        );
    }

    /// RULE: keys the model admits are no report at all, whichever characters they carry and
    /// however many of them one request names inside the published bound.
    #[test]
    fn keys_the_model_admits_are_no_report() {
        for (case, keys) in [
            ("one key", vec!["Env"]),
            ("several keys", vec!["Env", "Team", "Owner"]),
            (
                "a key at the published maximum length",
                vec![&"k".repeat(128) as &str],
            ),
            ("one character", vec!["x"]),
            (
                "keys whose characters need escaping in a query string",
                vec!["project/sub:1", "owner@example.com", "two words"],
            ),
            ("no keys at all", vec![]),
        ] {
            let report = reported(&keys);
            assert_eq!(
                report, None,
                "case {case:?}: expected no report, got {report:?}"
            );
        }
    }

    /// RULE: the keys judged are the ones the request names under the parameter the MODEL
    /// binds them to, one per occurrence and percent-escapes resolved — and a request naming
    /// another parameter names no key at all.
    #[test]
    fn the_keys_come_off_the_query_the_model_binds_them_to() {
        assert_eq!(
            tag_keys_query(),
            Some("tagKeys"),
            "expected the modelled query binding of the removal's keys"
        );
        for (case, query, expected) in [
            ("one key", "tagKeys=Env", vec!["Env"]),
            ("two keys", "tagKeys=Env&tagKeys=Team", vec!["Env", "Team"]),
            (
                "a key beside another parameter",
                "other=1&tagKeys=Env",
                vec!["Env"],
            ),
            (
                "escaped characters",
                "tagKeys=project%2Fsub%3A1&tagKeys=two%20words&tagKeys=owner%40example.com",
                vec!["project/sub:1", "two words", "owner@example.com"],
            ),
            ("an empty value", "tagKeys=", vec![""]),
            ("no query at all", "", vec![]),
            ("another parameter alone", "tags=Env", vec![]),
            (
                "the parameter named in another case",
                "TagKeys=Env",
                vec![],
            ),
        ] {
            let actual = removed_keys(&request(query));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
