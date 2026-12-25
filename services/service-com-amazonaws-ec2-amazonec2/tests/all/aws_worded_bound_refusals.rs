// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the SENTENCES EC2 refuses a request that broke one of its published
//! bounds or combination rules with, driven over the wire the service actually speaks
//! (`ec2Query`) through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test, one class per test below: a refusal's MESSAGE is part of the contract,
//! so each class answers EC2's own sentence — its fixed text exactly, with the variable parts
//! taken from the REQUEST (the text a bound was broken by, the parameters a request combined)
//! and from the emulator's own STATE (the range a reservation has to sit inside), and nothing
//! else:
//!
//! 1. A TAG KEY OR VALUE PAST ITS PUBLISHED LENGTH: `Value ( <text> ) for parameter
//!    <key|value> is invalid. Tag <key|value> exceeds the maximum length of <bound>
//!    characters`, and the length AT the bound is served.
//! 2. A TAG WRITE PAST THE TAGS A RESOURCE HOLDS: `The resultant tag set must not have more
//!    than <maximum> user tags.`, whichever resource and whichever call wrote the tags.
//! 3. A KEY PAIR NAME PAST ITS PUBLISHED LENGTH: `Value for parameter KeyName is invalid.
//!    Length exceeds maximum of <bound>.`, from every call that takes a name.
//! 4. TWO PARAMETERS THAT CANNOT BE GIVEN TOGETHER: `The parameter <first> cannot be used with
//!    the parameter <second>`, naming both as the wire spells them.
//! 5. A RANGE THAT IS NO CIDR BLOCK, given to a network ACL entry's IPv6 member: `CIDR block
//!    <range> is malformed`.
//! 6. A SUBNET CIDR RESERVATION OUTSIDE THE SUBNET: `Reservation CIDR should within subnet
//!    CIDR block <the subnet's own block>`.
//!
//! Every table row is a distinct input along what each rule generalises over — the length, the
//! character width (a multi-byte character counts once), which half of a tag, which resource
//! kind, which call, which address family, which subnet — so the one case a recording happens
//! to contain is one row among many rather than the specification.

use std::sync::Arc;

use ec2::state::{tag_limit_exceeded_message, MAX_TAGS_PER_RESOURCE, MAX_TAG_KEY_CHARS,
    MAX_TAG_VALUE_CHARS, MAX_KEY_PAIR_NAME_CHARS};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The emulator the tests drive: the router and the engine whose store the handlers read.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// A VPC with `cidr_block`, as its id.
async fn create_vpc(case: &str, router: &MultiServiceRouter, cidr_block: &str) -> String {
    let body = ok(case, router, "CreateVpc", &[param("CidrBlock", cidr_block)]).await;
    member(case, &body, "vpcId")
}

/// A subnet of `vpc_id` with `cidr_block`, as its id.
async fn create_subnet(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    cidr_block: &str,
) -> String {
    let body = ok(
        case,
        router,
        "CreateSubnet",
        &[param("VpcId", vpc_id), param("CidrBlock", cidr_block)],
    )
    .await;
    member(case, &body, "subnetId")
}

/// The form fields of a `CreateTags` call naming one resource and the `tags` given.
fn tag_params(resource_id: &str, tags: &[(String, String)]) -> Vec<Param> {
    let mut params = vec![param("ResourceId.1", resource_id)];
    for (index, (key, value)) in tags.iter().enumerate() {
        params.push(param(&format!("Tag.{}.Key", index + 1), key));
        params.push(param(&format!("Tag.{}.Value", index + 1), value));
    }
    params
}

/// The text a refusal about over-long tag text names: its leading `bound + 1` characters, which
/// is the whole of a value that is exactly one past the bound.
fn echoed(text: &str, bound: usize) -> String {
    text.chars().take(bound + 1).collect()
}

