// SPDX-License-Identifier: CC0-1.0

//! The rule every one of this service's ADDRESS seams implements: a resource's address is
//! RESOLVED before the request's own shape is enforced on the parts of that address.
//!
//! Several operations of this API address a resource by a composite key carried in
//! the request's `@http` URI — a key-signing key by `(HostedZoneId, Name)`, a
//! traffic policy version by `(Id, Version)`, a change batch by `(HostedZoneId, ChangeId)`
//! — and Route 53 answers such a request from the LOOKUP: it resolves the address and
//! reports what it could not find
//! (`NoSuchKeySigningKey`, `NoSuchTrafficPolicy`, `NoSuchHostedZone`, each HTTP 404). The
//! parts of the
//! address are the values the lookup matches against, so a part no stored resource
//! could carry is answered by that lookup rather than refused as a fault of the
//! request's shape — even where the model bounds it (`SigningKeyName` is
//! `@length 3..128`, `TrafficPolicyVersion` is `@range 1..1000`, `ResourceId` is
//! `@length 0..32`).
//!
//! The framework's constraint walk runs BEFORE the handler, so such a request would
//! otherwise never reach the lookup at all and the caller would be told its request
//! was malformed (HTTP 400, `InvalidInput`) where AWS tells it which half of the
//! address does not exist (HTTP 404). A client's not-found branch — treat as already
//! deleted, stop retrying, create on missing — never runs on the 400, so idempotent
//! delete and create-on-missing logic breaks on it.
//!
//! This module holds the readings every seam needs, so the rule is implemented
//! once: which values the request carries at the labels of a modelled route
//! ([`label_value`]), whether the walk's verdict is ABOUT the address and nothing
//! else ([`only_these_paths_are_refused`]), whether the HOSTED ZONE half of an address
//! resolves ([`zone_is_absent`]), and how a modelled error of one
//! operation is rendered in this service's envelope ([`rendered`]). What each seam
//! supplies is its own: the operations it covers, the paths of the address's parts,
//! the store read that resolves them, and the modelled error channel the answer
//! travels in.
//!
//! Nothing here writes: a request answered through any of those seams changes nothing a
//! later caller sees.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{Operation, OperationError, ServerHttpProtocol};

/// The position of `label` among the segments of a modelled `@http` URI `pattern`.
fn label_position(pattern: &str, label: &str) -> Option<usize> {
    pattern
        .split('?')
        .next()
        .unwrap_or(pattern)
        .trim_matches('/')
        .split('/')
        .position(|segment| segment == label)
}

/// The value `req` carries at the `label` of `schema`'s modelled route, decoded as the
/// codec that reads the request decodes a path label.
pub fn label_value(req: &RtRequest, schema: &Schema, label: &str) -> Option<String> {
    let position = label_position(schema.http()?.uri(), label)?;
    let segment = service_common::nth_path_segment(service_common::uri_path(req.uri()), position)?;
    Some(service_common::percent_decode_path_label(segment))
}

/// Whether every violation `req` earns from `Op`'s own rules is about one of `paths` —
/// so the request's own shape is sound everywhere the address lookup comes before.
///
/// `false` for a request that earns no violation at all: that one is served by the
/// handler, which resolves the same address itself.
///
/// The violations are asked of the framework's own machinery
/// ([`service_common::validation::refusing_violations`]), so a seam reading this
/// cannot find a different set from the walk that would otherwise follow it.
pub fn only_these_paths_are_refused<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    paths: &[&str],
) -> bool {
    let violations = service_common::validation::refusing_violations::<Op>(protocol, req);
    !violations.is_empty()
        && violations
            .iter()
            .all(|violation| paths.contains(&violation.path.as_str()))
}

/// Whether NO zone of this service's store carries `zone_label` — the ZONE half of every
/// composite address of this API that names one, so the read is here beside the other
/// readings the seams share and each seam supplies only its own modelled refusal.
///
/// `false` when this engine carries no store of this service at all, which leaves the request
/// to the walk rather than answering it from a store that was never there.
///
/// A pure read: nothing here writes to the store.
pub fn zone_is_absent<Eng: Send + Sync + 'static>(engine: &Eng, zone_label: &str) -> bool {
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let store = state.lock();
    !store
        .zones
        .contains_key(crate::state::normalize_zone_id(zone_label))
}

/// `error` rendered in this service's envelope, under the status and wire error code
/// the modelled error itself carries.
pub fn rendered<E: OperationError>(
    protocol: &dyn ServerHttpProtocol,
    error: E,
) -> Option<RtResponse> {
    let (status, code) = (error.http_status(), error.shape_name());
    match protocol.serialize_error(error.as_serializable(), error.variant_schema(), code, status) {
        Ok(response) => Some(response),
        Err(unserializable) => {
            report_unserializable(&unserializable);
            None
        }
    }
}

/// Report a refusal that would not serialize, which leaves the request to the framework
/// and with it the very divergence these seams remove — so it is logged rather than
/// passed over silently.
///
/// Taken as a `Display` rather than by the error's own type, so the report is written
/// once however many operations' error channels reach it.
fn report_unserializable(error: &dyn ::std::fmt::Display) {
    ::tracing::warn!(
        %error,
        "an address lookup's refusal would not serialize; it falls back to the framework's \
         own envelope"
    );
}

#[cfg(test)]
mod tests {
    //! The label reading, with the whole answer covered end to end by the crate's
    //! integration suite.

    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A request to `method` `uri` with no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// Each label of a modelled route is read off the position that route declares it
    /// at, whichever spelling the request arrives in, and a label the route does not
    /// declare reads nothing.
    #[test]
    fn a_label_is_read_off_the_position_its_route_declares() {
        let schema = crate::ops::types::UPDATE_TRAFFIC_POLICY_COMMENT_INPUT_SCHEMA;
        // (case, the request's URI, the label, the value it carries)
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "the id label",
                "/2013-04-01/trafficpolicy/abc-123/7",
                "{Id}",
                Some("abc-123"),
            ),
            (
                "the version label",
                "/2013-04-01/trafficpolicy/abc-123/7",
                "{Version}",
                Some("7"),
            ),
            (
                "an absolute request target, as an SDK sends it",
                "https://route53.amazonaws.com/2013-04-01/trafficpolicy/abc%20123/7",
                "{Id}",
                Some("abc 123"),
            ),
            (
                "a label the route does not declare",
                "/2013-04-01/trafficpolicy/abc-123/7",
                "{HostedZoneId}",
                None,
            ),
        ];
        for (case, uri, label, expected) in rows {
            let read = label_value(&request("POST", uri), schema, label);
            assert_eq!(
                read.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
