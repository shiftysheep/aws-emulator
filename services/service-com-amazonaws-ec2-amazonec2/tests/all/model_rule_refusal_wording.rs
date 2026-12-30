// SPDX-License-Identifier: CC0-1.0

//! The WORDING of a refusal the MODEL's own rules produce, driven over the wire the service
//! actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST carrying
//! `Action=<operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: a request value the model's own rules refuse — a word outside a
//! member's enum catalog, a string outside its `@length` or `@pattern`, a number outside its
//! `@range` — is answered with the error code and the sentence EC2 words for THAT PARAMETER,
//! the same answer the handler that resolves the member gives, and never with the framework's
//! generic validation clause (`ValidationError` over `<n> validation error(s) detected: …`).
//! EC2 declares no error shapes at all, so the `<Code>` is the whole contract a client can
//! branch on, and a model-constraint code is not part of it.
//!
//! One test per refusal FAMILY, and every row of a table is a distinct input along what the
//! family generalises over — which member carried the value, which operation answered, and how
//! the value is outside the member's rule (outside its catalog, past its length, outside its
//! pattern, past either end of its range, too many entries for its list).
//!
//! The sentences are spelled out here as literals rather than read from `ec2::state`: a suite
//! that imported the service's own constant would pass by agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message};
use super::wire::{Param, param};

/// The Region every call here is signed for. Nothing in these refusals is Region-scoped; the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// EC2's code for a request member whose value the operation cannot take.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The emulator the tests drive, as [`super::ec2_query::emulator`] builds it.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// The refusal `action` answers for `params`, asserted to be HTTP 400 `code` carrying exactly
/// `message`.
async fn assert_refusal(case: &str, action: &str, params: &[Param], code: &str, message: &str) {
    let router = emulator();
    let (status, body) = super::ec2_query::call(&router, REGION, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, code,
        "case {case:?}: expected the code {code:?} from {action}, got {answered_code:?} in {body}"
    );
    let answered = error_message(&body);
    assert_eq!(
        answered, message,
        "case {case:?}: expected the message {message:?} from {action}, got {answered:?}"
    );
}

/// The members a `CreateApplicationStatusCheck` needs beside the one a row is about, so that
/// member is the only thing left at fault — each left out when the row carries it itself.
fn application_status_check(extra: &[(&str, &str)]) -> Vec<Param> {
    let mut params: Vec<Param> = [("Protocol", "http"), ("Port", "80")]
        .into_iter()
        .filter(|(name, _)| !extra.iter().any(|(given, _)| given == name))
        .map(|(name, value)| param(name, value))
        .collect();
    params.extend(extra.iter().map(|(name, value)| param(name, value)));
    params
}

/// RULE: every word-valued member of the application status check surface refuses a value
/// outside its own catalog with that surface's one sentence — `Invalid value '<value>' for
/// parameter <Member>. Allowed values: [<words>].` — naming the member as the API spells it and
/// the words the member publishes.
///
/// The rows span the four members of the surface that take a word, the sizes of their catalogs
/// (one word, two words) and the ways a value is outside one: another word of the API, a word
/// of a neighbouring catalog, a near-miss spelling and free text.
#[tokio::test]
async fn every_word_valued_member_of_a_status_check_states_the_words_it_publishes() {
    // (the member, the value outside its catalog, the words EC2 offers for it)
    let rows: [(&str, &str, &str); 8] = [
        ("Aggregation", "partial", "included, excluded"),
        ("Aggregation", "include", "included, excluded"),
        ("IpScope", "public", "private"),
        ("IpScope", "privately", "private"),
        ("IpVersion", "ipv5", "ipv4, ipv6"),
        ("IpVersion", "dualstack", "ipv4, ipv6"),
        ("Protocol", "ftp", "http, https"),
        ("Protocol", "http2", "http, https"),
    ];

    for (member, value, offered) in rows {
        let case = format!("CreateApplicationStatusCheck with {member}={value:?}");
        assert_refusal(
            &case,
            "CreateApplicationStatusCheck",
            &application_status_check(&[(member, value)]),
            INVALID_PARAMETER_VALUE,
            &format!("Invalid value '{value}' for parameter {member}. Allowed values: [{offered}]."),
        )
        .await;
    }
}

