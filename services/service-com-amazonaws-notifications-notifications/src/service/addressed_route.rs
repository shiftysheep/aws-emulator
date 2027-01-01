// SPDX-License-Identifier: CC0-1.0

//! The stage of this endpoint's front door that decides WHICH resource a managed
//! notification event read addresses, and what it answers a request that addresses none.
//!
//! A REST front door resolves the route a request names and authorizes the resource its
//! path LABELS address before any member-level constraint of the operation is evaluated.
//! `GET /managed-notification-events/{arn}` carries ONE label, and that label is the whole
//! identity of the event being read — a managed notification configuration's category and
//! sub-category with the event's own id under them — so a label that is no such identifier
//! names no resource to authorize: the recorded wire answer for such a request is HTTP 401
//! with the bare `{"message":"Unauthorized"}` body, not the 400 the label's modelled
//! `@pattern` would state, which the request never reaches.
//!
//! The answer itself is not spelled here: it is the fleet's one statement of that verdict
//! ([`::service_common::front_door::UnauthorizedTarget`], the stage a service hands back
//! from its `override_operation` seam for a request it has no resource to authorize
//! against), so this endpoint cannot word it differently from any other. What is per
//! operation is only WHICH values decide it, which is what this module answers, and that is
//! read off the operation's own input schema — every member the model binds to the path —
//! rather than from a list of member names written here.
//!
//! WHICH routes are served behind this stage is per route, by what the recordings cover:
//! the managed notification event read above. Every other route of this service keeps the
//! modelled constraint refusal for a label outside its form — a configuration, event-rule
//! or channel ARN that is no ARN at all is answered the 400 naming the pattern, which is
//! what those routes are observed to answer — so this is the answer for the route whose
//! recorded answer it is and not a rule read onto the rest of the surface.
//!
//! Deciding it in front of the routing table is what makes it a front-DOOR rule rather than
//! a per-handler one: the request reaches neither the authorization gate, nor the walk that
//! validates its input, nor any handler — exactly where the recorded answer places it.

use ::service_common::front_door::violations_by_binding;
use ::smithy_server_runtime::{Operation, Service};
use aws_smithy_runtime_api::http::Request as WireRequest;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::path;

/// Whether `violation_path` names a member `input_schema` binds to the request's PATH.
///
/// Read off the member's own `@httpLabel` trait, so the model decides which values the
/// route is addressed by. A nested path is placed by its FIRST segment, as every other
/// reader of a violation path does; a label is a scalar, so for one the whole path is that
/// segment.
fn binds_to_path_label(input_schema: &Schema, violation_path: &str) -> bool {
    let member_name = violation_path.split('.').next().unwrap_or_default();
    input_schema.members().iter().any(|member| {
        member
            .member_name()
            .is_some_and(|name| path::member(name) == member_name)
            && member.http_label().is_some()
    })
}

/// Whether `req` addresses no resource the route of `O` could authorize: a label of its
/// path is no identifier of the resource it names.
///
/// The question is asked of the MODEL — the violations are the shared collecting walk's
/// over `O`'s own input schema, and which of them is a path label is read off that schema
/// too ([`binds_to_path_label`]) — so what counts as an identifier is the form the model
/// declares for the label and not a form this file spells out. Only a value the request
/// carries OUTSIDE its body can be a path label, which is the half this reads.
///
/// The protocol is read, used and dropped inside this one function, so nothing borrowed
/// from the service definition outlives the decision.
pub fn addresses_nothing<O: Operation>(svc: &dyn Service, req: &WireRequest) -> bool {
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    let (_body, uri) = violations_by_binding::<O>(protocol, req);
    uri.iter()
        .any(|(violation, _)| binds_to_path_label(O::INPUT_SCHEMA, &violation.path))
}
