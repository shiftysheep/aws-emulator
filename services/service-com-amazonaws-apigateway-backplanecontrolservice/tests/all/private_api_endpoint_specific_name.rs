// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENDPOINT-SPECIFIC name of a private REST API:
//! `{rest-api-id}-{vpce-id}.execute-api.{region}.amazonaws.com`.
//!
//! RULE: a service that publishes a per-resource DNS record POINTING AT an interface VPC endpoint
//! publishes it exactly while the resource names that endpoint, and the record stands for the
//! endpoint's OWN network interfaces. For a REST API that record is the endpoint-specific name:
//! `EndpointConfiguration$vpcEndpointIds` is "a list of VpcEndpointIds of an API (RestApi) against
//! which to create Route53 ALIASes", so the name EXISTS for an API whose endpoint configuration
//! carries the endpoint — resolving to the addresses of that endpoint's endpoint network
//! interfaces, which is what an alias at an endpoint resolves to — and is a name that DOES NOT
//! EXIST for an API that does not, the same absence a private API's default endpoint host is (the
//! sibling `private_api_endpoint_host_resolution` suite owns that half).
//!
//! The rows differ along what the rule generalises over: whether the API names the endpoint at
//! all, whether it names ANOTHER endpoint of the account, an endpoint id the account has none
//! under, and the writes that change the answer for one API — an `UpdateRestApi` that adds the
//! endpoint and one that takes it away.
//!
//! Every case drives the real wire path, with Amazon EC2 mounted beside this service on the same
//! engine, so the VPC, the subnet and the endpoint are created through EC2's OWN API and the
//! addresses asserted are the ones EC2 assigned the interfaces it created. Nothing waits a span
//! out: the only wait is for a CONDITION, the endpoint reporting itself in service.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use serde_json::json;
use service_common::published_resource_names::{PublishedNameAnswer, PublishedResourceNameRegister};

use crate::domain_name_access_association_endpoint::{execute_api_endpoint, network};
use crate::rest_api_lifecycle::{gateway_with_ec2, string_member, Gateway};

/// The Region this crate's harness signs its requests for, which is the Region every API and
/// every endpoint a case creates sits in and so the Region label of the names under test.
const REGION: &str = "us-east-1";

/// How long a poll waits for the endpoint to come into service before giving up: far longer than
/// the span Amazon EC2 gives one, so a loaded or slow host only waits longer and never fails the
/// case on the clock.
fn readiness_deadline() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

/// How long one look at the endpoint's state waits before looking again.
fn poll_interval() -> Duration {
    Duration::from_millis(25)
}

/// The endpoint-specific name of `api` at `endpoint`, as a client resolves it.
fn endpoint_specific_name(api: &str, endpoint: &str) -> String {
    format!("{api}-{endpoint}.execute-api.{REGION}.amazonaws.com")
}

/// What the register of published resource names answers for `name`, over the very engine the
/// control-plane calls wrote.
fn answered(gateway: &Gateway, name: &str) -> Option<PublishedNameAnswer> {
    PublishedResourceNameRegister::of(gateway.engine())
        .expect("the engine vends the register of published resource names")
        .answer(name)
}

/// Create a PRIVATE REST API, naming `vpc_endpoint_ids` in its endpoint configuration, and
/// answer its id.
async fn private_api(gateway: &Gateway, name: &str, vpc_endpoint_ids: &[&str]) -> String {
    let answer = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({
                "name": name,
                "endpointConfiguration": {
                    "types": ["PRIVATE"],
                    "vpcEndpointIds": vpc_endpoint_ids,
                },
            })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "CreateRestApi({name}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    string_member(&answer.body, "id", "CreateRestApi")
}

/// Apply `patch_operations` to `api` through `UpdateRestApi`.
async fn update_api(gateway: &Gateway, api: &str, case: &str, patch_operations: serde_json::Value) {
    let answer = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}"),
            Some(json!({ "patchOperations": patch_operations })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from UpdateRestApi, got {} with {:?}",
        answer.status, answer.body
    );
}