/// RULE: a member whose catalog EC2 states in its OWN sentence is refused in that sentence,
/// under the code EC2 publishes for it — never as a validation clause over the modelled value
/// set.
///
/// One row per such member, each a different operation, a different code and a different shape
/// of sentence: the type of a secondary network (whose sentence offers the one type AWS
/// accepts), the source a multi-volume snapshot copies tags from (whose catalog holds one word,
/// stated as that word), the DNS records a VPC endpoint publishes (answered under EC2's own
/// `InvalidDnsRecordIpType`), the unit a supportability score is asked in, and the dimension a
/// capacity report is narrowed by (whose sentence states no value set at all).
#[tokio::test]
async fn a_member_with_its_own_recorded_sentence_is_refused_in_it() {
    // (the case, the operation, its parameters, the code, the sentence)
    let rows: Vec<(&str, &str, Vec<Param>, &str, String)> = vec![
        (
            "a secondary network type outside the catalog",
            "CreateSecondaryNetwork",
            vec![param("NetworkType", "efa"), param("Ipv4CidrBlock", "10.0.0.0/16")],
            INVALID_PARAMETER_VALUE,
            "Invalid secondary network type efa. The secondary network type must be one of the \
             following: [rdma]"
                .to_string(),
        ),
        (
            "a secondary network type differing from one of them in case alone",
            "CreateSecondaryNetwork",
            vec![param("NetworkType", "RDMA"), param("Ipv4CidrBlock", "10.0.0.0/16")],
            INVALID_PARAMETER_VALUE,
            "Invalid secondary network type RDMA. The secondary network type must be one of the \
             following: [rdma]"
                .to_string(),
        ),
        (
            "a tag source other than the one word the catalog holds",
            "CreateSnapshots",
            vec![
                param("InstanceSpecification.InstanceId", "i-0123456789abcdef0"),
                param("CopyTagsFromSource", "snapshot"),
            ],
            INVALID_PARAMETER_VALUE,
            "CopyTagsFromSource parameter must be volume.".to_string(),
        ),
        (
            "an empty tag source",
            "CreateSnapshots",
            vec![
                param("InstanceSpecification.InstanceId", "i-0123456789abcdef0"),
                param("CopyTagsFromSource", "instance"),
            ],
            INVALID_PARAMETER_VALUE,
            "CopyTagsFromSource parameter must be volume.".to_string(),
        ),
        (
            "a DNS record type outside the catalog",
            "CreateVpcEndpoint",
            vec![
                param("VpcId", "vpc-0123456789abcdef0"),
                param("ServiceName", "com.amazonaws.us-west-2.s3"),
                param("DnsOptions.DnsRecordIpType", "ipv7"),
            ],
            "InvalidDnsRecordIpType",
            "Unrecognized VPC Endpoint Dns Record IP Type ipv7, expected one of [ipv4, ipv6, \
             dualstack, service-defined]"
                .to_string(),
        ),
        (
            "a DNS record type naming an address family the endpoint member spells differently",
            "CreateVpcEndpoint",
            vec![
                param("VpcId", "vpc-0123456789abcdef0"),
                param("ServiceName", "com.amazonaws.us-west-2.s3"),
                param("DnsOptions.DnsRecordIpType", "dual-stack"),
            ],
            "InvalidDnsRecordIpType",
            "Unrecognized VPC Endpoint Dns Record IP Type dual-stack, expected one of [ipv4, \
             ipv6, dualstack, service-defined]"
                .to_string(),
        ),
        (
            "a capacity unit outside the catalog",
            "GetCapacityManagerSupportabilityScores",
            vec![
                param("MarketType", "on-demand"),
                param("CapacityAmount", "4"),
                param("CapacityUnit", "cores"),
                param("CapacityAvailabilityZoneId.1", "usw2-az1"),
            ],
            INVALID_PARAMETER_VALUE,
            "The value 'cores' for CapacityUnit isn't valid. Valid values: vcpus, instances."
                .to_string(),
        ),
        (
            "a capacity unit in the plural of the other word",
            "GetCapacityManagerSupportabilityScores",
            vec![
                param("MarketType", "spot"),
                param("CapacityAmount", "1"),
                param("CapacityUnit", "instance"),
                param("CapacityAvailabilityZoneId.1", "usw2-az2"),
            ],
            INVALID_PARAMETER_VALUE,
            "The value 'instance' for CapacityUnit isn't valid. Valid values: vcpus, instances."
                .to_string(),
        ),
        (
            "a report narrowed by a dimension outside the catalog",
            "GetCapacityManagerMetricData",
            metric_data(&[("FilterBy.1.DimensionCondition.Dimension", "instance-size")]),
            INVALID_PARAMETER_VALUE,
            "The FilterBy dimension(s) 'instance-size' aren't valid.".to_string(),
        ),
        (
            "a report narrowed by a dimension of another surface",
            "GetCapacityManagerMetricData",
            metric_data(&[("FilterBy.1.DimensionCondition.Dimension", "region")]),
            INVALID_PARAMETER_VALUE,
            "The FilterBy dimension(s) 'region' aren't valid.".to_string(),
        ),
    ];

    for (case, action, params, code, message) in rows {
        assert_refusal(case, action, &params, code, &message).await;
    }
}

