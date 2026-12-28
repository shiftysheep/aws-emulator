// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for two identity rules of this service.
//!
//! 1. Every id Route 53 Resolver mints is its resource kind's prefix followed by
//!    the lower-case hex digits AWS mints for THAT kind: a Resolver endpoint id,
//!    and the ids of the resources that point at one, carry
//!    [`MINTED_ID_HEX_DIGITS`] of them — the width the model itself states for
//!    the one AWS id it constrains, the Outpost id inside `OutpostArn`'s pattern
//!    (`op-[a-f0-9]{17}`) — a DNS Firewall id carries
//!    [`FIREWALL_ID_HEX_DIGITS`], the width of the ids DNS Firewall publishes its
//!    own managed domain lists under, and a configuration id carries
//!    [`CONFIGURATION_ID_HEX_DIGITS`]. An ARN the service builds over an id
//!    carries that same id in its resource field. So a client that validates
//!    AWS's id shape, or builds an ARN from it, accepts what this emulator mints.
//!
//! 2. A member the model documents as the ID of a resource is not satisfied by
//!    an Amazon Resource Name naming that resource: an ARN is no ID, so it is
//!    refused as the bad ARGUMENT it is — with `InvalidParameterException` and
//!    the service's sentence for it — before the resource is resolved against the
//!    account's inventory, and nothing is written.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`], and the rule and endpoint fixtures the ones in
//! [`super::resolver_rule_deletion`].

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    CONFIGURATION_ID_HEX_DIGITS, DNSSEC_STATUS_DISABLED, FIREWALL_ID_HEX_DIGITS,
    MINTED_ID_HEX_DIGITS,
};

use super::harness::{
    call_tracing, emulator, error_type, ok, string_member, traced_message, tracing_chain, Emulator,
    ACCOUNT, REGION,
};
use super::resolver_rule_deletion::{associate, forward_rule, outbound_endpoint};

/// The sentence a per-VPC configuration operation refuses a `ResourceId` that is
/// no resource ID with, before the trace clause it closes with, from the recorded
/// `InvalidParameterException` of `UpdateResolverDnssecConfig`: it carries no
/// service error code and no part of the request, because the fault is the FORM
/// of the value.
const INVALID_RESOURCE_ID: &str = "The ID of the resource is invalid.";

/// Assert `id` is `prefix` followed by exactly `digits` lower-case hex digits,
/// and that it still satisfies `ResourceId`'s modelled length (1..64).
fn assert_minted_id(case: &str, id: &str, prefix: &str, digits: usize) {
    let hex = id.strip_prefix(prefix).unwrap_or_else(|| {
        panic!("case {case:?}: an id of this kind is minted as {prefix}<hex>, got {id:?}")
    });
    assert_eq!(
        hex.len(),
        digits,
        "case {case:?}: the id must carry {digits} hex digits after {prefix:?}, \
         got {id:?} with {} of them",
        hex.len()
    );
    assert!(
        hex.chars()
            .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase()),
        "case {case:?}: every digit after {prefix:?} must be lower-case hex, got {id:?}"
    );
    assert!(
        !id.is_empty() && id.len() <= 64,
        "case {case:?}: the id must satisfy ResourceId's length 1..64, got {id:?}"
    );
}

/// Create an INBOUND endpoint and return its `Id`.
async fn inbound_endpoint(router: &Emulator, creator: &str) -> String {
    router.hold_subnets(["subnet-00000000000000011", "subnet-00000000000000012"]);
    let created = ok(
        router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": creator,
            "Direction": "INBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": [
                {
                    "SubnetId": "subnet-00000000000000011",
                    "Ip": router.address_in_subnet("subnet-00000000000000011", 20),
                },
                {
                    "SubnetId": "subnet-00000000000000012",
                    "Ip": router.address_in_subnet("subnet-00000000000000012", 20),
                },
            ],
        }),
    )
    .await;
    string_member(
        created
            .get("ResolverEndpoint")
            .expect("the create answers a ResolverEndpoint"),
        "Id",
    )
}

