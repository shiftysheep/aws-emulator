// SPDX-License-Identifier: CC0-1.0

//! WHICH SERVICE a request NAMES ITSELF for, read off the SigV4 credential scope it
//! presents — the one signal that says a request on this emulator's own endpoint is some
//! other service's and not this plane's.
//!
//! Every signed AWS SDK request carries a credential scope
//! (`<access key id>/<date>/<region>/<service>/aws4_request`), and its service field is the
//! endpoint the client built the request for. The emulator's front door reads that field
//! first when it resolves which service a request is for
//! (`emulator_server::resolve_route_key`), so it is also the statement this data plane has
//! to respect where its own addressing would otherwise read the request as one of its
//! stages': a client on the machine this emulator runs on reaches EVERY service at the one
//! endpoint, where no host names a service, so the only thing separating one service's
//! `/{first-segment}/…` call from another's is what the request says it is for.
//!
//! Two signing names are this endpoint's own and are therefore not "another service":
//! this service's control plane ([`crate::ROUTE_KEY`]) and the data plane's own
//! ([`super::EXECUTE_API_LABEL`]), which is what an `AWS_IAM` method's caller signs for.
//! A scope naming either, and a request carrying no credential at all — an unsigned invoke,
//! which is most of this plane's traffic — names no other service, so neither is withheld
//! from the addressings that read a bare path segment.
//!
//! A scope naming some OTHER service is only read where the request's HOST names no service
//! and its path carries no endpoint of this plane ([`super::resolve`], which asks this of the
//! path-style and stage-only addressings alone). On an address that names ONE api — the api's
//! own `execute-api` endpoint host, the reserved rewriting of that host, a VPC endpoint's own
//! DNS name, a custom domain name of the account — the request addressed THIS plane whatever
//! its credential says, and a mis-scoped credential there is a request this plane answers in
//! AWS's own words ([`super::sigv4_authentication`]) rather than one it declines to claim.

use aws_smithy_runtime_api::http::Request as RtRequest;
use smithy_server_runtime::http;

/// The signing name the credential scope of the request these `parts` came from names, in
/// the canonical form the front door compares keys in (trimmed, ASCII-lowercased).
///
/// Read through the framework's OWN readers of that field, the ones
/// `emulator_server::resolve_route_key` resolves a routing key with, rather than a second
/// reading written here — so this plane cannot disagree with the front door about which
/// service a request named. Both carriages are read, the `Authorization` header and a
/// presigned URL's `X-Amz-Credential` query parameter.
pub(super) fn of_parts(parts: &http::request::Parts) -> Option<String> {
    ::emulator_server::service_from_sigv4(&parts.headers)
        .or_else(|| ::emulator_server::service_from_sigv4_query(&parts.uri))
}

/// [`of_parts`] for the runtime-API request the serving seams are handed, whose headers are
/// not an `http::HeaderMap` the framework readers above can take.
///
/// It reads the same two carriages through this module's own reader of that field
/// ([`super::sigv4_credential_scope_service`]), normalised the way the framework normalises a
/// key, so both request shapes answer one scope with one value.
pub(super) fn of_request(req: &RtRequest) -> Option<String> {
    super::sigv4_credential_scope_service(req).map(|service| service.trim().to_ascii_lowercase())
}

/// Whether `scoped` — the signing name a request's credential scope named, as the two
/// readers above answer it — names a service OTHER than the two this endpoint answers for.
///
/// `None` (no credential at all) and either of this endpoint's own signing names are not
/// another service; every other name is.
pub(super) fn names_another_service(scoped: Option<&str>) -> bool {
    scoped.is_some_and(|service| {
        service != crate::ROUTE_KEY && service != super::EXECUTE_API_LABEL
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a credential scope naming a service other than this endpoint's two is another
    /// service's; no credential and either of its own are not.
    ///
    /// The rows span the classes a scope's service field falls in: absent, this service's
    /// control plane, this data plane's own signing name, and the signing names of other
    /// services whose modelled path space begins with a segment a stage could be named after
    /// (`dataexchange` serves `/v1/…`, `lambda` `/2015-03-31/…`, `logs` and `s3` their own).
    #[test]
    fn only_a_scope_naming_some_other_service_is_another_services() {
        let cases: &[(&str, Option<&str>, bool)] = &[
            ("no credential at all", None, false),
            ("this service's control plane", Some(crate::ROUTE_KEY), false),
            ("this data plane's own", Some(super::super::EXECUTE_API_LABEL), false),
            ("the data exchange endpoint", Some("dataexchange"), true),
            ("the lambda endpoint", Some("lambda"), true),
            ("the logs endpoint", Some("logs"), true),
            ("the s3 endpoint", Some("s3"), true),
        ];
        for (case, scoped, expected) in cases {
            let answered = names_another_service(*scoped);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected the scope {scoped:?} to name another service \
                 {expected}, got {answered}"
            );
        }
    }
}
