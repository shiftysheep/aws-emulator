// SPDX-License-Identifier: CC0-1.0

//! Which TAG KEYS `CreateInstanceConnectEndpoint` admits, by WHO is asking.
//!
//! The rule under test: **the reserved `aws:` namespace is a rule about a CALLER's request —
//! "Do not use the `aws:` prefix … it is reserved for AWS use" — so a client's create carrying
//! such a key is refused, while a create reached over this emulator's own in-process callback
//! sets them, because the service provisioning the endpoint for a caller is what puts those
//! tags on what it provisions.** It is the same allowance `CreateTags` makes on that path, and
//! the same one this service's Client VPN and transit-gateway attachment creates make.
//!
//! The in-process half of it is a CloudFormation stack declaring an
//! `AWS::EC2::InstanceConnectEndpoint`, which needs that crate mounted beside this one, so it
//! lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_ec2_and_service_catalog_resources.rs`).
//! This suite pins the CLIENT half: the refusal that must still stand, and the ordinary keys
//! that must still reach the endpoint.
//!
//! The rows differ along what the key is: the reserved prefix on its own and inside a longer
//! key, beside the ordinary keys the same request form carries.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, tag_specification};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The error code EC2 refuses a tag payload it cannot accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The resource type a `TagSpecification` of this create may name.
const RESOURCE_TYPE: &str = "instance-connect-endpoint";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// The emulator and the subnet an endpoint is created into: one VPC with one subnet, both made
/// through that service's own calls.
async fn network() -> (MultiServiceRouter, String) {
    let (router, _engine) = super::ec2_query::emulator();
    let (status, body) = call(
        &router,
        REGION,
        "CreateVpc",
        &[p("CidrBlock", "10.30.0.0/16")],
    )
    .await;
    assert_eq!(status, 200, "expected the VPC to be created, got {body}");
    let vpc_id = element(&body, "vpcId").expect("the create reports the VPC it minted");
    let (status, body) = call(
        &router,
        REGION,
        "CreateSubnet",
        &[p("VpcId", vpc_id), p("CidrBlock", "10.30.1.0/24")],
    )
    .await;
    assert_eq!(status, 200, "expected the subnet to be created, got {body}");
    let subnet_id = element(&body, "subnetId").expect("the create reports the subnet it minted");
    (router, subnet_id)
}

#[tokio::test]
async fn a_clients_create_is_refused_a_tag_key_in_the_reserved_namespace() {
    // The rows differ along where the reserved prefix sits and which key carries it: the three
    // keys CloudFormation itself records, and the bare prefix.
    let reserved: &[(&str, &str)] = &[
        ("the stack-name tag", "aws:cloudformation:stack-name"),
        ("the logical-id tag", "aws:cloudformation:logical-id"),
        ("another service's reserved key", "aws:ec2:fleet-id"),
        ("the bare prefix", "aws:"),
    ];
    for (case, key) in reserved {
        let (router, subnet_id) = network().await;
        let mut params = vec![p("SubnetId", subnet_id)];
        params.extend(tag_specification(RESOURCE_TYPE, &[(key, "anything")]));
        let (status, body) = call(
            &router,
            REGION,
            "CreateInstanceConnectEndpoint",
            &params,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a client's create to be refused the reserved key {key:?}, \
             got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
        );
        assert!(
            error_message(&body).contains(key),
            "case {case:?}: expected the refusal to name the key {key:?}, got {body}"
        );
        // ...and nothing was created for the refused request.
        let (status, listed) = call(
            &router,
            REGION,
            "DescribeInstanceConnectEndpoints",
            &[],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the describe, got {status} with {listed}"
        );
        assert!(
            element(&listed, "instanceConnectEndpointId").is_none(),
            "case {case:?}: expected the refused create to have stored nothing, got {listed}"
        );
    }
}

#[tokio::test]
async fn a_clients_create_keeps_the_ordinary_keys_it_carries() {
    // The rows differ along the key's shape: an ordinary name, one that merely CONTAINS the
    // reserved word without the prefix, and one whose prefix is a different namespace.
    let admitted: &[(&str, &str)] = &[
        ("an ordinary name", "Name"),
        ("the reserved word inside the key", "team:aws:owner"),
        ("another prefix altogether", "mycompany:cost-centre"),
    ];
    for (case, key) in admitted {
        let (router, subnet_id) = network().await;
        let mut params = vec![p("SubnetId", subnet_id)];
        params.extend(tag_specification(RESOURCE_TYPE, &[(key, "bastion")]));
        let (status, body) = call(
            &router,
            REGION,
            "CreateInstanceConnectEndpoint",
            &params,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to admit the key {key:?}, got {status} with \
             {body}"
        );
        let id = element(&body, "instanceConnectEndpointId")
            .unwrap_or_else(|| panic!("case {case:?}: no endpoint id in {body}"));
        let (status, listed) = call(
            &router,
            REGION,
            "DescribeInstanceConnectEndpoints",
            &[p("InstanceConnectEndpointId.1", id.clone())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the describe, got {status} with {listed}"
        );
        assert!(
            listed.contains(&format!("<key>{key}</key>")) && listed.contains("<value>bastion</value>"),
            "case {case:?}: expected the endpoint to carry the declared tag, got {listed}"
        );
    }
}

/// The reserved namespace is read ONE way for this service, so the create and `CreateTags`
/// cannot disagree about which keys a client may set.
#[tokio::test]
async fn create_tags_refuses_exactly_the_keys_the_create_refuses() {
    let (router, subnet_id) = network().await;
    let (status, body) = call(
        &router,
        REGION,
        "CreateInstanceConnectEndpoint",
        &[p("SubnetId", subnet_id)],
    )
    .await;
    assert_eq!(status, 200, "expected the endpoint to be created, got {body}");
    let id = element(&body, "instanceConnectEndpointId").expect("the create reports the id");
    let rows: &[(&str, &str, u16)] = &[
        ("a reserved key", "aws:cloudformation:stack-name", 400),
        ("an ordinary key", "Name", 200),
    ];
    for (case, key, expected) in rows {
        let (status, body) = call(
            &router,
            REGION,
            "CreateTags",
            &[
                p("ResourceId.1", id.clone()),
                p("Tag.1.Key", *key),
                p("Tag.1.Value", "anything"),
            ],
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected HTTP {expected} from CreateTags for {key:?}, got {status} \
             with {body}"
        );
    }
}