/// Every resource this service mints an id for carries the id shape AWS mints
/// for its own KIND: the kind's prefix and the kind's hex width.
///
/// The table spans what the rule generalises over — the resource KIND, and so the
/// prefix, the width and the operation that mints the id: both endpoint
/// directions, an endpoint's own network interfaces, a Resolver rule, a
/// rule-to-VPC association, a query logging configuration and its VPC
/// association, the configurations a VPC has whether or not anything wrote to
/// them (its Resolver behavior configuration, reported by a read and by a write,
/// and its DNS Firewall configuration), and the DNS Firewall resources a create
/// and an associate mint.
/// Each id is also asserted to be unique across the kinds, so one counter
/// minting them all cannot collide.
#[tokio::test]
async fn every_minted_id_carries_the_services_id_shape() {
    let router = emulator();
    router.hold_query_log_destinations(["arn:aws:s3:::amzn-s3-demo-bucket-id-shape"]);

    let outbound = outbound_endpoint(&router, "id-shape-outbound").await;
    let inbound = inbound_endpoint(&router, "id-shape-inbound").await;
    let rule = forward_rule(&router, "id-shape-rule", "shape.example.com", &outbound).await;
    let rule_association = associate(&router, &rule, "vpc-00000000000000101").await;

    let created_config = ok(
        &router,
        "CreateResolverQueryLogConfig",
        json!({
            "CreatorRequestId": "id-shape-config",
            "Name": "id-shape-config",
            "DestinationArn": "arn:aws:s3:::amzn-s3-demo-bucket-id-shape",
        }),
    )
    .await;
    let created_config = created_config
        .get("ResolverQueryLogConfig")
        .expect("the create answers a ResolverQueryLogConfig");
    let config = string_member(created_config, "Id");
    let config_arn = string_member(created_config, "Arn");
    let config_association = string_member(
        ok(
            &router,
            "AssociateResolverQueryLogConfig",
            json!({
                "ResolverQueryLogConfigId": config.clone(),
                "ResourceId": "vpc-00000000000000101",
            }),
        )
        .await
        .get("ResolverQueryLogConfigAssociation")
        .expect("the associate answers a ResolverQueryLogConfigAssociation"),
        "Id",
    );
    let domain_list = string_member(
        ok(
            &router,
            "CreateFirewallDomainList",
            json!({ "CreatorRequestId": "id-shape-list", "Name": "id-shape-list" }),
        )
        .await
        .get("FirewallDomainList")
        .expect("the create answers a FirewallDomainList"),
        "Id",
    );
    let rule_group = string_member(
        ok(
            &router,
            "CreateFirewallRuleGroup",
            json!({ "CreatorRequestId": "id-shape-group", "Name": "id-shape-group" }),
        )
        .await
        .get("FirewallRuleGroup")
        .expect("the create answers a FirewallRuleGroup"),
        "Id",
    );
    let firewall_association = string_member(
        ok(
            &router,
            "AssociateFirewallRuleGroup",
            json!({
                "CreatorRequestId": "id-shape-frgassoc",
                "FirewallRuleGroupId": rule_group.clone(),
                "VpcId": "vpc-00000000000000101",
                "Priority": 101,
                "Name": "id-shape-frgassoc",
            }),
        )
        .await
        .get("FirewallRuleGroupAssociation")
        .expect("the associate answers a FirewallRuleGroupAssociation"),
        "Id",
    );

    // The configurations every VPC has carry ids of their own, reported by the
    // read and by the write that settles one.
    router.hold_vpcs(["vpc-00000000000000101"]);
    let resolver_config = string_member(
        ok(
            &router,
            "GetResolverConfig",
            json!({ "ResourceId": "vpc-00000000000000101" }),
        )
        .await
        .get("ResolverConfig")
        .expect("the read answers a ResolverConfig"),
        "Id",
    );
    let updated_resolver_config = string_member(
        ok(
            &router,
            "UpdateResolverConfig",
            json!({
                "ResourceId": "vpc-00000000000000101",
                "AutodefinedReverseFlag": "DISABLE",
            }),
        )
        .await
        .get("ResolverConfig")
        .expect("the update answers a ResolverConfig"),
        "Id",
    );
    assert_eq!(
        updated_resolver_config, resolver_config,
        "a VPC's Resolver configuration keeps one identity across the read and the write, \
         got {resolver_config:?} then {updated_resolver_config:?}"
    );
    let firewall_config = string_member(
        ok(
            &router,
            "GetFirewallConfig",
            json!({ "ResourceId": "vpc-00000000000000101" }),
        )
        .await
        .get("FirewallConfig")
        .expect("the read answers a FirewallConfig"),
        "Id",
    );

    // The addresses an endpoint answers on carry minted ids of their own.
    let addresses = ok(
        &router,
        "ListResolverEndpointIpAddresses",
        json!({ "ResolverEndpointId": outbound.clone() }),
    )
    .await;
    let ip_ids: Vec<String> = addresses
        .get("IpAddresses")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing answers an IpAddresses array, got {addresses}"))
        .iter()
        .map(|address| string_member(address, "IpId"))
        .collect();
    assert!(
        ip_ids.len() >= 2,
        "the endpoint answers on the addresses it was created with, got {addresses}"
    );

    // Each kind with the width AWS mints its ids at: a DNS Firewall id is as
    // wide as the ids the service publishes its own managed domain lists under
    // (`rslvr-fdl-fe17696f22a445f6` and its siblings), a configuration id as wide
    // as the ids AWS reports for a configuration, and an endpoint id and the ids
    // of the resources that point at one as wide as a Resolver endpoint's.
    let mut minted: Vec<(&str, String, usize)> = vec![
        (
            "an outbound Resolver endpoint",
            outbound.clone(),
            MINTED_ID_HEX_DIGITS,
        ),
        ("an inbound Resolver endpoint", inbound, MINTED_ID_HEX_DIGITS),
        ("a Resolver rule", rule, MINTED_ID_HEX_DIGITS),
        (
            "a rule-to-VPC association",
            rule_association,
            MINTED_ID_HEX_DIGITS,
        ),
        (
            "a query logging configuration",
            config.clone(),
            CONFIGURATION_ID_HEX_DIGITS,
        ),
        (
            "a query logging association",
            config_association,
            CONFIGURATION_ID_HEX_DIGITS,
        ),
        (
            "a VPC's Resolver configuration",
            resolver_config,
            CONFIGURATION_ID_HEX_DIGITS,
        ),
        (
            "a VPC's DNS Firewall configuration",
            firewall_config,
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a DNS Firewall domain list",
            domain_list,
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a DNS Firewall rule group",
            rule_group,
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a rule-group-to-VPC association",
            firewall_association,
            FIREWALL_ID_HEX_DIGITS,
        ),
    ];
    for (index, ip_id) in ip_ids.iter().enumerate() {
        minted.push((
            if index == 0 {
                "an endpoint network interface"
            } else {
                "a second endpoint network interface"
            },
            ip_id.clone(),
            MINTED_ID_HEX_DIGITS,
        ));
    }

    // The prefix each kind is minted under, from the id this service reports for
    // it; the assertion is on the digits that follow it.
    for (case, id, digits) in &minted {
        let prefix = {
            let boundary = id
                .rfind('-')
                .unwrap_or_else(|| panic!("case {case:?}: an id is <kind>-<hex>, got {id:?}"));
            id[..=boundary].to_string()
        };
        assert_minted_id(case, id, &prefix, *digits);
    }

    for (case, id, _) in &minted {
        let clashes = minted.iter().filter(|(_, other, _)| other == id).count();
        assert_eq!(
            clashes, 1,
            "case {case:?}: every minted id is its own, but {id:?} is reported for {clashes} \
             resources"
        );
    }

    // An ARN this service builds over a minted id carries that id verbatim in its
    // resource field, so the id shape is the ARN's shape too.
    assert_eq!(
        config_arn,
        format!("arn:aws:route53resolver:{REGION}:{ACCOUNT}:resolver-query-log-config/{config}"),
        "the configuration's Arn must carry its own Id in the resource field, got {config_arn:?}"
    );
}

