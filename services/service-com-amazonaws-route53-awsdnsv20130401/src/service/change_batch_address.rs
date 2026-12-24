// SPDX-License-Identifier: CC0-1.0

//! A change batch is addressed by `(HostedZoneId, ChangeId)`, and the ZONE half of that
//! address is RESOLVED before the request's own shape is enforced on the other half.
//!
//! `GetHostedZoneChangeBatch` reads one batch out of ONE zone's change history, and its
//! modelled `@http` URI carries both halves of that address as path labels
//! (`GET /2013-04-01/hostedzone/{HostedZoneId}/changebatches/{ChangeId}`,
//! `smithy_query(query="operation",operation="GetHostedZoneChangeBatch")`). Route 53
//! answers such a request from the LOOKUP: it resolves the zone, then the batch that zone's
//! retained history holds under that change id, and reports what it could not find
//! (`NoSuchHostedZone` and `NoSuchChange`, each HTTP 404). The change id is the half of the
//! address it matches batches against, so a request naming a zone that does not exist is
//! told THAT — whatever the change id looks like — even though `ChangeId` is
//! `@length 0..32` (`smithy_query(query="shape",shape="ResourceId")`).
//!
//! This is the rule [`super::resource_address`] states, applied to the change batch's
//! address; the key-signing key's and the traffic policy version's are its siblings
//! ([`super::key_signing_key_address`], [`super::traffic_policy_version_address`]). This
//! seam answers exactly those requests, and only them:
//!
//! * every violation the request earns from the operation's own rules is about the
//!   `ChangeId` label ([`super::resource_address::only_these_paths_are_refused`]) — a
//!   request that ALSO breaks a rule about its zone id, or about anything else, is a request
//!   fault and keeps the refusal the walk states, because the zone id is the half of the
//!   address resolved FIRST;
//! * and the lookup answers the missing ZONE, read from this service's own store and worded
//!   by the one place this service words it ([`crate::state::no_such_hosted_zone`]), called
//!   rather than restated, so a request answered here and one answered by the handler cannot
//!   word the same missing zone differently.
//!
//! A request whose zone DOES exist is handed on untouched, and with it the `ChangeId`'s own
//! modelled bound: that request's own shape is the only thing left to answer it by.
//!
//! Nothing here writes: a request answered through this seam changes nothing a later caller
//! sees.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::Service;

use super::resource_address::{label_value, only_these_paths_are_refused, rendered, zone_is_absent};
use crate::ops::get_hosted_zone_change_batch::{
    GetHostedZoneChangeBatch, GetHostedZoneChangeBatchError, GetHostedZoneChangeBatchErrorModeled,
};
use crate::ops::types::shared_types::NoSuchHostedZone;
use crate::state::no_such_hosted_zone;

/// The member path the framework states a clause about the `ChangeId` label at: the member
/// name in lowerCamel (`aws_smithy_schema_server::constraints::path::member`).
const CHANGE_ID_MEMBER: &str = "changeId";

/// The label the modelled `@http` URI spells the ZONE half of a change batch's address with.
const HOSTED_ZONE_ID_LABEL: &str = "{HostedZoneId}";

/// The operation's input schema, which carries its modelled `@http` route and the positions
/// of the two labels in it.
fn input_schema() -> &'static Schema {
    crate::ops::types::GET_HOSTED_ZONE_CHANGE_BATCH_INPUT_SCHEMA
}

/// The refusal the ZONE half of the address earns when no zone of this store carries
/// `zone_label`, and `None` when one does — which leaves the request to the walk, and with it
/// the `ChangeId`'s own modelled bound.
fn missing_zone<Eng: Send + Sync + 'static>(
    engine: &Eng,
    zone_label: &str,
) -> Option<NoSuchHostedZone> {
    zone_is_absent(engine, zone_label).then(|| no_such_hosted_zone(zone_label))
}

/// The answer `req` gets from the ZONE half of the change batch's address instead of from the
/// constraint walk, or `None` when `req` is not one of those requests — which is every
/// request of every other operation, every change-batch read whose own shape the walk has
/// something to say about beyond the change id, and every one whose zone exists.
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    if !service_common::addresses_modeled_http_route(req, input_schema()) {
        return None;
    }
    let zone_label = label_value(req, input_schema(), HOSTED_ZONE_ID_LABEL)?;

    let wire = svc.definition().wire_protocol(req);
    let protocol = wire.protocol();
    if !only_these_paths_are_refused::<GetHostedZoneChangeBatch<Eng>>(
        protocol,
        req,
        &[CHANGE_ID_MEMBER],
    ) {
        return None;
    }
    rendered(
        protocol,
        GetHostedZoneChangeBatchError::from(GetHostedZoneChangeBatchErrorModeled::NoSuchHostedZone(
            missing_zone(engine, &zone_label)?,
        )),
    )
}

#[cfg(test)]
mod tests {
    //! The route match and the label reading, with the whole answer covered end to end by
    //! the crate's integration suite.

    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A request to `method` `uri` with no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// The ZONE half of a change batch's address is read off the position the modelled route
    /// declares it at, whichever spelling the request arrives in; a request to another route
    /// — the batch LISTING of the same zone included — matches the route not at all.
    #[test]
    fn the_zone_half_of_a_batchs_address_is_read_off_the_route() {
        // (case, the request's method, its URI, the zone it addresses)
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "the batch read",
                "GET",
                "/2013-04-01/hostedzone/Z1D633PJN98FT9/changebatches/C2682N5HXP0BZ4",
                Some("Z1D633PJN98FT9"),
            ),
            (
                "an over-long change id, which is still the same address",
                "GET",
                "/2013-04-01/hostedzone/Z1D633PJN98FT9/changebatches/CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                Some("Z1D633PJN98FT9"),
            ),
            (
                "an absolute request target, as an SDK sends it",
                "GET",
                "https://route53.amazonaws.com/2013-04-01/hostedzone/%2Fhostedzone%2FZ9/changebatches/C1",
                Some("/hostedzone/Z9"),
            ),
            (
                "the batch listing, which addresses no batch in its route",
                "GET",
                "/2013-04-01/hostedzone/Z1D633PJN98FT9/changebatches",
                None,
            ),
            (
                "another read of the same zone",
                "GET",
                "/2013-04-01/hostedzone/Z1D633PJN98FT9/dnssec",
                None,
            ),
        ];

        for (case, method, uri, expected) in rows {
            let req = request(method, uri);
            let read = service_common::addresses_modeled_http_route(&req, input_schema())
                .then(|| label_value(&req, input_schema(), HOSTED_ZONE_ID_LABEL))
                .flatten();
            assert_eq!(
                read.as_deref(),
                *expected,
                "case {case:?}: expected the zone {expected:?}, got {read:?}"
            );
        }
    }
}
