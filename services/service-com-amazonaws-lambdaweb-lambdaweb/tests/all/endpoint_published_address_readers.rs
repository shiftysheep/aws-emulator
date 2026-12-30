// SPDX-License-Identifier: CC0-1.0

//! The NAME EVERY reader of a web function endpoint publishes, and that a client that
//! resolves it reaches THAT endpoint.
//!
//! RULE: `domainName` is "the domain name assigned to the endpoint" (source:
//! `smithy_query(query="shape", shape="DomainName,FunctionEndpointSummary")`), and the name a
//! service publishes for a resource it serves on a listener of its own is a name A CLIENT
//! RESOLVES AND DIALS — so every operation of this service that reports an endpoint reports
//! the one name this emulator publishes that endpoint under, and a client that reads it off
//! ANY of them, resolves it to the interface this emulator's listeners bind and dials the
//! endpoint's own address under that name is served that endpoint's own decision. A name is
//! per-endpoint, so two endpoints of one function never publish one name and each applies its
//! OWN endpoint's `authType`.
//!
//! The suites beside this one drive the name a CREATE and `GetWebFunctionEndpoint`
//! publish (`endpoint_data_plane`); the rows here span every reader of a stored endpoint —
//! the two creates, the read, the update, the listing and the per-Region entry — crossed
//! with the `authType` values, because the name is published by each of them for either.

use serde_json::{json, Value};

use service_com_amazonaws_lambdaweb_lambdaweb::state::is_a_published_endpoint_domain;

use super::endpoint_data_plane::{
    body_on_the_wire, dial_request, dialable_authority, forbidden_page, header_on_the_wire,
    status_on_the_wire, REQUEST_ID_HEADER,
};
use super::web_function_endpoint::{
    create_endpoint, function_with_a_revision, get_endpoint, list_endpoints, member,
    poll_until_active, update_endpoint,
};
use super::web_function_lifecycle::Emulator;

/// The Region every endpoint here is created in — the home Region its sibling suites use,
/// which is also the key of its single regional entry.
const REGION: &str = "us-east-1";

/// A SigV4 `Authorization` header, as a signed client sends one.
const SIGNED: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/lambda/\
                      aws4_request, SignedHeaders=host, Signature=deadbeef";

/// One row: an endpoint of the function, by the `authType` it applies at its address.
struct EndpointRow {
    case: &'static str,
    endpoint_name: &'static str,
    auth_type: &'static str,
    /// Whether that `authType` refuses a request presenting no SigV4 credential: `IamAuth`
    /// means "requests ... must be signed with Signature Version 4", `ApplicationManaged`
    /// that "your application handles authorization", so it refuses nothing of its own.
    refuses_unsigned: bool,
}

