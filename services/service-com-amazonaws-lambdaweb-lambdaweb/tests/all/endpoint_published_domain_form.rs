// SPDX-License-Identifier: CC0-1.0

//! The FORM of the address a web function endpoint publishes, and that this emulator answers
//! the endpoint there.
//!
//! RULE, one level above the recorded case: **every member that publishes a web function
//! endpoint's domain carries the ADDRESS this emulator answers that endpoint's own HTTP
//! requests at — the `host:port` of the listener the core opened for it, naming an interface
//! this machine answers on and carrying the port a client dials — and the NAME this service
//! gives the endpoint in a zone of this emulator's own is kept beside it: a value of the
//! modelled `DomainName` (4 to 256 characters matching `^([a-z0-9-]+\.)+[a-z]+$`, a dotted DNS
//! name with no port), answered for by the endpoint's own listener, by the register of dialable
//! planes and by this emulator's own front door.** What is never published is a host in a zone
//! AWS serves: a client that resolved one would leave this emulator entirely.
//!
//! The rows span what the rule generalises over: both creates that publish an endpoint (the
//! function create's initial endpoint and the endpoint create), every `endpointType` a
//! domain is published for, both `authType` values, and the form of the function's own name.
//! The port, the id label and the zone are values, not part of the contract, so what a case
//! asserts is the FORM and that the endpoint is answered there.
//!
//! Everything is read off the wire: the name comes from the create's own answer and the
//! `Active` read beside it, and what answers there is driven through the same
//! `MultiServiceRouter` the production emulator mounts. The control-plane harness is this
//! crate's own ([`super::web_function_endpoint`]) and the store's own reading of the name and
//! the address beside it is read through [`super::endpoint_data_plane`]; this suite adds no
//! second copy of either, and the socket dial of that address is the sibling suite's
//! ([`super::endpoint_published_address_readers`]).

use bytes::Bytes;
use serde_json::{json, Value};

use service_common::data_plane_addressing::{
    addressed_port, addresses_an_aws_endpoint, host_only,
};
use service_common::dialable_data_planes::DialablePlanes;
use service_com_amazonaws_lambdaweb_lambdaweb::state::{
    is_a_published_endpoint_domain, is_a_served_endpoint_address,
};

use super::endpoint_data_plane::{
    dialable_authority, forbidden_page, published_host, REQUEST_ID_HEADER,
};
use super::web_function_endpoint::{
    create_endpoint, function_with_a_revision, member, poll_until_active,
};
use super::web_function_lifecycle::Emulator;

/// The Region every endpoint here is created in — its home Region.
const REGION: &str = "us-east-1";

/// The shortest and longest a name of the modelled `DomainName` FORM may be:
/// `@length(min: 4, max: 256)` (source: `smithy_query(query="shape", shape="DomainName")`) —
/// the bound the NAME kept beside the published address is composed within.
const DOMAIN_NAME_LENGTH: std::ops::RangeInclusive<usize> = 4..=256;

/// The port a client that dials the NAME kept beside the published address AS IT STANDS
/// addresses it at: the default port of `https`, the scheme a web function endpoint is reached
/// over, since a bare name carries none of its own.
const HTTPS_DEFAULT_PORT: u16 = 443;

/// A SigV4 `Authorization` header for this service, as a signed client sends one.
const SIGNED: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/lambda/\
                      aws4_request, SignedHeaders=host, Signature=deadbeef";

/// The status an `IamAuth` endpoint refuses a request presenting no SigV4 credential with.
const FORBIDDEN: u16 = 403;

/// One endpoint to publish: how it is created and what it is created with.
struct Row {
    case: &'static str,
    /// The web function the endpoint belongs to, written in the form this row exercises.
    function: &'static str,
    endpoint_name: &'static str,
    endpoint_type: &'static str,
    auth_type: &'static str,
    /// The `regions` the create asks for, for an endpoint type that takes them.
    regions: Option<&'static [&'static str]>,
    /// Whether the endpoint is the one `CreateWebFunction` creates WITH the function, as
    /// opposed to one `CreateWebFunctionEndpoint` adds afterwards.
    initial: bool,
}