/// RULE 1: a tag key or value is served up to its published length and refused one character
/// past it, in EC2's own sentence naming the parameter, the text the request sent and the bound.
///
/// The rows differ along which half of the tag carries the text, how far past the bound it is,
/// and whether its characters are single- or multi-byte: the bound is on CHARACTERS, so a
/// multi-byte key AT the bound is served and one character past it is refused whatever its
/// byte count.
#[tokio::test]
async fn tag_text_is_served_to_its_published_length_and_refused_past_it() {
    let (router, _engine) = emulator();
    let vpc_id = create_vpc("the fixture", &router, "10.90.0.0/16").await;

    // (case, key, value) — each served, so the bound itself is a length EC2 stores.
    let served: Vec<(String, String, String)> = vec![
        ("one character".to_string(), "k".to_string(), String::new()),
        (
            format!("a key of {MAX_TAG_KEY_CHARS} characters"),
            "k".repeat(MAX_TAG_KEY_CHARS),
            "at the key bound".to_string(),
        ),
        (
            format!("a multi-byte key of {MAX_TAG_KEY_CHARS} characters"),
            "é".repeat(MAX_TAG_KEY_CHARS),
            "a multi-byte key at the bound".to_string(),
        ),
        (
            format!("a value of {MAX_TAG_VALUE_CHARS} characters"),
            "AtValueBound".to_string(),
            "v".repeat(MAX_TAG_VALUE_CHARS),
        ),
        (
            format!("a multi-byte value of {MAX_TAG_VALUE_CHARS} characters"),
            "AtMultiByteValueBound".to_string(),
            "€".repeat(MAX_TAG_VALUE_CHARS),
        ),
    ];
    for (case, key, value) in &served {
        ok(
            case,
            &router,
            "CreateTags",
            &tag_params(&vpc_id, &[(key.clone(), value.clone())]),
        )
        .await;
    }
    // Every length AT a bound is a length the store KEEPS, so the tags read back through the
    // report of this account's tags rather than only being answered 200.
    let reported = ok(
        "the served lengths",
        &router,
        "DescribeTags",
        &[
            param("Filter.1.Name", "resource-id"),
            param("Filter.1.Value.1", &vpc_id),
        ],
    )
    .await;
    for (case, key, _) in &served {
        assert!(
            reported.contains(key.as_str()),
            "case {case:?}: a tag inside the published lengths must read back, got {reported}"
        );
    }

    // One past each bound, and far past each bound: the sentence names the parameter that
    // carried the text, the text itself and the bound it broke.
    let over_long_key = "k".repeat(MAX_TAG_KEY_CHARS + 1);
    let far_over_long_key = "k".repeat(MAX_TAG_KEY_CHARS + 40);
    let multi_byte_key = "é".repeat(MAX_TAG_KEY_CHARS + 1);
    let over_long_value = "v".repeat(MAX_TAG_VALUE_CHARS + 1);
    let far_over_long_value = "v".repeat(MAX_TAG_VALUE_CHARS + 40);
    let multi_byte_value = "€".repeat(MAX_TAG_VALUE_CHARS + 1);
    // (case, key, value, the parameter the refusal names, the bound it states)
    let refused: Vec<(&str, &str, &str, &str, usize)> = vec![
        (
            "a key one character past its bound",
            over_long_key.as_str(),
            "v",
            "key",
            MAX_TAG_KEY_CHARS,
        ),
        (
            "a key far past its bound",
            far_over_long_key.as_str(),
            "v",
            "key",
            MAX_TAG_KEY_CHARS,
        ),
        (
            "a multi-byte key one character past its bound",
            multi_byte_key.as_str(),
            "v",
            "key",
            MAX_TAG_KEY_CHARS,
        ),
        (
            "a value one character past its bound",
            "PastValueBound",
            over_long_value.as_str(),
            "value",
            MAX_TAG_VALUE_CHARS,
        ),
        (
            "a value far past its bound",
            "FarPastValueBound",
            far_over_long_value.as_str(),
            "value",
            MAX_TAG_VALUE_CHARS,
        ),
        (
            "a multi-byte value one character past its bound",
            "PastMultiByteValueBound",
            multi_byte_value.as_str(),
            "value",
            MAX_TAG_VALUE_CHARS,
        ),
    ];
    for (case, key, value, parameter, bound) in refused {
        let text = if parameter == "key" { key } else { value };
        let expected = format!(
            "Value ( {echo} ) for parameter {parameter} is invalid. Tag {parameter} exceeds \
             the maximum length of {bound} characters",
            echo = echoed(text, bound),
        );
        let (status, body) = call(
            &router,
            "CreateTags",
            &tag_params(&vpc_id, &[(key.to_string(), value.to_string())]),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValue"),
            "case {case:?}: expected 400 InvalidParameterValue, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the sentence EC2 words for over-long tag text, got \
             {actual:?}",
            actual = error_message(&body)
        );

        // The same text through a CREATE's tag specification, which reads the tags through the
        // same shared validator, earns the same sentence.
        let (status, body) = call(
            &router,
            "CreateVpc",
            &[
                param("CidrBlock", "10.91.0.0/16"),
                param("TagSpecification.1.ResourceType", "vpc"),
                param("TagSpecification.1.Tag.1.Key", key),
                param("TagSpecification.1.Tag.1.Value", value),
            ],
        )
        .await;
        assert_eq!(
            (status, error_message(&body)),
            (400, expected),
            "case {case:?}: a create's tag specification must word it the same way, got {body}"
        );
    }
}

