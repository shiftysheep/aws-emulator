// SPDX-License-Identifier: CC0-1.0

//! What a client DOES with the `domainName` an endpoint publishes: it dials THAT VALUE, with
//! nothing else in hand.
//!
//! RULE, one level above the recorded case: **a member that publishes the address of a
//! resource this emulator serves on a listener of its own carries an address this emulator
//! answers that resource at — a host it is reached at and the port its listener was bound on —
//! so a client that reads the member and opens its connection to the value AS IT STANDS reaches
//! that resource.** `domainName` is "the domain name assigned to the endpoint" and is the whole
//! data plane of a web function endpoint (`smithy_query(query="shape",
//! shape="DomainName,FunctionEndpointSummary")`): the documented thing to do with it is to send
//! an HTTPS request there. A value naming a host no resolver on the client's machine answers,
//! or naming no port this process listens on, announces a data plane no client can reach while
//! the control plane reports the endpoint as serving traffic.
//!
//! Every case here therefore holds NOTHING but what the wire gave it: the published value is
//! read off a create and off `GetWebFunctionEndpoint`, and the connection is opened to that
//! value — no store of the emulator's is consulted to translate it, which is exactly what a
//! client outside this process can do. What comes back is the endpoint's own decision: the
//! `403 Forbidden` page where its `authType` admits no unsigned request, and the response the
//! revision's own code produced where the request is authorized.
//!
//! The rows span what the rule generalises over: both `authType` values, and both creates that
//! publish an endpoint (the function create's initial endpoint and the endpoint create), each
//! dialled with and without a SigV4 credential.

use serde_json::{json, Value};

use service_common::data_plane_addressing::{addressed_port, host_only};

use super::endpoint_data_plane::{
    body_on_the_wire, dial_request, forbidden_page, header_on_the_wire,
    poll_until_the_build_settles, stage_packages, status_on_the_wire, CJS_KEY, REQUEST_ID_HEADER,
};
use super::revision_build_outcome::BUCKET;
use super::web_function_endpoint::{create_endpoint, get_endpoint, poll_until_active};
use super::web_function_lifecycle::{build_config, role_arn, Emulator, Reply};

/// The Region every endpoint here is created in — its home Region.
const REGION: &str = "us-east-1";

/// A SigV4 `Authorization` header, as a signed client sends one.
const SIGNED: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/lambda/\
                      aws4_request, SignedHeaders=host, Signature=deadbeef";

/// The status an `IamAuth` endpoint refuses a request presenting no SigV4 credential with.
const FORBIDDEN: u16 = 403;

/// The request target every dial below asks for, and the answer the staged CommonJS
/// application computes for it — a JSON document built from the request's own path and method,
/// so a body that comes back could have been produced nowhere but inside that code.
const TARGET: &str = "/items/42";
const SERVED_BODY: &str = r#"{"item":"42","method":"GET"}"#;

/// One endpoint to publish and dial.
struct Row {
    case: &'static str,
    /// The web function the endpoint belongs to.
    function: &'static str,
    endpoint_name: &'static str,
    auth_type: &'static str,
    /// Whether that `authType` refuses a request presenting no SigV4 credential: `IamAuth`
    /// means "requests ... must be signed with Signature Version 4", `ApplicationManaged` that
    /// "your application handles authorization", so it refuses nothing of its own.
    refuses_unsigned: bool,
    /// Whether the endpoint is the one `CreateWebFunction` publishes WITH the function, as
    /// opposed to one `CreateWebFunctionEndpoint` adds afterwards.
    initial: bool,
}