/// The `domainName` of `endpoint_name` in a `ListWebFunctionEndpoints` page.
fn listed_domain_name(listed: &Value, endpoint_name: &str) -> String {
    listed
        .get("endpoints")
        .and_then(Value::as_array)
        .and_then(|endpoints| {
            endpoints
                .iter()
                .find(|endpoint| member(endpoint, "endpointName") == json!(endpoint_name))
                .map(|endpoint| member(endpoint, "domainName"))
        })
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `domainName` the regional entry for `REGION` of an endpoint object reports.
fn regional_domain_name(endpoint: &Value) -> String {
    endpoint
        .get("regionalEndpoints")
        .and_then(Value::as_object)
        .and_then(|regions| regions.get(REGION))
        .map(|entry| member(entry, "domainName"))
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: every operation that reports an endpoint publishes the ONE name this emulator
/// publishes that endpoint under, and a client that reads the name off any of them, resolves
/// it and dials the endpoint's own address under it is served that endpoint's own decision —
/// the `403 Forbidden` page naming the response it is where the endpoint's `authType` admits
/// no unsigned request, and the same answer a signed request gets where it refuses nothing of
/// its own. Two endpoints of one function publish two names, each applying its own
/// `authType`.
#[tokio::test]
async fn every_endpoint_reader_publishes_the_address_its_endpoint_is_answered_at() {
    let emulator = Emulator::new();
    let function_name = "published-by-every-reader";
    let revision_id = function_with_a_revision(&emulator, function_name).await;

    let rows = [
        EndpointRow {
            case: "an IamAuth endpoint",
            endpoint_name: "signed-ep",
            auth_type: "IamAuth",
            refuses_unsigned: true,
        },
        EndpointRow {
            case: "an ApplicationManaged endpoint",
            endpoint_name: "open-ep",
            auth_type: "ApplicationManaged",
            refuses_unsigned: false,
        },
    ];

    // The address each row's endpoint was published under, as every reader of it reported it,
    // with the address that name stands for beside it.
    let mut published: Vec<(&str, bool, String, String)> = Vec::new();
    for row in &rows {
        let EndpointRow {
            case,
            endpoint_name,
            auth_type,
            refuses_unsigned,
        } = *row;
        let created = create_endpoint(
            &emulator,
            function_name,
            json!({
                "endpointName": endpoint_name,
                "endpointType": "HomeRegion",
                "authType": auth_type,
                "revisionWeights": [{ "revisionId": revision_id, "weight": 100 }],
            }),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: CreateWebFunctionEndpoint expected 202, got {} with {:?}",
            created.status, created.body
        );
        let created_address = created.string("domainName").unwrap_or_default();

        // The address answers the endpoint's own decisions once the endpoint is serving
        // traffic, which is the order a client follows.
        let active = poll_until_active(&emulator, function_name, endpoint_name).await;
        let read = get_endpoint(&emulator, function_name, endpoint_name).await;
        // An update of a member that is not the address: it still reports the address, and
        // reports the one the endpoint already had.
        let updated = update_endpoint(
            &emulator,
            function_name,
            endpoint_name,
            json!({ "description": "read back by every reader" }),
        )
        .await;
        assert_eq!(
            updated.status, 202,
            "case {case:?}: UpdateWebFunctionEndpoint expected 202, got {} with {:?}",
            updated.status, updated.body
        );
        let listed = list_endpoints(&emulator, function_name, json!({})).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListWebFunctionEndpoints expected 200, got {} with {:?}",
            listed.status, listed.body
        );

        let readers: [(&str, String); 6] = [
            ("CreateWebFunctionEndpoint", created_address.clone()),
            (
                "the Active read it was polled with",
                member(&active, "domainName")
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            ),
            (
                "GetWebFunctionEndpoint",
                read.string("domainName").unwrap_or_default(),
            ),
            (
                "UpdateWebFunctionEndpoint",
                updated.string("domainName").unwrap_or_default(),
            ),
            (
                "ListWebFunctionEndpoints",
                listed_domain_name(&listed.body, endpoint_name),
            ),
            (
                "the regional entry of GetWebFunctionEndpoint",
                regional_domain_name(&read.body),
            ),
        ];
        for (reader, address) in &readers {
            assert!(
                is_a_published_endpoint_domain(address),
                "case {case:?}: {reader} must publish a name this emulator publishes the \
                 endpoint under, got {address:?}"
            );
            assert_eq!(
                address, &created_address,
                "case {case:?}: {reader} reports another name than the create published, \
                 got {address:?}"
            );
        }
        published.push((
            case,
            refuses_unsigned,
            created_address,
            // The address the published name stands for: the endpoint's own listener, which
            // is what a client that resolved the name opens its connection to.
            dialable_authority(&emulator, function_name, endpoint_name),
        ));
    }

    // A name belongs to ONE endpoint, so the two endpoints of this function are
    // published under two of them.
    assert_ne!(
        published[0].2, published[1].2,
        "two endpoints of one function must publish two names, got {published:?}"
    );

    // A client that followed the published name — resolved it to the interface this
    // emulator's listeners bind and dialled the endpoint's own address under it — is served
    // that endpoint's own decision, over a real socket.
    for (case, refuses_unsigned, address, dialled_at) in &published {
        let unsigned = dial_request(dialled_at, address, "GET", "/", "").await;
        let signed = dial_request(
            dialled_at,
            address,
            "GET",
            "/",
            &format!("authorization: {SIGNED}\r\n"),
        )
        .await;
        let request_id = header_on_the_wire(&unsigned, REQUEST_ID_HEADER);
        assert!(
            !request_id.is_empty(),
            "case {case:?}: an answer from {address} must name the response it is in a \
             {REQUEST_ID_HEADER} header, got {unsigned:?}"
        );
        if *refuses_unsigned {
            assert_eq!(
                status_on_the_wire(&unsigned),
                403,
                "case {case:?}: an unsigned dial of {address} expected 403, got {unsigned:?}"
            );
            assert_eq!(
                body_on_the_wire(&unsigned),
                forbidden_page(&request_id),
                "case {case:?}: expected the Forbidden page naming {request_id:?}, got \
                 {unsigned:?}"
            );
            assert_ne!(
                status_on_the_wire(&signed),
                403,
                "case {case:?}: a dial of {address} presenting a SigV4 credential is never \
                 refused for presenting none, got {signed:?}"
            );
        } else {
            assert_ne!(
                status_on_the_wire(&unsigned),
                403,
                "case {case:?}: {address} refuses nothing of its own, so an unsigned dial is \
                 never refused, got {unsigned:?}"
            );
            assert_eq!(
                status_on_the_wire(&unsigned),
                status_on_the_wire(&signed),
                "case {case:?}: {address} answers an unsigned dial exactly as a signed one, \
                 got {unsigned:?} against {signed:?}"
            );
        }
    }
}