/// The members a `GetCapacityManagerMetricData` needs beside the one a row is about: the
/// metrics, the window and the granularity it reports over.
fn metric_data(extra: &[(&str, &str)]) -> Vec<Param> {
    let mut params = vec![
        param("MetricName.1", "reservation-total-count"),
        param("StartTime", "2026-01-01T00:00:00Z"),
        param("EndTime", "2026-01-02T00:00:00Z"),
        param("Period", "3600"),
    ];
    params.extend(extra.iter().map(|(name, value)| param(name, value)));
    params
}

/// RULE: a value outside the form a flex cost allocation policy ID takes — the `@length` of
/// 22..22 and the `@pattern` `^fcap-[a-f0-9]{17}$`, which are two readings of ONE rule — is
/// refused with EC2's own id-malformed code for that resource and the sentence it words for it,
/// which is what the handler answers for an id this service could never have issued.
///
/// The rows span the ways a value is no policy id: too short, too long, the right width under
/// another prefix, the right width with a digit outside the pattern's alphabet, and the right
/// width in upper case.
#[tokio::test]
async fn a_value_that_is_no_policy_id_is_refused_as_a_malformed_id() {
    let values = [
        "fcap-0123",
        "fcap-0123456789abcdef012345",
        "fcapx-0123456789abcdef0",
        "fcap-0123456789abcdefg",
        "fcap-0123456789ABCDEF0",
    ];

    for value in values {
        let case = format!("AssociateNetworkingFlexCostAllocationPolicy with FcaPolicyId={value:?}");
        assert_refusal(
            &case,
            "AssociateNetworkingFlexCostAllocationPolicy",
            &[
                param("FcaPolicyId", value),
                param("NetworkResourceIds.1", "nat-0123456789abcdef0"),
            ],
            "InvalidFlexCostAllocationPolicyID.Malformed",
            &format!("Invalid flex-cost-allocation-policy id: {value}"),
        )
        .await;
    }
}

/// RULE: a member INSIDE a flex cost allocation policy document whose own modelled rule the
/// request broke is refused as that DOCUMENT — `Value for parameter '<Document>' is not valid.
/// Reason: <rule>` — which is how the handler that reads a document refuses every other rule it
/// holds one to.
///
/// The rows span the three documents a request can carry (one per network resource type) and
/// the counts outside the one value the reporting granularity admits: none at all, two words,
/// and more words than any document publishes.
#[tokio::test]
async fn a_document_member_outside_its_published_count_is_refused_as_that_document() {
    // (the network resource type, the member its document arrives under)
    let documents: [(&str, &str); 3] = [
        ("natgw", "NatFcaPolicyDocument"),
        ("ec2", "InstanceFcaPolicyDocument"),
        ("pcx", "PcxFcaPolicyDocument"),
    ];
    // (the case, the granularities the request carries — each a word that resource type's own
    // document publishes, so nothing but the COUNT is at fault)
    let counts: [(&str, &[&str]); 3] = [
        ("no reporting granularity at all", &[]),
        ("two reporting granularities", &["vpc", "subnet"]),
        (
            "more reporting granularities than any document publishes",
            &["vpc", "subnet", "account", "eni"],
        ),
    ];

    for (resource_type, member) in documents {
        for (count_case, granularities) in counts {
            let case = format!("{count_case} on a {resource_type} policy");
            let mut params = vec![
                param("NetworkResourceType", resource_type),
                param(&format!("{member}.Dimensions.1"), "data-transfer"),
            ];
            for (index, word) in granularities.iter().enumerate() {
                params.push(param(
                    &format!("{member}.ReportingGranularity.{}", index + 1),
                    word,
                ));
            }
            assert_refusal(
                &case,
                "CreateNetworkingFlexCostAllocationPolicy",
                &params,
                INVALID_PARAMETER_VALUE,
                &format!(
                    "Value for parameter '{member}' is not valid. Reason: reportingGranularity \
                     is required and must contain exactly one value"
                ),
            )
            .await;
        }
    }
}