/// The table: both `authType` values published by the function create, and an endpoint the
/// endpoint create added to one of those functions.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an IamAuth endpoint the function create published",
            function: "dialled-as-it-stands-iam",
            endpoint_name: "ep",
            auth_type: "IamAuth",
            refuses_unsigned: true,
            initial: true,
        },
        Row {
            case: "an ApplicationManaged endpoint the function create published",
            function: "dialled-as-it-stands-open",
            endpoint_name: "ep",
            auth_type: "ApplicationManaged",
            refuses_unsigned: false,
            initial: true,
        },
        Row {
            case: "an ApplicationManaged endpoint added to a function",
            function: "dialled-as-it-stands-iam",
            endpoint_name: "added",
            auth_type: "ApplicationManaged",
            refuses_unsigned: false,
            initial: false,
        },
    ]
}

/// `PUT /web-functions` with the function, a revision serving the staged CommonJS application
/// and its initial endpoint of `auth_type`.
async fn create_function(emulator: &Emulator, row: &Row) -> Reply {
    let created = emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({
                "functionName": row.function,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", BUCKET, CJS_KEY, None),
                    "serviceConfig": { "executionRoleArn": role_arn(row.function) },
                },
                "endpointConfig": {
                    "endpointName": row.endpoint_name,
                    "endpointType": "HomeRegion",
                    "authType": row.auth_type,
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "case {:?}: CreateWebFunction expected 202, got {} with {:?}",
        row.case, created.status, created.body
    );
    created
}

/// The `revisionId` of the revision a function create reports.
fn created_revision_id(created: &Reply, case: &str) -> String {
    created
        .field("revision")
        .and_then(|revision| revision.get("revisionId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the create reports no revision: {:?}",
                created.body
            )
        })
        .to_string()
}

/// The `domainName` a create published, read off the wire — out of the `endpoint` member
/// `CreateWebFunction` reports its initial endpoint in, or out of the answer itself, which is
/// where `CreateWebFunctionEndpoint` reports the endpoint it added.
fn published_domain_name(created: &Reply, case: &str) -> String {
    created
        .field("endpoint")
        .and_then(|endpoint| endpoint.get("domainName"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| created.string("domainName"))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the create reports no domainName: {:?}",
                created.body
            )
        })
}