/// A `ResourceId` that names the resource by its ARN instead of by its ID is
/// refused as an invalid parameter, by the read and by the write alike, and the
/// write leaves the configuration of the bare id exactly as it was.
///
/// The table spans what the rule generalises over — the FORM of the ARN, which is
/// what makes a value no ID: the VPC ARN AWS writes for the resource these
/// operations configure, the same ARN in another partition and Region, a
/// partition-global and account-less ARN, an ARN of another vendor entirely, and
/// one whose resource field carries colons rather than a slash. A bare id, in
/// every form the member's modelled length admits, is still served.
#[tokio::test]
async fn a_resource_id_named_by_arn_is_refused_as_an_invalid_parameter() {
    let router = emulator();
    let vpc = "vpc-00000000000000201";
    router.hold_vpcs([vpc]);

    let arns: Vec<(&str, String)> = vec![
        (
            "the VPC ARN of the resource being configured",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:vpc/{vpc}"),
        ),
        (
            "the same VPC in another partition and Region",
            format!("arn:aws-us-gov:ec2:us-gov-west-1:{ACCOUNT}:vpc/vpc-1a2b3c4d"),
        ),
        (
            "a partition-global, account-less ARN",
            "arn:aws:s3:::amzn-s3-demo-bucket".to_string(),
        ),
        (
            "an ARN of another vendor",
            format!("arn:aws:sqs:{REGION}:{ACCOUNT}:queries"),
        ),
        (
            "an ARN whose resource field carries colons",
            format!("arn:aws:logs:{REGION}:{ACCOUNT}:log-group:/queries:*"),
        ),
    ];

    // Every ARN row stays inside `ResourceId`'s modelled 1..64 length, so what
    // refuses it is the handler reading the value as no ID and not the boundary
    // reading it as too long.
    for (case, arn) in &arns {
        assert!(
            arn.len() <= 64,
            "case {case:?}: the row must reach the handler, but {arn:?} is {} characters",
            arn.len()
        );
    }

    for (index, (case, arn)) in arns.iter().enumerate() {
        // The refusals of this slice close with the trace clause of the request,
        // so each row sends a chain of its own and the clause is asserted to
        // carry that request's root.
        let (header, root) = tracing_chain(index.try_into().unwrap_or_default());
        for operation in ["GetResolverDnssecConfig", "UpdateResolverDnssecConfig"] {
            let mut request = json!({ "ResourceId": arn });
            if operation == "UpdateResolverDnssecConfig" {
                request["Validation"] = json!("ENABLE");
            }
            let (status, body) = call_tracing(&router, operation, request, Some(&header)).await;
            assert_eq!(
                status, 400,
                "case {case:?}/{operation}: an ARN is no resource ID and must be refused, \
                 got {status}: {body}"
            );
            assert!(
                error_type(&body).contains("InvalidParameterException"),
                "case {case:?}/{operation}: the refusal must name InvalidParameterException, \
                 got {body}"
            );
            let message = string_member(&body, "Message");
            let (stated, trace) = traced_message(&message).unwrap_or_else(|| {
                panic!("case {case:?}/{operation}: the refusal must close with its trace clause, got {body}")
            });
            assert_eq!(
                stated, INVALID_RESOURCE_ID,
                "case {case:?}/{operation}: the refusal must state {INVALID_RESOURCE_ID:?}, \
                 got {body}"
            );
            assert_eq!(
                trace, root,
                "case {case:?}/{operation}: the clause must carry this request's own trace id, \
                 got {body}"
            );
            assert!(
                body.get("ResolverDNSSECConfig").is_none(),
                "case {case:?}/{operation}: a refusal carries no configuration, got {body}"
            );
        }

        // The refusal wrote nothing: the configuration of the VPC the ARN names
        // is still the one every VPC starts at.
        let read = ok(
            &router,
            "GetResolverDnssecConfig",
            json!({ "ResourceId": vpc }),
        )
        .await;
        let reported = read
            .get("ResolverDNSSECConfig")
            .unwrap_or_else(|| panic!("case {case:?}: the read answers a configuration, got {read}"));
        assert_eq!(
            string_member(reported, "ValidationStatus"),
            DNSSEC_STATUS_DISABLED,
            "case {case:?}: a refused update must leave the configuration as it was, got {read}"
        );
    }

    // The refusal is about the FORM of the value: a bare id the account holds is
    // served, at both ends of the member's modelled 1..64 length.
    for (case, resource_id) in [
        ("the 17-hex-digit VPC id", vpc.to_string()),
        ("one character, the modelled minimum", "v".to_string()),
        (
            "64 characters, the modelled maximum",
            format!("vpc-{}", "2".repeat(60)),
        ),
    ] {
        router.hold_vpcs([resource_id.clone()]);
        let served = ok(
            &router,
            "GetResolverDnssecConfig",
            json!({ "ResourceId": resource_id }),
        )
        .await;
        assert_eq!(
            string_member(
                served
                    .get("ResolverDNSSECConfig")
                    .unwrap_or_else(|| panic!("case {case:?}: the read answers a configuration, \
                                               got {served}")),
                "ResourceId"
            ),
            resource_id,
            "case {case:?}: a bare id must be served, got {served}"
        );
    }
}
