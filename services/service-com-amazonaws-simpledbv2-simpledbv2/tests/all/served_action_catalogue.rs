// SPDX-License-Identifier: CC0-1.0

//! The served-action catalogue of the Amazon SimpleDB 2009-04-15 wire, driven from the one
//! end where both of its readers meet.
//!
//! RULE: the actions that surface serves are ONE catalogue, so the set the dispatch answers
//! and the set the claim publishes are the same set — a root-path request that names no
//! service and states this API by nothing but an action it serves is claimed by this
//! surface AND answered by that action's own handler, and an action the catalogue does not
//! hold states no API of this endpoint's, so such a request is not claimed at all.
//!
//! Why it matters: the Signature Version 2 presentation this API publishes carries its
//! credential among the form fields, so one of its requests names no service in any tier
//! the framework resolves a routing key from. Whether such a request is claimed, and the
//! vocabulary its audit line names the action by, are decided by the published catalogue,
//! while what answers it is decided by the dispatch. Were those two sets spelled apart, an
//! action could be served on the endpoint's own host and unreachable — unclaimed, and
//! logged as an unknown action — for the client that dials this emulator.
//!
//! Every row drives the real wire path: the production `MultiServiceRouter` with request
//! authentication ON, a client-signed Signature Version 2 form posted to a loopback
//! authority, and the handlers — so what is asserted is what a SimpleDB client observes.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::SERVED_ACTIONS;

// The client-side signing of this API's scheme, the posting of its form, and the readings
// of its documents are the ones the suites beside this one already own: one copy of each,
// so no two suites can drift on what a client sends or on what an answer says.
use crate::sdb_signature_version_2_reached_endpoint::{posted_form, signed_fields, Answer};
use crate::simpledb_query_api::{authenticating_emulator, published_credentials, text_of};

/// The address a client pointed at this emulator dials: a loopback authority, which names
/// no service at all, so a request sent there states this API by its parameters alone.
const CLIENT_HOST: &str = "127.0.0.1:9297";

/// The hash a current client of this API names in its `SignatureMethod`.
const HMAC_SHA256: &str = "HmacSHA256";

/// One row: an action of the catalogue and the parameters that action needs, in an order
/// that leaves each row something to work on.
struct CatalogueCase<'a> {
    action: &'a str,
    parameters: Vec<(&'a str, &'a str)>,
}

/// `parameters` signed as a conforming client of this API signs them and posted to the
/// loopback authority — a request naming NO service and, deliberately, no `Version`, so
/// nothing but its `Action` states this API.
async fn signed_loopback_query(
    router: &MultiServiceRouter,
    parameters: &[(&str, &str)],
) -> Answer {
    let (key_id, secret) = published_credentials();
    let fields = signed_fields(CLIENT_HOST, HMAC_SHA256, &key_id, &secret, parameters);
    posted_form(router, CLIENT_HOST, &fields).await
}

/// Every action the catalogue publishes as served is claimed by its name alone and answered
/// by its own handler.
///
/// The rows ARE the catalogue (`SERVED_ACTIONS`, read off the dispatch table the handlers
/// are reached through), so an action the dispatch answers that the catalogue does not
/// publish — and an action published that nothing answers — cannot pass this suite.
#[tokio::test]
async fn every_action_of_the_catalogue_is_claimed_by_its_name_and_served_by_its_handler() {
    let router = authenticating_emulator();
    let domain = "catalogue-domain";

    let rows: Vec<CatalogueCase<'_>> = vec![
        CatalogueCase {
            action: "CreateDomain",
            parameters: vec![("DomainName", domain)],
        },
        CatalogueCase {
            action: "PutAttributes",
            parameters: vec![
                ("DomainName", domain),
                ("ItemName", "item-1"),
                ("Attribute.0.Name", "colour"),
                ("Attribute.0.Value", "blue"),
            ],
        },
        CatalogueCase {
            action: "GetAttributes",
            parameters: vec![("DomainName", domain), ("ItemName", "item-1")],
        },
        CatalogueCase {
            action: "DomainMetadata",
            parameters: vec![("DomainName", domain)],
        },
        CatalogueCase {
            action: "ListDomains",
            parameters: vec![],
        },
        CatalogueCase {
            action: "DeleteAttributes",
            parameters: vec![("DomainName", domain), ("ItemName", "item-1")],
        },
        CatalogueCase {
            action: "DeleteDomain",
            parameters: vec![("DomainName", domain)],
        },
    ];

    let exercised: Vec<&str> = rows.iter().map(|row| row.action).collect();
    let mut sorted = exercised.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted, SERVED_ACTIONS,
        "case the served catalogue: every action this surface serves needs a row here, \
         got {exercised:?}"
    );

    for row in rows {
        let mut parameters: Vec<(&str, &str)> = vec![("Action", row.action)];
        parameters.extend_from_slice(&row.parameters);
        let answer = signed_loopback_query(&router, &parameters).await;
        let (action, status, body) = (row.action, answer.status, &answer.body);
        assert_eq!(
            status, 200,
            "case {action}: a request stating this API by its action alone must be claimed \
             and served, got {status} with {body}"
        );
        assert!(
            body.contains(&format!("<{action}Response")),
            "case {action}: expected that action's own response envelope, got {body}"
        );
    }
}

/// The boundary of the same rule: an action the catalogue does not hold states no API of
/// this endpoint's, so a request carrying nothing but that action is not claimed by this
/// surface at all — never answered in its document, and never served.
#[tokio::test]
async fn an_action_outside_the_catalogue_is_not_claimed_by_this_surface() {
    let router = authenticating_emulator();

    for action in ["NotAnAction", "CreateDomains", "createdomain"] {
        let answer = signed_loopback_query(&router, &[("Action", action)]).await;
        let (status, body) = (answer.status, &answer.body);
        assert!(
            !body.contains("<Response><Errors><Error>"),
            "case {action}: this API states nothing about a request that states nothing of \
             it, got {status} with {body}"
        );
        assert!(
            !body.contains(&format!("<{action}Response")),
            "case {action}: no action outside the catalogue may be served, got {status} \
             with {body}"
        );
    }

    // And the wire still serves the catalogue's own actions for the same client: the
    // silence above is about the action named, not about this surface refusing the wire.
    let answer = signed_loopback_query(&router, &[("Action", "ListDomains")]).await;
    assert_eq!(
        answer.status, 200,
        "case the catalogue is still served: expected HTTP 200, got {} with {}",
        answer.status, answer.body
    );
    assert!(
        text_of(&answer.body, "RequestId").is_some_and(|id| !id.is_empty()),
        "case the catalogue is still served: every answer names the request it answers, \
         got {}",
        answer.body
    );
}