/// A probe mirroring the recorded flow: twenty tags written to one resource across several
/// calls, one key overwritten, then the whole set read back in one page and walked page by page.
#[tokio::test]
async fn twenty_tags_written_across_calls_read_back_whole() {
    let (router, _engine) = emulator();
    let vpc_id = create_vpc("the fixture", &router, "10.98.0.0/16").await;

    let tags: Vec<(String, String)> = (0..20)
        .map(|index| (format!("key-{index:02}"), format!("value-{index:02}")))
        .collect();
    for batch in tags.chunks(5) {
        ok("a batch of five", &router, "CreateTags", &tag_params(&vpc_id, batch)).await;
    }
    // One key overwritten, which replaces its value rather than adding a tag.
    ok(
        "an overwrite",
        &router,
        "CreateTags",
        &tag_params(
            &vpc_id,
            &[("key-00".to_string(), "overwritten".to_string())],
        ),
    )
    .await;

    let whole = ok(
        "the whole set",
        &router,
        "DescribeTags",
        &[
            param("Filter.1.Name", "resource-id"),
            param("Filter.1.Value.1", &vpc_id),
        ],
    )
    .await;
    let reported = super::ec2_query::elements(&whole, "key");
    assert_eq!(
        reported.len(),
        tags.len(),
        "expected all {} tags in one page, got {reported:?} in {whole}",
        tags.len()
    );

    // The resource's OWN describe reports the same set: a tag write lands on the resource, so
    // the report of the resource carries every tag the tag report does.
    let described = ok(
        "the resource's own describe",
        &router,
        "DescribeVpcs",
        &[param("VpcId.1", &vpc_id)],
    )
    .await;
    let on_the_resource = super::ec2_query::elements(&described, "key");
    assert_eq!(
        on_the_resource.len(),
        tags.len(),
        "expected the resource's own describe to carry all {} tags, got {on_the_resource:?} \
         in {described}",
        tags.len()
    );

    // The same twenty, spread five to a resource over four resources of different kinds, and
    // read back through ONE filter naming all four: a filter's values are OR'd, so the report
    // carries every resource's tags rather than the first value's.
    let subnet_id = create_subnet("the fixture", &router, &vpc_id, "10.98.1.0/24").await;
    let gateway = ok(
        "the fixture",
        &router,
        "CreateInternetGateway",
        &[],
    )
    .await;
    let gateway_id = member("the fixture", &gateway, "internetGatewayId");
    let table = ok(
        "the fixture",
        &router,
        "CreateRouteTable",
        &[param("VpcId", &vpc_id)],
    )
    .await;
    let table_id = member("the fixture", &table, "routeTableId");
    let spread = [
        subnet_id.as_str(),
        gateway_id.as_str(),
        table_id.as_str(),
    ];
    for resource_id in spread {
        ok(
            "five tags each",
            &router,
            "CreateTags",
            &tag_params(resource_id, &tags[..5]),
        )
        .await;
    }
    let mut params = vec![param("Filter.1.Name", "resource-id")];
    for (index, resource_id) in spread.iter().enumerate() {
        params.push(param(
            &format!("Filter.1.Value.{}", index + 1),
            resource_id,
        ));
    }
    let across = ok("every named resource", &router, "DescribeTags", &params).await;
    let reported = super::ec2_query::elements(&across, "key");
    assert_eq!(
        reported.len(),
        spread.len() * 5,
        "expected the tags of every resource the filter named, got {reported:?} in {across}"
    );

    // And ONE call naming every one of those resources tags each of them: "the IDs of the
    // resources" (`CreateTagsRequest$Resources`) is a list, so a request naming four resources
    // writes its tags onto all four rather than onto the first.
    let mut params = Vec::new();
    for (index, resource_id) in spread.iter().enumerate() {
        params.push(param(&format!("ResourceId.{}", index + 1), resource_id));
    }
    for (index, (key, value)) in tags[5..10].iter().enumerate() {
        params.push(param(&format!("Tag.{}.Key", index + 1), key));
        params.push(param(&format!("Tag.{}.Value", index + 1), value));
    }
    ok("one call naming every resource", &router, "CreateTags", &params).await;
    let mut params = vec![param("Filter.1.Name", "resource-id")];
    for (index, resource_id) in spread.iter().enumerate() {
        params.push(param(
            &format!("Filter.1.Value.{}", index + 1),
            resource_id,
        ));
    }
    let across = ok("every named resource", &router, "DescribeTags", &params).await;
    let reported = super::ec2_query::elements(&across, "key");
    assert_eq!(
        reported.len(),
        spread.len() * 10,
        "expected ten tags on each of the resources the one call named, got {reported:?} in \
         {across}"
    );
}