/// The table: both creates, every endpoint type, both auth types, and two forms of the
/// function's own name.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the function create's own endpoint",
            function: "published-name-initial",
            endpoint_name: "site",
            endpoint_type: "HomeRegion",
            auth_type: "IamAuth",
            regions: None,
            initial: true,
        },
        Row {
            case: "an endpoint added to a function",
            function: "p",
            endpoint_name: "added",
            endpoint_type: "HomeRegion",
            auth_type: "ApplicationManaged",
            regions: None,
            initial: false,
        },
        Row {
            case: "a per-Region endpoint",
            function: "published-name-per-region-function-with-a-long-name",
            endpoint_name: "per-region",
            endpoint_type: "PerRegion",
            auth_type: "IamAuth",
            regions: Some(&["us-east-1", "eu-west-1"]),
            initial: false,
        },
        Row {
            case: "a multi-Region endpoint",
            function: "published-name-multi-region",
            endpoint_name: "multi-region",
            endpoint_type: "MultiRegion",
            auth_type: "ApplicationManaged",
            regions: Some(&["us-east-1", "ap-south-1"]),
            initial: false,
        },
    ]
}

/// The `endpointConfig` / `CreateWebFunctionEndpoint` body one row asks for.
fn endpoint_config(row: &Row, revision_id: Option<&str>) -> Value {
    let mut body = json!({
        "endpointName": row.endpoint_name,
        "endpointType": row.endpoint_type,
        "authType": row.auth_type,
    });
    if let Some(regions) = row.regions {
        body["regions"] = json!(regions);
    }
    if let Some(revision_id) = revision_id {
        body["revisionWeights"] = json!([{ "revisionId": revision_id, "weight": 100 }]);
    }
    body
}

/// Create the endpoint one row names and report the `domainName` its create published.
async fn published_address(emulator: &Emulator, row: &Row) -> String {
    if row.initial {
        let created = emulator
            .send(
                "PUT",
                "/web-functions",
                REGION,
                Some(json!({
                    "functionName": row.function,
                    "revisionConfig": super::web_function_endpoint::initial_revision(row.function),
                    "endpointConfig": endpoint_config(row, None),
                })),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "case {:?}: CreateWebFunction expected 202, got {} with {:?}",
            row.case, created.status, created.body
        );
        return created
            .field("endpoint")
            .and_then(|endpoint| endpoint.get("domainName"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the create reports no endpoint domainName: {:?}",
                    row.case, created.body
                )
            })
            .to_string();
    }
    let revision_id = function_with_a_revision(emulator, row.function).await;
    let created = create_endpoint(
        emulator,
        row.function,
        endpoint_config(row, Some(&revision_id)),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {:?}: CreateWebFunctionEndpoint expected 202, got {} with {:?}",
        row.case, created.status, created.body
    );
    created.string("domainName").unwrap_or_else(|| {
        panic!(
            "case {:?}: the create reports no domainName: {:?}",
            row.case, created.body
        )
    })
}