/// RULE: the published `domainName` is dialled AS IT STANDS — the value names the host a client
/// connects to and the port it connects on — and the connection it opens is answered by that
/// endpoint's own decision: the `403 Forbidden` page naming the response it is where the
/// endpoint's `authType` admits no unsigned request, and the response the revision's own code
/// produced where the request is authorized. Two endpoints never publish one address.
#[tokio::test]
async fn a_client_dials_the_published_domain_name_as_it_stands() {
    let emulator = Emulator::with_object_store();
    stage_packages(&emulator).await;

    // Every endpoint is created FIRST, so the clock-owed `Pending -> Active` spans are waited
    // out together rather than one after another.
    let rows = rows();
    let mut revision_ids: Vec<(&str, String)> = Vec::new();
    let mut published: Vec<(&str, String)> = Vec::new();
    for row in &rows {
        let created = if row.initial {
            let created = create_function(&emulator, row).await;
            revision_ids.push((row.function, created_revision_id(&created, row.case)));
            created
        } else {
            let revision_id = revision_ids
                .iter()
                .find(|(function, _)| *function == row.function)
                .map(|(_, revision_id)| revision_id.clone())
                .unwrap_or_else(|| panic!("case {:?}: a revision to serve", row.case));
            let created = create_endpoint(
                &emulator,
                row.function,
                json!({
                    "endpointName": row.endpoint_name,
                    "endpointType": "HomeRegion",
                    "authType": row.auth_type,
                    "revisionWeights": [{ "revisionId": revision_id, "weight": 100 }],
                }),
            )
            .await;
            assert_eq!(
                created.status, 202,
                "case {:?}: CreateWebFunctionEndpoint expected 202, got {} with {:?}",
                row.case, created.status, created.body
            );
            created
        };
        published.push((row.case, published_domain_name(&created, row.case)));
    }

    for (row, (case, address)) in rows.iter().zip(published.iter()) {
        // What the published value says on its own: the host to connect to and the port to
        // connect on. Nothing else is in hand here.
        let host = host_only(address);
        let port = addressed_port(Some(address));
        assert!(
            !host.is_empty(),
            "case {case:?}: expected the published value to name a host, got {address:?}"
        );
        assert!(
            port.is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port)),
            "case {case:?}: expected the published value to name the port a client connects \
             on, got {address:?}"
        );
        assert!(
            emulator_server::is_loopback_host(host),
            "case {case:?}: expected the published value to name a host this emulator is \
             reached at, got {address:?}"
        );

        // The endpoint answers its own decisions once it is serving traffic, which is the
        // order a client follows: read the address off the `Active` endpoint, then dial it.
        let active = poll_until_active(&emulator, row.function, row.endpoint_name).await;
        poll_until_the_build_settles(&emulator, row.function).await;
        let read = get_endpoint(&emulator, row.function, row.endpoint_name).await;
        for (reader, reported) in [
            ("the Active read", active.get("domainName").and_then(Value::as_str)),
            ("GetWebFunctionEndpoint", read.body.get("domainName").and_then(Value::as_str)),
        ] {
            assert_eq!(
                reported,
                Some(address.as_str()),
                "case {case:?}: {reader} reports another address than the create published, \
                 got {reported:?}"
            );
        }

        // The dial itself: the published value is both what is connected to and what the
        // request names as its host, which is all a client holds.
        let unsigned = dial_request(address, address, "GET", TARGET, "").await;
        let signed = dial_request(
            address,
            address,
            "GET",
            TARGET,
            &format!("authorization: {SIGNED}\r\n"),
        )
        .await;
        let request_id = header_on_the_wire(&unsigned, REQUEST_ID_HEADER);
        assert!(
            !request_id.is_empty(),
            "case {case:?}: an answer from {address} names the response it is in its \
             {REQUEST_ID_HEADER} header, got {unsigned:?}"
        );
        if row.refuses_unsigned {
            assert_eq!(
                status_on_the_wire(&unsigned),
                FORBIDDEN,
                "case {case:?}: an unsigned dial of {address} expected {FORBIDDEN}, got \
                 {unsigned:?}"
            );
            assert_eq!(
                body_on_the_wire(&unsigned),
                forbidden_page(&request_id),
                "case {case:?}: expected the Forbidden page naming {request_id:?}, got \
                 {unsigned:?}"
            );
        } else {
            assert_eq!(
                status_on_the_wire(&unsigned),
                200,
                "case {case:?}: {address} refuses nothing of its own, so an unsigned dial is \
                 served the handler's response, got {unsigned:?}"
            );
            assert_eq!(
                body_on_the_wire(&unsigned),
                SERVED_BODY,
                "case {case:?}: expected the body the revision's code produced, got {unsigned:?}"
            );
        }
        // An AUTHORIZED request is served the revision's own answer, whichever `authType` the
        // endpoint carries.
        assert_eq!(
            status_on_the_wire(&signed),
            200,
            "case {case:?}: a signed dial of {address} expected the handler's 200, got {signed:?}"
        );
        assert_eq!(
            body_on_the_wire(&signed),
            SERVED_BODY,
            "case {case:?}: expected the body the revision's code produced, got {signed:?}"
        );
        assert_eq!(
            header_on_the_wire(&signed, "x-served-by"),
            "commonjs",
            "case {case:?}: expected the header the revision's code set, got {signed:?}"
        );
    }

    // An address belongs to ONE endpoint, so no two of these endpoints publish one.
    for (index, (case, address)) in published.iter().enumerate() {
        let shared = published
            .iter()
            .enumerate()
            .filter(|(other, (_case, published))| {
                *other != index && published.eq_ignore_ascii_case(address)
            })
            .count();
        assert_eq!(
            shared, 0,
            "case {case:?}: expected {address:?} to be published for one endpoint alone, got \
             {shared} others under it"
        );
    }
}