/// RULE 1's sibling clause: a tag key in the namespace EC2 reserves for its own tags is refused
/// with the same opening clause and the rule it broke, from every call that reads a caller's
/// tag key.
///
/// The rows differ along the key's shape inside that namespace (the bare prefix, a prefixed
/// name, a prefixed name with a second colon) and along the call: the tag write, a create's tag
/// specification, and the delete — which refuses the namespace because "we do not delete Amazon
/// Web Services-generated tags".
#[tokio::test]
async fn a_tag_key_in_the_reserved_namespace_is_refused_with_aws_sentence() {
    let (router, _engine) = emulator();
    let vpc_id = create_vpc("the fixture", &router, "10.99.0.0/16").await;
    let prefix = ec2::state::RESERVED_TAG_PREFIX;

    for key in [
        prefix.to_string(),
        format!("{prefix}owner"),
        format!("{prefix}cloudformation:stack-name"),
    ] {
        let expected = format!(
            "Value ( {key} ) for parameter key is invalid. Tag keys starting with '{prefix}' \
             are reserved for internal use"
        );
        for (action, params) in [
            (
                "CreateTags",
                tag_params(&vpc_id, &[(key.clone(), "v".to_string())]),
            ),
            (
                "DeleteTags",
                tag_params(&vpc_id, &[(key.clone(), "v".to_string())]),
            ),
            (
                "CreateVpc",
                vec![
                    param("CidrBlock", "10.100.0.0/16"),
                    param("TagSpecification.1.ResourceType", "vpc"),
                    param("TagSpecification.1.Tag.1.Key", &key),
                    param("TagSpecification.1.Tag.1.Value", "v"),
                ],
            ),
        ] {
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                (status, error_code(&body).as_str(), error_message(&body)),
                (400, "InvalidParameterValue", expected.clone()),
                "case {key:?} on {action}: expected EC2's own sentence for the reserved \
                 namespace, got {body}"
            );
        }
    }
}