/// One row of the table: the parameters the request states for the member it is about, the
/// member the sentence must name, and the value it must state for it.
type PathMemberRow = (
    &'static [(&'static str, &'static str)],
    &'static str,
    &'static str,
);

/// RULE: every member of a Reachability Analyzer path whose value is outside the rule its own
/// modelled shape publishes is refused in that surface's one sentence — `<Member> (<value>) is
/// not valid`, with the member named as the REQUEST paths it — rather than as a model-constraint
/// clause about the bound it missed.
///
/// WHICH member the sentence names is the member the request carried the value as part of: a
/// port range a filter scopes an end by is a structure of two ends, so a port of one is an
/// ENDPOINT of the range rather than a parameter of its own, and the sentence names the range and
/// states the whole of it — `FilterPortRange(fromPort=<from>, toPort=<to>)` — including the end
/// that is inside the published bound. The path's own destination port is a port of the request
/// and is named as itself.
///
/// The rows span the kinds of member that rule covers and the ways a value is outside it: the
/// protocol the path is analyzed for (outside its catalog), the port its destination is reached
/// on (past either end of the published range), and the ports either filter scopes an end by
/// (each bound of each range, past either end of that range), which the request paths through
/// the filter they sit in.
#[tokio::test]
async fn every_member_of_a_path_states_the_surfaces_own_sentence() {
    // (the parameters the row states, the member the sentence names, the value it states)
    let rows: [PathMemberRow; 7] = [
        (&[("Protocol", "icmp")], "Protocol", "icmp"),
        (&[("DestinationPort", "65536")], "DestinationPort", "65536"),
        (&[("DestinationPort", "-1")], "DestinationPort", "-1"),
        (
            &[
                ("FilterAtSource.SourcePortRange.FromPort", "70000"),
                ("FilterAtSource.SourcePortRange.ToPort", "70010"),
            ],
            "FilterAtSource.SourcePortRange",
            "FilterPortRange(fromPort=70000, toPort=70010)",
        ),
        (
            &[
                ("FilterAtSource.DestinationPortRange.FromPort", "1024"),
                ("FilterAtSource.DestinationPortRange.ToPort", "65536"),
            ],
            "FilterAtSource.DestinationPortRange",
            "FilterPortRange(fromPort=1024, toPort=65536)",
        ),
        (
            &[
                ("FilterAtDestination.SourcePortRange.FromPort", "0"),
                ("FilterAtDestination.SourcePortRange.ToPort", "-2"),
            ],
            "FilterAtDestination.SourcePortRange",
            "FilterPortRange(fromPort=0, toPort=-2)",
        ),
        (
            &[(
                "FilterAtDestination.DestinationPortRange.FromPort",
                "99999",
            )],
            "FilterAtDestination.DestinationPortRange",
            "FilterPortRange(fromPort=99999, toPort=null)",
        ),
    ];

    for (stated, member, value) in rows {
        let case = format!("CreateNetworkInsightsPath with {stated:?}");
        let mut params = vec![
            param("ClientToken", "token-for-a-refused-path"),
            param("Source", "eni-0123456789abcdef0"),
            param("Destination", "eni-0fedcba9876543210"),
        ];
        params.extend(stated.iter().map(|(name, stated)| param(name, stated)));
        // Every row but the protocol row carries a protocol the catalog publishes, so the member
        // the row is about is the only one left at fault.
        if !stated.iter().any(|(name, _)| *name == "Protocol") {
            params.push(param("Protocol", "tcp"));
        }
        assert_refusal(
            &case,
            "CreateNetworkInsightsPath",
            &params,
            INVALID_PARAMETER_VALUE,
            &format!("{member} ({value}) is not valid"),
        )
        .await;
    }
}
