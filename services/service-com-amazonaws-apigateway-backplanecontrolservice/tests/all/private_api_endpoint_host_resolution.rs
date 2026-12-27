// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH `execute-api` names of this account's APIs exist in public DNS.
//!
//! "Clients can invoke your API with the default
//! `https://{api_id}.execute-api.{region}.amazonaws.com` endpoint"
//! (`RestApi$disableExecuteApiEndpoint`), and `EndpointConfiguration$types` names `PRIVATE` for
//! "a private API" — one reached through the interface VPC endpoints
//! `EndpointConfiguration$vpcEndpointIds` names, whose own private hosted zone is what answers
//! the API's name inside the VPC that holds the endpoint. So the rule under test is: a name of
//! the `execute-api` endpoint zone that NO endpoint of this account serves is a name that DOES
//! NOT EXIST — a PRIVATE API's endpoint host for a client asking outside that VPC, a label
//! naming no API of the account, and the host of an API created in another Region — while the
//! endpoint host of an API that is not private is a name this service says nothing about: it
//! resolves to the endpoint this emulator serves, as every other host of AWS's endpoint naming
//! does.
//!
//! What a resolver of this emulator reads that from is the register the owning service records
//! itself in (`service_common::published_resource_names`), which is what this suite asks: the
//! answer is read off the SAME engine the control-plane calls wrote, so what is asserted is what
//! a resolver would be told at that instant rather than what a handler returned.
//!
//! The rows differ along what the rule generalises over: the endpoint type of the API, the
//! spelling the name is asked in (the root dot, another case), the names outside the class (an
//! interface endpoint's own name, the endpoint zone itself, another service's endpoint host),
//! the names of the zone no endpoint serves (a label naming no API of the account, an API's
//! host under another Region's zone), and the two writes that change the answer for one API —
//! an update that makes a private API regional, and the delete of a private one.
//!
//! The emulator and the request builder are this crate's existing wire harness, reused from
//! `rest_api_lifecycle`.

use serde_json::json;
use service_common::published_resource_names::{PublishedNameAnswer, PublishedResourceNameRegister};

use crate::rest_api_lifecycle::Gateway;

/// The Region this crate's harness signs its requests for, which is the Region every API it
/// creates is created in and so the Region label of that API's endpoint host.
const REGION: &str = "us-east-1";

/// What the register answers for `name`, as this suite reads it: whether the name is one a
/// service of this emulator establishes the ABSENCE of.
enum Answered {
    /// A name a service of this emulator publishes nothing under: it does not exist.
    Nonexistent,
    /// A name no service of this emulator covers, which the resolver that asked decides.
    NotCovered,
    /// A name a service publishes addresses for.
    Addresses,
}

/// Ask the register, over the very engine the control plane wrote, what `name` is.
fn answered(gateway: &Gateway, name: &str) -> Answered {
    let register = PublishedResourceNameRegister::of(gateway.engine())
        .expect("the engine vends the register of published resource names");
    match register.answer(name) {
        None => Answered::NotCovered,
        Some(PublishedNameAnswer::Nonexistent(..)) => Answered::Nonexistent,
        Some(PublishedNameAnswer::Addresses(..)) => Answered::Addresses,
    }
}

/// Assert `name` is a name that does not exist, beside the authority that establishes it: the
/// endpoint zone the NAME ITSELF sits under, with the `SOA` a negative answer carries.
fn assert_nonexistent(gateway: &Gateway, case: &str, name: &str) {
    assert_nonexistent_under(gateway, case, name, &format!("execute-api.{REGION}.amazonaws.com"));
}

/// [`assert_nonexistent`] for a name under `zone` rather than under this harness's own Region's
/// endpoint zone: the authority a negative answer carries is the zone the asked name sits in.
fn assert_nonexistent_under(gateway: &Gateway, case: &str, name: &str, zone: &str) {
    let register = PublishedResourceNameRegister::of(gateway.engine())
        .expect("the engine vends the register of published resource names");
    let answer = register.answer(name);
    let Some(PublishedNameAnswer::Nonexistent(authority)) = answer else {
        panic!("case {case}: expected {name:?} to be a name that does not exist, got an answer \
                of another kind");
    };
    assert_eq!(
        authority.zone, zone,
        "case {case}: expected the endpoint zone the name sits under as the authority, got {:?}",
        authority.zone
    );
    assert!(
        !authority.start_of_authority.is_empty() && authority.ttl > 0,
        "case {case}: expected the zone's own SOA beside the absence, got {authority:?}"
    );
    // A name that does not exist resolves to no address either, which is what a resolver
    // reading the register answers the client with.
    let addresses = register.addresses_of(name);
    assert!(
        addresses.is_empty(),
        "case {case}: expected {name:?} to resolve to no address, got {addresses:?}"
    );
}