/// RULE 2: a tag write that would leave a resource holding more tags than it may carry is
/// refused with the RULE as its whole message, whatever the resource and whichever call wrote
/// the tags.
///
/// The rows differ along the resource kind (a VPC, a key pair — the kind the recorded refusal
/// was taken on) and along the call: `CreateTags` naming the tags of one resource, and a
/// create's own tag specification.
#[tokio::test]
async fn a_tag_write_past_the_tags_a_resource_holds_states_the_rule() {
    let (router, _engine) = emulator();
    let vpc_id = create_vpc("the fixture", &router, "10.92.0.0/16").await;
    let key_pair = ok(
        "the fixture",
        &router,
        "CreateKeyPair",
        &[param("KeyName", "bound-refusals")],
    )
    .await;
    let key_pair_id = member("the fixture", &key_pair, "keyPairId");

    /// `count` tags whose keys are distinct.
    fn many(count: usize) -> Vec<(String, String)> {
        (1..=count)
            .map(|index| (format!("key-{index}"), format!("value-{index}")))
            .collect()
    }

    for (case, resource_id) in [("a VPC", vpc_id.as_str()), ("a key pair", key_pair_id.as_str())] {
        // As many tags as a resource holds: stored.
        ok(
            case,
            &router,
            "CreateTags",
            &tag_params(resource_id, &many(MAX_TAGS_PER_RESOURCE)),
        )
        .await;
        // One more, as a SECOND call that takes the stored set past the bound, and as one
        // request carrying them all: the same rule, so the same sentence.
        let past = [
            (
                "one more tag on a resource already at the bound",
                vec![("one-too-many".to_string(), "v".to_string())],
            ),
            (
                "one request past the bound",
                many(MAX_TAGS_PER_RESOURCE + 1),
            ),
        ];
        for (how, tags) in past {
            let (status, body) = call(&router, "CreateTags", &tag_params(resource_id, &tags)).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "TagLimitExceeded"),
                "case {case:?} / {how:?}: expected 400 TagLimitExceeded, got {status} with \
                 body {body}"
            );
            assert_eq!(
                error_message(&body),
                tag_limit_exceeded_message(),
                "case {case:?} / {how:?}: expected the rule as the whole message, got \
                 {actual:?}",
                actual = error_message(&body)
            );
        }
    }

    // And from a create's own tag specification, which refuses the count at the shared reader.
    let mut params = vec![
        param("CidrBlock", "10.93.0.0/16"),
        param("TagSpecification.1.ResourceType", "vpc"),
    ];
    for (index, (key, value)) in many(MAX_TAGS_PER_RESOURCE + 1).iter().enumerate() {
        params.push(param(
            &format!("TagSpecification.1.Tag.{}.Key", index + 1),
            key,
        ));
        params.push(param(
            &format!("TagSpecification.1.Tag.{}.Value", index + 1),
            value,
        ));
    }
    let (status, body) = call(&router, "CreateVpc", &params).await;
    assert_eq!(
        (status, error_code(&body).as_str(), error_message(&body)),
        (400, "TagLimitExceeded", tag_limit_exceeded_message()),
        "a create's tag specification must word the limit the same way, got {body}"
    );
}

