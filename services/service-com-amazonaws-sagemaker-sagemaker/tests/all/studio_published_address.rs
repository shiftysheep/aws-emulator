// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for WHERE the Studio addresses this service publishes point.
//!
//! `DescribeSpace$Url` "returns the URL of the space" and `DescribeDomain$Url` the URL of the
//! domain: both exist for a caller to FOLLOW, so each has to name an address that caller can
//! reach. This emulator serves one front door, so a published address is that front door's
//! authority plus the resource's own landing path — and the authority is the one the request
//! being ANSWERED reached this process at, not the one the request that CREATED the resource
//! happened to arrive on. A client that dials one of this process's front doors (a port, a
//! forwarding front end) and is handed another cannot follow the address it was given.
//!
//! What opens such an address is a browser, which resolves the host and presents it in the TLS
//! `server_name` extension, so the loopback interface is published under the NAME RFC 6761
//! reserves for it rather than as an address literal: the same socket, by the spelling every
//! resolver answers and this process's certificate names, with the port it was reached at.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, via the `Emulator`
//! harness `inference_deployment_lifecycle` owns, and states where it dialled the way a real
//! caller does: in `Host`, or in the fields a forwarding front end writes.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state;

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::studio_user_profiles::{minimal_domain_with_auth, wait_for_domain_in_service};

/// The Region every case below signs for.
const REGION: &str = "us-east-1";

/// The space every case reads, inside `SpaceName`'s modelled pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`.
const SPACE: &str = "team-space";

/// One row of the published-address table: what the reading request states about the address
/// it dialled this emulator at, and the `host[:port]` every address answered to it must
/// therefore carry.
struct Row {
    case: &'static str,
    /// The headers the request carries, as a caller that reached that address writes them.
    stated: &'static [(&'static str, &'static str)],
    /// The authority every published address must be rooted at, or `None` for the base this
    /// process reports for itself.
    authority: Option<&'static str>,
}

/// The authority of the base this emulator reports for itself when it is served on no socket,
/// which is what a request that says nothing about where it dialled is answered from
/// (`smithy_server_runtime::UNSERVED_URL_BASE`).
fn served_authority() -> String {
    smithy_server_runtime::UNSERVED_URL_BASE
        .trim_start_matches("https://")
        .to_string()
}

/// RULE: every address this service publishes for a caller to follow is composed from the
/// address this emulator is reached on FOR THE REQUEST BEING ANSWERED — the endpoint of its
/// own that request addressed, else the front-door port a forwarding client dialled it at,
/// else the base this process reports for itself — plus the resource's own landing path. The
/// authority is never a value frozen when the resource was created, and never a host of AWS's.
#[tokio::test]
async fn every_published_studio_address_is_rooted_at_the_endpoint_this_request_reached() {
    let emulator = Emulator::new();

    // The domain and the space are created by a request that states NOTHING about where it
    // dialled: whatever authority the creates resolved, every read below must answer with its
    // OWN caller's.
    let (status, created) = emulator
        .call_in(REGION, "CreateDomain", &minimal_domain_with_auth("published", "IAM"))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateDomain, got {status} {created}"
    );
    let domain_id = str_field(&created, "DomainId");
    // A domain admits members only once its own provisioning has settled, which is the
    // clock's: wait for the CONDITION rather than for a span.
    wait_for_domain_in_service(&emulator, REGION, &domain_id).await;
    let (status, space) = emulator
        .call_in(
            REGION,
            "CreateSpace",
            &json!({ "DomainId": domain_id, "SpaceName": SPACE }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateSpace, got {status} {space}"
    );

    let served = served_authority();
    // The rows differ along what the reading caller states about the address it reached: a
    // caller that states nothing, one configured with an endpoint of this emulator's (an IP
    // literal with a port, and that interface by its name), a request re-addressed by a
    // forwarding front end (the host and the port stated separately), and a caller that
    // resolves one of AWS's own endpoint hosts (with a front-door port of this emulator's,
    // and with none at all).
    let rows = [
        Row {
            case: "a caller that states nothing about where it dialled",
            stated: &[],
            authority: None,
        },
        Row {
            case: "a caller configured with a loopback endpoint and a port",
            stated: &[("host", "127.0.0.1:34569")],
            // The address literal names the loopback interface, which is published under the
            // name reserved for it, carrying the port that socket was reached at.
            authority: Some("localhost:34569"),
        },
        Row {
            case: "a caller that named the loopback interface",
            stated: &[("host", "localhost:8443")],
            authority: Some("localhost:8443"),
        },
        Row {
            case: "a caller that named the loopback interface in IPv6",
            stated: &[("host", "[::1]:9443")],
            authority: Some("localhost:9443"),
        },
        Row {
            case: "a request a front end re-addressed, stating the host and the port apart",
            stated: &[
                ("host", "127.0.0.1:9297"),
                ("x-forwarded-host", "127.0.0.1"),
                ("x-forwarded-port", "4443"),
            ],
            authority: Some("localhost:4443"),
        },
        Row {
            // A host of AWS's own is never published back: a client that resolves it
            // elsewhere leaves the emulated environment. (A deployment SERVED on a socket
            // spells the front-door port such a caller dialled with its own host; this
            // in-process emulator is served on none, so the base it reports for itself
            // stands.)
            case: "a caller resolving an endpoint host of AWS's at a front-door port",
            stated: &[("host", "api.sagemaker.us-east-1.amazonaws.com:34570")],
            authority: None,
        },
        Row {
            case: "a caller resolving an endpoint host of AWS's at its own port",
            stated: &[("host", "api.sagemaker.us-east-1.amazonaws.com")],
            authority: None,
        },
    ];

    let domain_path = state::studio_domain_path(&domain_id);
    // A space is reached through its domain, so its address is the domain's own with the
    // space named in the query (`state::studio_space_url`).
    let space_path = format!("{domain_path}?spaceName={SPACE}");
    for row in &rows {
        let case = row.case;
        let authority = row.authority.map_or_else(|| served.clone(), str::to_string);

        // One pair per address this service publishes: the domain's own `Url` through both
        // readers that report it, and the space's own under it.
        let reads: [(&str, Value, &str, &str); 3] = [
            (
                "DescribeDomain",
                json!({ "DomainId": domain_id }),
                "/Url",
                domain_path.as_str(),
            ),
            (
                "ListDomains",
                json!({}),
                "/Domains/0/Url",
                domain_path.as_str(),
            ),
            (
                "DescribeSpace",
                json!({ "DomainId": domain_id, "SpaceName": SPACE }),
                "/Url",
                space_path.as_str(),
            ),
        ];
        for (operation, request, pointer, path) in reads {
            let (status, read) = emulator
                .call_with_headers(REGION, operation, &request, row.stated)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from {operation}, got {status} {read}"
            );
            let reported = read.pointer(pointer).and_then(Value::as_str);
            let expected = format!("https://{authority}{path}");
            assert_eq!(
                reported,
                Some(expected.as_str()),
                "case {case:?}: {operation}{pointer} must name the address this request \
                 reached ({expected}), got {read}"
            );
            let reported = reported.expect("the address was just compared");
            assert!(
                !reported.contains("amazonaws.com") && !reported.contains("sagemaker.aws"),
                "case {case:?}: {operation}{pointer} must name no host AWS serves, got \
                 {reported:?}"
            );
            // `String1024`'s modelled length, which both members target.
            assert!(
                reported.len() <= 1024,
                "case {case:?}: {operation}{pointer} must stay inside len 0..1024, got {} \
                 bytes in {reported:?}",
                reported.len()
            );
        }
    }
}