/// `CreateRestApi` with `types` as its endpoint types, answering the API's id.
async fn api_of_type(gateway: &Gateway, name: &str, types: &[&str]) -> String {
    let answer = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({
                "name": name,
                "endpointConfiguration": { "types": types },
            })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "CreateRestApi({types:?}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateRestApi({types:?}): expected an id, got {:?}", answer.body))
        .to_string()
}

/// The default endpoint host of `api_id`, as `RestApi$disableExecuteApiEndpoint` states it.
fn endpoint_host(api_id: &str) -> String {
    format!("{api_id}.execute-api.{REGION}.amazonaws.com")
}

#[tokio::test]
async fn a_private_apis_endpoint_host_does_not_exist_outside_its_vpc() {
    let gateway = Gateway::new();
    let private = api_of_type(&gateway, "private-dns", &["PRIVATE"]).await;
    let regional = api_of_type(&gateway, "regional-dns", &["REGIONAL"]).await;
    let edge = api_of_type(&gateway, "edge-dns", &["EDGE"]).await;

    // (case, the name a resolver asks about, what the register answers)
    let rows: Vec<(&str, String, Answered)> = vec![
        (
            "a private api's own endpoint host",
            endpoint_host(&private),
            Answered::Nonexistent,
        ),
        (
            "the same host spelled with the root and in capitals",
            format!("{}.", endpoint_host(&private).to_uppercase()),
            Answered::Nonexistent,
        ),
        (
            "a regional api's own endpoint host",
            endpoint_host(&regional),
            Answered::NotCovered,
        ),
        (
            "an edge-optimized api's own endpoint host",
            endpoint_host(&edge),
            Answered::NotCovered,
        ),
        (
            "a label naming no api of this account",
            endpoint_host("zzzz999999"),
            Answered::Nonexistent,
        ),
        (
            "the endpoint zone itself",
            format!("execute-api.{REGION}.amazonaws.com"),
            Answered::NotCovered,
        ),
        (
            "the endpoint-specific name of an interface VPC endpoint",
            format!("vpce-0123456789abcdef0.execute-api.{REGION}.vpce.amazonaws.com"),
            Answered::NotCovered,
        ),
        (
            "the control plane's own endpoint host",
            format!("apigateway.{REGION}.amazonaws.com"),
            Answered::NotCovered,
        ),
    ];
    for (case, name, expected) in &rows {
        match expected {
            Answered::Nonexistent => assert_nonexistent(&gateway, case, name),            Answered::NotCovered => assert!(
                matches!(answered(&gateway, name), Answered::NotCovered),
                "case {case}: expected {name:?} to be a name this service says nothing about"
            ),
            Answered::Addresses => assert!(
                matches!(answered(&gateway, name), Answered::Addresses),
                "case {case}: expected {name:?} to resolve to addresses"
            ),
        }
    }
    // The api's own id under ANOTHER Region's endpoint zone names no endpoint of this account
    // either, so it does not exist — and the authority that establishes the absence is that
    // other Region's zone, the zone the asked name sits under.
    assert_nonexistent_under(
        &gateway,
        "the private api's endpoint host in another Region's zone",
        &format!("{private}.execute-api.eu-west-3.amazonaws.com"),
        "execute-api.eu-west-3.amazonaws.com",
    );
}

#[tokio::test]
async fn an_apis_endpoint_host_follows_the_endpoint_type_the_records_now_hold() {
    let gateway = Gateway::new();
    let api = api_of_type(&gateway, "switched-dns", &["PRIVATE"]).await;
    let host = endpoint_host(&api);
    assert_nonexistent(&gateway, "a private api", &host);

    // Made REGIONAL: the api now has a public endpoint, so its host is no longer a name this
    // service establishes the absence of — the same URL resolves and serves.
    let patched = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}"),
            Some(json!({
                "patchOperations": [{
                    "op": "replace",
                    "path": "/endpointConfiguration/types/PRIVATE",
                    "value": "REGIONAL",
                }],
            })),
        )
        .await;
    assert_eq!(
        patched.status, 200,
        "expected 200 from UpdateRestApi, got {} with {:?}",
        patched.status, patched.body
    );
    assert!(
        matches!(answered(&gateway, &host), Answered::NotCovered),
        "case \"an api made regional\": expected {host:?} to be a name this service says nothing \
         about once the api is no longer private"
    );

    // ...and an api the account no longer holds is a name of that zone nothing serves, so it
    // does not exist either — the same answer a label naming no api at all earns.
    let private = api_of_type(&gateway, "deleted-dns", &["PRIVATE"]).await;
    let deleted_host = endpoint_host(&private);
    assert_nonexistent(&gateway, "a private api before it is deleted", &deleted_host);
    let deleted = gateway
        .call("DELETE", &format!("/restapis/{private}"), None)
        .await;
    assert_eq!(
        deleted.status, 202,
        "expected 202 from DeleteRestApi, got {} with {:?}",
        deleted.status, deleted.body
    );
    assert_nonexistent(&gateway, "a deleted private api", &deleted_host);
}