/// RULE 3: a key pair name is served up to its published length and refused past it, in EC2's
/// own sentence — which names the member as the model declares it, states the maximum, and
/// carries nothing of the request.
///
/// The rows differ along how far past the bound the name is and along the CALL that read it:
/// every call that takes a key pair name holds it to one rule in one wording.
#[tokio::test]
async fn a_key_pair_name_past_its_published_length_is_refused_with_aws_sentence() {
    let (router, _engine) = emulator();

    // At the bound: a name EC2 accepts, so the refusal below is about the length past it.
    let at_the_bound = "n".repeat(MAX_KEY_PAIR_NAME_CHARS);
    let body = ok(
        "a name at the published maximum",
        &router,
        "CreateKeyPair",
        &[param("KeyName", &at_the_bound)],
    )
    .await;
    assert_eq!(
        member("a name at the published maximum", &body, "keyName"),
        at_the_bound,
        "a name at the published maximum is accepted whole, got {body}"
    );

    let expected = format!(
        "Value for parameter KeyName is invalid. Length exceeds maximum of \
         {MAX_KEY_PAIR_NAME_CHARS}."
    );
    let one_past = "n".repeat(MAX_KEY_PAIR_NAME_CHARS + 1);
    let far_past = "n".repeat(MAX_KEY_PAIR_NAME_CHARS * 2);
    for (case, name) in [
        ("one character past the maximum", one_past.as_str()),
        ("twice the maximum", far_past.as_str()),
    ] {
        for action in ["CreateKeyPair", "DeleteKeyPair", "DescribeKeyPairs"] {
            let params = if action == "DescribeKeyPairs" {
                vec![param("KeyName.1", name)]
            } else {
                vec![param("KeyName", name)]
            };
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "InvalidParameterValue"),
                "case {case:?} on {action}: expected 400 InvalidParameterValue, got {status} \
                 with body {body}"
            );
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?} on {action}: expected EC2's own sentence, got {actual:?}",
                actual = error_message(&body)
            );
        }
    }
}

/// RULES 4 and 5: a network ACL entry naming a range of BOTH families is refused with the
/// sentence that names the two parameters, and a value that is no IPv6 CIDR block is refused
/// with the sentence that states the range is malformed.
///
/// The rows differ along the way the range is unreadable (a prefix length past the address
/// size, a prefix that is no number, an address that does not parse, a range of the other
/// family) and along the CALL: the create of an entry and the replace of one read a rule
/// through the same validator, so neither can word the refusal its own way.
#[tokio::test]
async fn a_network_acl_entrys_range_refusals_carry_aws_sentences() {
    let (router, _engine) = emulator();
    let vpc_id = create_vpc("the fixture", &router, "10.94.0.0/16").await;
    let acl = ok(
        "the fixture",
        &router,
        "CreateNetworkAcl",
        &[param("VpcId", &vpc_id)],
    )
    .await;
    let acl_id = member("the fixture", &acl, "networkAclId");

    /// The members every entry below carries beside its range.
    fn entry(acl_id: &str, rule_number: &str) -> Vec<Param> {
        vec![
            param("NetworkAclId", acl_id),
            param("RuleNumber", rule_number),
            param("Protocol", "-1"),
            param("RuleAction", "allow"),
            param("Egress", "false"),
        ]
    }

    for action in ["CreateNetworkAclEntry", "ReplaceNetworkAclEntry"] {
        // Both families at once: the parameters are named as the wire spells them.
        let mut params = entry(&acl_id, "100");
        params.push(param("CidrBlock", "10.94.1.0/24"));
        params.push(param("Ipv6CidrBlock", "2001:db8::/64"));
        let (status, body) = call(&router, action, &params).await;
        assert_eq!(
            (status, error_code(&body).as_str(), error_message(&body)),
            (
                400,
                "InvalidParameterCombination",
                "The parameter cidrBlock cannot be used with the parameter ipv6CidrBlock"
                    .to_string()
            ),
            "{action} with a range of each family: expected EC2's own sentence, got {body}"
        );

        // A value that is no IPv6 range at all, in four ways.
        for malformed in [
            "2001:db8::/129",
            "2001:db8::/abc",
            "not-an-address/64",
            "10.94.2.0/24",
        ] {
            let mut params = entry(&acl_id, "110");
            params.push(param("Ipv6CidrBlock", malformed));
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                (status, error_code(&body).as_str(), error_message(&body)),
                (
                    400,
                    "InvalidParameterValue",
                    format!("CIDR block {malformed} is malformed")
                ),
                "{action} with the IPv6 range {malformed:?}: expected EC2's own sentence, got \
                 {body}"
            );
        }
    }
}