/// Whether `value` is a name of the modelled `DomainName` FORM, spelled out from the shape's
/// own constraints rather than read through the service's predicate for them: the length bound,
/// two or more labels, each label of lowercase letters, digits and hyphens, and an
/// all-alphabetic last label. It is the form of the NAME kept beside the published address.
fn matches_the_modelled_shape(value: &str) -> bool {
    if !DOMAIN_NAME_LENGTH.contains(&value.len()) {
        return false;
    }
    let labels: Vec<&str> = value.split('.').collect();
    let admits = |label: &&str| {
        !label.is_empty()
            && label
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    let last_is_alphabetic = labels
        .last()
        .is_some_and(|last| !last.is_empty() && last.chars().all(|c| c.is_ascii_lowercase()));
    labels.len() >= 2 && labels.iter().all(admits) && last_is_alphabetic
}

/// RULE: the `domainName` a create publishes is the ADDRESS this emulator answers the endpoint
/// at — a `host:port` on an interface this machine answers on — it is not a host AWS publishes
/// its own endpoints at, the `Active` read of the same endpoint reports that very value, and the
/// NAME kept beside it is a value of the modelled `DomainName` form. One address per endpoint.
#[tokio::test]
async fn a_published_endpoint_domain_is_a_value_of_the_modelled_shape() {
    let emulator = Emulator::new();
    let mut published: Vec<(&str, String)> = Vec::new();
    for row in rows() {
        let case = row.case;
        let address = published_address(&emulator, &row).await;
        assert!(
            is_a_served_endpoint_address(&address),
            "case {case:?}: expected an address this emulator serves the endpoint at, got \
             {address:?}"
        );
        assert!(
            addressed_port(Some(&address)).is_some_and(|port| port > 0),
            "case {case:?}: a published address carries the port a client dials, got {address:?}"
        );
        assert!(
            !addresses_an_aws_endpoint(&address),
            "case {case:?}: a published address must not sit in a zone AWS publishes its own \
             endpoints in, got {address:?}"
        );
        // The address the store holds for the endpoint IS the one the create published, and the
        // name kept beside it is a value of the modelled form this emulator also answers for.
        let served_at = dialable_authority(&emulator, row.function, row.endpoint_name);
        assert_eq!(
            served_at, address,
            "case {case:?}: the store serves the endpoint at another address, got {served_at:?}"
        );
        let named = published_host(&emulator, row.function, row.endpoint_name);
        assert!(
            matches_the_modelled_shape(&named),
            "case {case:?}: expected a value of the modelled DomainName form beside the address, \
             got {named:?}"
        );
        assert!(
            is_a_published_endpoint_domain(&named),
            "case {case:?}: expected a name this service gives the endpoint, got {named:?}"
        );
        assert!(
            !named.contains(':') && host_only(&named) == named,
            "case {case:?}: the name beside the address carries no port, got {named:?}"
        );
        assert!(
            addressed_port(Some(&named)).is_none(),
            "case {case:?}: the name beside the address carries no port, got {named:?}"
        );
        assert!(
            DOMAIN_NAME_LENGTH.contains(&named.len()),
            "case {case:?}: expected a name within the modelled length bound, got {named:?}"
        );
        assert!(
            !addresses_an_aws_endpoint(&named),
            "case {case:?}: a name beside the address must not sit in a zone AWS publishes its \
             own endpoints in, got {named:?}"
        );
        let active = poll_until_active(&emulator, row.function, row.endpoint_name).await;
        assert_eq!(
            member(&active, "domainName"),
            json!(address),
            "case {case:?}: the Active read reports another domain, got {active:?}"
        );
        published.push((case, address));
    }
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

/// RULE: the published `domainName` is an address this emulator ANSWERS the endpoint at, and so
/// is the name kept beside it: the register of dialable planes answers that address on its
/// own port and the name beside it at the port a client dialling it as it stands
/// addresses, and this emulator's own endpoint serves a request addressed to that name with
/// the ENDPOINT's own answer — which names the response it is in its own header. A name this
/// store publishes nothing under is answered by neither.
///
/// That the endpoint's own LISTENER answers a request dialled at the published address is
/// driven over a real socket by the sibling suite
/// ([`super::endpoint_published_address_readers`]), which reads the address off every reader
/// of an endpoint and dials it; this suite adds no second copy of that dial.
#[tokio::test]
async fn a_published_endpoint_domain_is_a_host_this_emulator_answers_at() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        let published = published_address(&emulator, &row).await;
        poll_until_active(&emulator, row.function, row.endpoint_name).await;

        // A client INSIDE this emulator that opens a connection to the published address.
        let planes = DialablePlanes::of(&**emulator.engine()).expect("the engine vends planes");
        let address = dialable_authority(&emulator, row.function, row.endpoint_name);
        assert_eq!(
            address, published,
            "case {case:?}: expected the published value to be the address the endpoint is \
             served at, got {address:?}"
        );
        let at_the_listener = addressed_port(Some(&address))
            .and_then(|port| u16::try_from(port).ok())
            .and_then(|port| planes.dialable(host_only(&address), port));
        assert!(
            at_the_listener.is_some(),
            "case {case:?}: expected the published address {address:?} to be \
             dialable inside this emulator, got nothing"
        );

        // The NAME kept beside it, resolved and dialled as it stands by a client inside this
        // emulator, and addressed at this emulator's own endpoint by one outside it.
        let named = published_host(&emulator, row.function, row.endpoint_name);
        assert!(
            planes.dialable(&named, HTTPS_DEFAULT_PORT).is_some(),
            "case {case:?}: expected {named:?} to be dialable at {HTTPS_DEFAULT_PORT} inside \
             this emulator, got nothing"
        );
        let answered = addressed_to(&emulator, &named, "/").await;
        let request_id = request_id_of(&answered);
        assert!(
            !request_id.is_empty(),
            "case {case:?}: expected a request addressed to {named:?} to be answered by the \
             endpoint, got {} with {:?}",
            answered.status(),
            String::from_utf8_lossy(answered.body())
        );
    }

    // A name of the same form this store publishes nothing under reaches no endpoint: the
    // claim is on the endpoints this store HOLDS, not on a host shape.
    let unpublished = "0123456789abcdef0123456789abcdef.lambda-web.us-east-1.localhost";
    let answered = addressed_to(&emulator, unpublished, "/").await;
    assert!(
        answered.headers().get(REQUEST_ID_HEADER).is_none(),
        "case unpublished: expected {unpublished:?} to reach no endpoint of this service, got \
         {} with {:?}",
        answered.status(),
        String::from_utf8_lossy(answered.body())
    );
}