/// Wait until the endpoint-specific name of `api` at `endpoint` resolves to addresses, which is
/// the CONDITION that the endpoint has come into service, and answer them.
///
/// Polls for the condition rather than sleeping a span out, so a slow host only waits longer.
async fn addresses_once_in_service(
    gateway: &Gateway,
    case: &str,
    api: &str,
    endpoint: &str,
) -> Vec<IpAddr> {
    let name = endpoint_specific_name(api, endpoint);
    let deadline = readiness_deadline();
    loop {
        if let Some(PublishedNameAnswer::Addresses(addresses)) = answered(gateway, &name) {
            if !addresses.is_empty() {
                return addresses;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: expected {name:?} to resolve once the endpoint is in service, got \
             {:?}",
            answered(gateway, &name)
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

/// Assert `name` is a name that does not exist, under the endpoint zone it sits in.
fn assert_nonexistent(gateway: &Gateway, case: &str, name: &str) {
    let answer = answered(gateway, name);
    let Some(PublishedNameAnswer::Nonexistent(authority)) = answer else {
        panic!(
            "case {case}: expected {name:?} to be a name that does not exist, got {:?}",
            answer.map(|answer| format!("{answer:?}"))
        );
    };
    assert_eq!(
        authority.zone,
        format!("execute-api.{REGION}.amazonaws.com"),
        "case {case}: expected the endpoint zone as the authority, got {:?}",
        authority.zone
    );
}

/// RULE: see the module docs — the endpoint-specific name of an API exists exactly while the
/// API's `vpcEndpointIds` carries that endpoint, and resolves to the endpoint's own interfaces.
#[tokio::test]
async fn an_endpoint_specific_name_exists_exactly_while_the_api_names_that_endpoint() {
    let gateway = gateway_with_ec2();
    let built = network(&gateway).await;
    let endpoint = execute_api_endpoint(&gateway, &built, "the associated endpoint").await;
    let other = execute_api_endpoint(&gateway, &built, "another endpoint of the account").await;

    let associated = private_api(&gateway, "private-associated", &[endpoint.as_str()]).await;
    let elsewhere = private_api(&gateway, "private-elsewhere", &[other.as_str()]).await;
    let unassociated = private_api(&gateway, "private-unassociated", &[]).await;

    // The associated API's own name resolves to the endpoint's endpoint network interfaces,
    // which sit in the subnet the endpoint was created in.
    let case = "an API whose vpcEndpointIds names the endpoint";
    let addresses = addresses_once_in_service(&gateway, case, &associated, &endpoint).await;
    for address in &addresses {
        assert!(
            matches!(address, IpAddr::V4(address) if address.octets()[0] == 10),
            "case {case}: expected an address of the endpoint's own subnet, got {address:?}"
        );
    }

    // Every other reading of that name form is a name that does not exist. (the case, the API,
    // the endpoint the name is qualified by)
    let unknown_endpoint = "vpce-0123456789abcdef0";
    let rows: &[(&str, &str, &str)] = &[
        (
            "an API that names no VPC endpoint at all",
            unassociated.as_str(),
            endpoint.as_str(),
        ),
        (
            "an API associated with another endpoint of the account",
            elsewhere.as_str(),
            endpoint.as_str(),
        ),
        (
            "the associated API qualified by an endpoint it does not name",
            associated.as_str(),
            other.as_str(),
        ),
        (
            "an endpoint id the account has none under",
            associated.as_str(),
            unknown_endpoint,
        ),
        (
            "an API id no record of the account answers to",
            "zzzzzzzzzz",
            endpoint.as_str(),
        ),
    ];
    for (case, api, qualifier) in rows {
        assert_nonexistent(&gateway, case, &endpoint_specific_name(api, qualifier));
    }

    // The two writes that change the answer for one API: adding the endpoint publishes its name,
    // and taking it away withdraws it.
    let case = "an UpdateRestApi that adds the endpoint";
    update_api(
        &gateway,
        &unassociated,
        case,
        json!([{ "op": "add", "path": "/endpointConfiguration/vpcEndpointIds", "value": endpoint }]),
    )
    .await;
    let added = addresses_once_in_service(&gateway, case, &unassociated, &endpoint).await;
    assert_eq!(
        added, addresses,
        "case {case}: expected the same endpoint's interfaces, got {added:?}"
    );

    let case = "an UpdateRestApi that takes the endpoint away";
    update_api(
        &gateway,
        &unassociated,
        case,
        json!([{
            "op": "remove",
            "path": "/endpointConfiguration/vpcEndpointIds",
            "value": endpoint,
        }]),
    )
    .await;
    assert_nonexistent(
        &gateway,
        case,
        &endpoint_specific_name(&unassociated, &endpoint),
    );
}