/// RULE 6: a subnet CIDR reservation outside the subnet's own range is refused with the
/// sentence that states the range the reservation has to be inside — the SUBNET's own block,
/// read off the emulator's state rather than named by the request.
///
/// The rows differ along the subnet (each with a block of its own, so the variable part of the
/// sentence changes with the state rather than with the request) and along how the requested
/// range misses it: a neighbouring block, a block of another network, and a block that contains
/// the subnet's own.
#[tokio::test]
async fn a_reservation_outside_the_subnet_names_the_subnets_own_block() {
    let (router, _engine) = emulator();
    let vpc_id = create_vpc("the fixture", &router, "10.95.0.0/16").await;

    for subnet_block in ["10.95.1.0/24", "10.95.8.0/22"] {
        let subnet_id = create_subnet(subnet_block, &router, &vpc_id, subnet_block).await;
        for outside in ["10.95.200.0/28", "192.168.0.0/24", "10.95.0.0/16"] {
            let case = format!("{outside} reserved in a {subnet_block} subnet");
            let (status, body) = call(
                &router,
                "CreateSubnetCidrReservation",
                &[
                    param("SubnetId", &subnet_id),
                    param("Cidr", outside),
                    param("ReservationType", "prefix"),
                ],
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str(), error_message(&body)),
                (
                    400,
                    "InvalidParameterValue",
                    format!("Reservation CIDR should within subnet CIDR block {subnet_block}")
                ),
                "case {case:?}: the sentence names the subnet's own block, got {body}"
            );
        }
    }
}

/// RULE 4 again, one resource up: a `CreateVpc` that asks Amazon for an IPv6 block AND names
/// one itself has given two parameters that cannot be used together, and is refused in the
/// same sentence the network ACL entry's pair earns.
///
/// The rows differ along the member the request combined the Amazon-provided flag with, so the
/// sentence is read as being about the PAIR rather than about one member.
#[tokio::test]
async fn a_vpc_create_refuses_an_amazon_provided_block_beside_a_named_one() {
    let (router, _engine) = emulator();

    let (status, body) = call(
        &router,
        "CreateVpc",
        &[
            param("CidrBlock", "10.96.0.0/16"),
            param("AmazonProvidedIpv6CidrBlock", "true"),
            param("Ipv6CidrBlock", "2001:db8:1::/56"),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), error_message(&body)),
        (
            400,
            "InvalidParameterCombination",
            "The parameter 'amazonProvidedIpv6CidrBlock' may not be used in combination with \
             'ipv6CidrBlock'."
                .to_string()
        ),
        "an Amazon-provided block beside a named one: expected EC2's own sentence, got {body}"
    );

    // Each member on its own is served, so the refusal is about the PAIR: the Amazon-provided
    // flag alone mints a block, and a named block alone needs the pool it comes out of.
    let body = ok(
        "the Amazon-provided flag alone",
        &router,
        "CreateVpc",
        &[
            param("CidrBlock", "10.97.0.0/16"),
            param("AmazonProvidedIpv6CidrBlock", "true"),
        ],
    )
    .await;
    assert!(
        element(&body, "ipv6CidrBlock").is_some(),
        "the Amazon-provided flag alone must mint an IPv6 block, got {body}"
    );
}