/// One request to this emulator's own endpoint, addressed to `host` — the published name a
/// client resolved — with no credential of any kind, which is what a client that followed
/// `domainName` sends.
async fn addressed_to(
    emulator: &Emulator,
    host: &str,
    target: &str,
) -> ::http::Response<Bytes> {
    presenting(emulator, host, target, None).await
}

/// [`addressed_to`] for a request that PRESENTS a SigV4 credential for this service in its
/// `Authorization` header, which is what a client of an `IamAuth` endpoint sends.
async fn presenting(
    emulator: &Emulator,
    host: &str,
    target: &str,
    authorization: Option<&str>,
) -> ::http::Response<Bytes> {
    let mut builder = ::http::Request::builder()
        .method("GET")
        .uri(target)
        .header("host", host);
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    let request = builder
        .body(Bytes::new())
        .expect("a well-formed request");
    emulator.router().dispatch(request).await
}

/// The `lambda-web-request-id` an answer names itself by, empty when it carries none.
fn request_id_of(answered: &::http::Response<Bytes>) -> String {
    answered
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// RULE: a request addressed to the name a published endpoint is known by is AUTHENTICATED by
/// that endpoint's own `authType`, whichever address of this emulator it arrived at: an `IamAuth` endpoint
/// ("requests ... must be signed with Signature Version 4") answers a request presenting no
/// SigV4 credential with its own `403 Forbidden` page naming the response it is, and never
/// refuses one that presents a credential for that reason; an `ApplicationManaged` endpoint
/// ("your application handles authorization") refuses nothing of its own.
///
/// The rows are the two `authType` values the model declares
/// (`smithy_query(query="shape", shape="AuthType")`), each addressed with and without a
/// credential.
#[tokio::test]
async fn a_published_endpoint_host_applies_its_endpoints_auth_type() {
    let emulator = Emulator::new();
    for row in rows().into_iter().take(2) {
        let case = row.case;
        let refuses_unsigned = row.auth_type == "IamAuth";
        published_address(&emulator, &row).await;
        poll_until_active(&emulator, row.function, row.endpoint_name).await;
        let name = published_host(&emulator, row.function, row.endpoint_name);

        let unsigned = addressed_to(&emulator, &name, "/").await;
        let signed = presenting(&emulator, &name, "/", Some(SIGNED)).await;
        let request_id = request_id_of(&unsigned);
        assert!(
            !request_id.is_empty(),
            "case {case:?}: every answer from {name:?} names the response it is, got {} with \
             {:?}",
            unsigned.status(),
            String::from_utf8_lossy(unsigned.body())
        );
        if refuses_unsigned {
            assert_eq!(
                unsigned.status().as_u16(),
                FORBIDDEN,
                "case {case:?}: an unsigned request to {name:?} expected {FORBIDDEN}, got {} \
                 with {:?}",
                unsigned.status(),
                String::from_utf8_lossy(unsigned.body())
            );
            assert_eq!(
                String::from_utf8_lossy(unsigned.body()),
                forbidden_page(&request_id),
                "case {case:?}: expected the Forbidden page naming {request_id:?}"
            );
            assert_ne!(
                signed.status().as_u16(),
                FORBIDDEN,
                "case {case:?}: a request to {name:?} presenting a SigV4 credential is never \
                 refused for presenting none, got {:?}",
                String::from_utf8_lossy(signed.body())
            );
        } else {
            assert_ne!(
                unsigned.status().as_u16(),
                FORBIDDEN,
                "case {case:?}: {name:?} refuses nothing of its own, so an unsigned request is \
                 never refused, got {:?}",
                String::from_utf8_lossy(unsigned.body())
            );
            assert_eq!(
                unsigned.status(),
                signed.status(),
                "case {case:?}: {name:?} answers an unsigned request exactly as a signed one"
            );
        }
    }
}
