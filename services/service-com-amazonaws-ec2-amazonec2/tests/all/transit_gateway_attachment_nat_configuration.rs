// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the NAT configuration of a transit gateway attachment:
//! `ModifyTransitGatewayAttachmentNatConfiguration` and
//! `GetTransitGatewayAttachmentNatConfiguration`, driven over the wire the service actually
//! speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test are the ones the model publishes for one NAT gateway rule: a rule
//! translates a source range to a NAT range OF THE SAME PREFIX LENGTH ("must have the same
//! prefix length as `MatchSourceCidr`", `TransitGatewayNatRuleRequest$NatCidr`), that NAT range
//! lies inside a private (RFC 1918) or shared (RFC 6598) range, and the NAT ranges of one
//! attachment do not overlap each other — each refused with HTTP 400 `InvalidParameterValue`
//! and the sentence AWS words for that class, whose variable parts come from the request. A
//! rule set that satisfies them is applied asynchronously, which is what the transient
//! `enabling`/`pending` states a modify answers mean, and the clock carries them to `enabled`
//! and `activated`; a reset takes every rule away again.
//!
//! The tables below span those classes rather than one recorded request: the prefix lengths
//! differ, each refused NAT range is drawn from a different public block, and the overlap rows
//! differ in whether the two ranges are identical, nested or merely adjacent-and-overlapping.
//!
//! The rest of what the modify publishes is covered the same way: a rule number inside the
//! published range and unique within the request ("valid values are 1 to 32766",
//! `TransitGatewayNatRuleRequest$RuleNumber`), the members a rule cannot do without, the
//! parameters a modification has to carry at least one of, the pair it cannot carry together
//! ("you can't specify this parameter together with NatGatewayRules"), the members it leaves out
//! keeping the values they held, and a change the transit gateway is still applying admitting no
//! second one.

use std::time::{Duration, Instant};

use ec2::state::{
    NAT_GATEWAY_SUPPORT_STATE_DISABLED, NAT_GATEWAY_SUPPORT_STATE_ENABLED,
    NAT_GATEWAY_SUPPORT_STATE_ENABLING, NAT_SYSTEM_ROUTE_SUPPORT_DISABLE,
    NAT_SYSTEM_ROUTE_SUPPORT_ENABLE, TRANSITION_DELAY,
    TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED, TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{Param, param};

/// The Region every call here is signed for: the account's default VPC and its per-zone
/// subnets are seeded for the emulator's default Region, and the attachment attaches that VPC.
const REGION: &str = "us-east-1";

/// The code EC2 answers a parameter value it will not take.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The code EC2 answers something that is not a transit gateway attachment id at all with,
/// before any attachment is resolved.
const MALFORMED_ATTACHMENT_ID: &str = "InvalidTransitGatewayAttachmentID.Malformed";

/// The sentence that code carries: entirely fixed, interpolating nothing a caller sent.
const MALFORMED_ATTACHMENT_ID_MESSAGE: &str = "Invalid Transit Gateway Attachment id.";

/// The code EC2 answers a well-formed attachment id this account holds no attachment for with.
const ATTACHMENT_ID_NOT_FOUND: &str = "InvalidTransitGatewayAttachmentID.NotFound";

/// The code EC2 answers a request that left out a parameter the action cannot act without.
const MISSING_PARAMETER: &str = "MissingParameter";

/// The code EC2 answers two parameters that are each valid but cannot be carried together.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The code EC2 answers a call that came at a time the resource's own state does not admit.
const INCORRECT_STATE: &str = "IncorrectState";

/// The sentence a modification that asks for nothing earns: every member beside the id and the
/// dry-run flag IS the modification, so the refusal names them.
const NO_MODIFICATION_AT_ALL_MESSAGE: &str =
    "The request must contain at least one of the parameters NatGatewaySupport, \
     NatSystemRouteSupport, NatGatewayRules and ResetNatGatewayRules";

/// The sentence a request that both replaces and removes the rule set earns — "you can't specify
/// this parameter together with NatGatewayRules"
/// (`ModifyTransitGatewayAttachmentNatConfigurationRequest$ResetNatGatewayRules`).
const RESET_WITH_RULES_MESSAGE: &str =
    "ResetNatGatewayRules cannot be specified together with NatGatewayRules";

/// The lowest rule number a NAT gateway rule may carry and the highest one: "valid values are 1
/// to 32766" (`TransitGatewayNatRuleRequest$RuleNumber`), spelled out here rather than read off
/// the service so the suite pins the PUBLISHED bounds.
const LOWEST_RULE_NUMBER: i32 = 1;
const HIGHEST_RULE_NUMBER: i32 = 32766;

/// The code EC2 answers a `DryRun` request whose permissions are in order with, and the status
/// it carries: a precondition of the request itself rather than a bad parameter.
const DRY_RUN_OPERATION: &str = "DryRunOperation";
const DRY_RUN_OPERATION_STATUS: u16 = 412;

/// The sentence that code carries.
const DRY_RUN_OPERATION_MESSAGE: &str = "Request would have succeeded, but DryRun flag is set.";

/// How long a poll waits for a move the clock owes: generously past [`TRANSITION_DELAY`], so a
/// loaded or a fast machine both see the condition rather than a span.
fn generous_deadline() -> Duration {
    TRANSITION_DELAY * 40
}

/// One rule as the request carries it, at `index` of the `NatGatewayRule` list.
fn rule(index: usize, number: i32, match_source_cidr: &str, nat_cidr: &str) -> Vec<Param> {
    let at = index + 1;
    vec![
        param(&format!("NatGatewayRule.{at}.RuleNumber"), &number.to_string()),
        param(
            &format!("NatGatewayRule.{at}.MatchSourceCidr"),
            match_source_cidr,
        ),
        param(&format!("NatGatewayRule.{at}.NatCidr"), nat_cidr),
    ]
}

/// One rule the request carries only SOME members of, at `index` of the `NatGatewayRule` list:
/// each `(member, value)` written under that entry and nothing else, so a case can leave out a
/// member a rule cannot do without.
fn partial_rule(index: usize, members: &[(&str, &str)]) -> Vec<Param> {
    let at = index + 1;
    members
        .iter()
        .map(|(member, value)| param(&format!("NatGatewayRule.{at}.{member}"), value))
        .collect()
}

/// A VPC with one subnet in it, as `(vpc id, subnet id)`: one VPC attaches to one transit
/// gateway once, so every network of a run carries its own CIDR.
async fn network(router: &MultiServiceRouter, case: &str, nth: u8) -> (String, String) {
    let (status, body) = call(
        router,
        REGION,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{nth}.0.0/16"))],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateVpc must be served, got {status}: {body}"
    );
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer a VPC id: {body}"));
    let (status, body) = call(
        router,
        REGION,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("10.{nth}.1.0/24")),
            param("AvailabilityZone", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateSubnet must be served, got {status}: {body}"
    );
    let subnet_id = element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer a subnet id: {body}"));
    (vpc_id, subnet_id)
}

/// A transit gateway and one VPC attachment of a VPC of its own, settled in their terminal
/// states — the attachment a NAT configuration is read and written for.
async fn an_available_attachment(router: &MultiServiceRouter, case: &str, nth: u8) -> String {
    let (status, body) = call(router, REGION, "CreateTransitGateway", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateTransitGateway must be served, got {status}: {body}"
    );
    let transit_gateway_id = element(&body, "transitGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer a gateway id: {body}"));
    let (vpc_id, subnet_id) = network(router, case, nth).await;
    let (status, body) = call(
        router,
        REGION,
        "CreateTransitGatewayVpcAttachment",
        &[
            param("TransitGatewayId", &transit_gateway_id),
            param("VpcId", &vpc_id),
            param("SubnetIds.1", &subnet_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateTransitGatewayVpcAttachment must be served, got {status}: \
         {body}"
    );
    let attachment_id = element(&body, "transitGatewayAttachmentId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer an attachment id: {body}"));
    // The attachment comes up asynchronously, and the NAT configuration can only be modified
    // on one that is in service: poll for THAT condition rather than for a span of the clock.
    let deadline = Instant::now() + generous_deadline();
    loop {
        let (status, body) = call(
            router,
            REGION,
            "DescribeTransitGatewayVpcAttachments",
            &[param("TransitGatewayAttachmentIds.1", &attachment_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeTransitGatewayVpcAttachments must be served, got {status}: \
             {body}"
        );
        if element(&body, "state").as_deref() == Some("available") {
            return attachment_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the attachment must reach 'available', last report was {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// One `ModifyTransitGatewayAttachmentNatConfiguration` carrying `params` beside the
/// attachment id.
async fn modify(
    router: &MultiServiceRouter,
    attachment_id: &str,
    params: &[Param],
) -> (u16, String) {
    let mut body = vec![param("TransitGatewayAttachmentId", attachment_id)];
    body.extend(params.iter().cloned());
    call(
        router,
        REGION,
        "ModifyTransitGatewayAttachmentNatConfiguration",
        &body,
    )
    .await
}

/// One `GetTransitGatewayAttachmentNatConfiguration` carrying `params` exactly as written —
/// the attachment id among them — for a case that names an id no attachment answers to, or
/// that sets `DryRun`.
async fn read_configuration_with(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    call(
        router,
        REGION,
        "GetTransitGatewayAttachmentNatConfiguration",
        params,
    )
    .await
}

/// One `GetTransitGatewayAttachmentNatConfiguration` for `attachment_id`.
async fn read_configuration(router: &MultiServiceRouter, attachment_id: &str) -> (u16, String) {
    read_configuration_with(
        router,
        &[param("TransitGatewayAttachmentId", attachment_id)],
    )
    .await
}

/// RULE: a rule whose two ranges carry different prefix lengths is refused, naming BOTH
/// lengths as the request stated them; one whose NAT range is not inside a private (RFC 1918)
/// or shared (RFC 6598) range is refused naming that range; and two rules whose NAT ranges
/// overlap are refused naming both.
#[tokio::test]
async fn a_nat_rule_is_held_to_the_rules_the_model_publishes_for_one() {
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, "the refusal table", 11).await;

    // (case, the rules the request carries, the message AWS words for that class)
    let rows: Vec<(&str, Vec<Param>, String)> = vec![
        (
            "a NAT range one bit smaller than the source range",
            rule(0, 1, "10.1.0.0/24", "100.64.12.0/25"),
            "MatchSourceCidr and NatCidr must have the same prefix length, got /24 and /25"
                .to_string(),
        ),
        (
            "a NAT range much larger than the source range",
            rule(0, 7, "10.2.0.0/28", "172.16.4.0/22"),
            "MatchSourceCidr and NatCidr must have the same prefix length, got /28 and /22"
                .to_string(),
        ),
        (
            "a NAT range in documentation address space",
            rule(0, 1, "10.3.0.0/24", "198.51.100.0/24"),
            "NatCidr '198.51.100.0/24' must be a private (RFC 1918) or CGNAT (RFC 6598) CIDR"
                .to_string(),
        ),
        (
            "a NAT range in public unicast space",
            rule(0, 2, "10.4.0.0/16", "11.0.0.0/16"),
            "NatCidr '11.0.0.0/16' must be a private (RFC 1918) or CGNAT (RFC 6598) CIDR"
                .to_string(),
        ),
        (
            "a NAT range straddling the bottom of a private block",
            rule(0, 3, "10.5.0.0/15", "172.14.0.0/15"),
            "NatCidr '172.14.0.0/15' must be a private (RFC 1918) or CGNAT (RFC 6598) CIDR"
                .to_string(),
        ),
        (
            "two rules naming the same NAT range",
            [
                rule(0, 1, "10.6.0.0/25", "100.64.12.0/25"),
                rule(1, 2, "10.7.0.0/25", "100.64.12.0/25"),
            ]
            .concat(),
            "NatCidr '100.64.12.0/25' overlaps with NatCidr '100.64.12.0/25'".to_string(),
        ),
        (
            "a NAT range nested inside an earlier one",
            [
                rule(0, 1, "10.8.0.0/16", "10.100.0.0/16"),
                rule(1, 2, "10.9.0.0/24", "10.100.1.0/24"),
            ]
            .concat(),
            "NatCidr '10.100.1.0/24' overlaps with NatCidr '10.100.0.0/16'".to_string(),
        ),
        (
            "a NAT range overlapping an earlier one from below",
            [
                rule(0, 1, "10.10.0.0/23", "192.168.2.0/23"),
                rule(1, 2, "10.11.0.0/24", "192.168.3.0/24"),
            ]
            .concat(),
            "NatCidr '192.168.3.0/24' overlaps with NatCidr '192.168.2.0/23'".to_string(),
        ),
    ];

    for (case, rules, expected) in rows {
        let mut params = rules.clone();
        params.push(param("NatGatewaySupport", "enable"));
        let (status, body) = modify(&router, &attachment_id, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }

    // A refused modification writes nothing: the configuration still reads at its resting
    // values, so no refusal above left half a rule set behind.
    let (status, body) = read_configuration(&router, &attachment_id).await;
    assert_eq!(
        status, 200,
        "case \"after the refusals\": the get must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED),
        "case \"after the refusals\": NAT gateway support must still be disabled, got {body}"
    );
    assert!(
        elements(&body, "natCidr").is_empty(),
        "case \"after the refusals\": no rule must have been stored, got {body}"
    );
}

/// RULE: a rule set the model admits is APPLIED — the modify answers the change being made
/// (`enabling`, each rule `pending`), the clock carries it to `enabled` with each rule
/// `activated`, and a get reports exactly what was stored — and a reset takes every rule away
/// again, leaving the attachment at the resting values.
#[tokio::test]
async fn a_valid_rule_set_applies_and_resets() {
    let case = "a rule set that applies and resets";
    let (router, engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, case, 12).await;
    // What the store accounts for before any rule is written, so the reset below can be shown
    // to give back exactly what the rules it takes away were charged.
    let before_any_rule = engine
        .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
        .lock()
        .stored_bytes();

    // Two rules of different prefix lengths, each translating to a range of a different
    // reserved block, so what is read back cannot be one constant.
    let mut params = [
        rule(0, 10, "10.20.0.0/24", "100.64.12.0/24"),
        rule(1, 20, "10.21.0.0/26", "172.16.9.0/26"),
    ]
    .concat();
    params.push(param("NatGatewaySupport", "enable"));
    params.push(param("NatSystemRouteSupport", "disable"));
    let (status, body) = modify(&router, &attachment_id, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the modify must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_ENABLING),
        "case {case:?}: the modify must answer the change being applied, got {body}"
    );
    assert_eq!(
        element(&body, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_DISABLE),
        "case {case:?}: the modify must answer the system-route support it was given, got {body}"
    );
    assert_eq!(
        elements(&body, "state"),
        vec![
            TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING.to_string(),
            TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING.to_string(),
        ],
        "case {case:?}: every rule must be answered as being applied, got {body}"
    );

    // The change is applied asynchronously: poll the get for the CONDITION — support enabled —
    // rather than for a span of the clock.
    let deadline = Instant::now() + generous_deadline();
    let settled = loop {
        let (status, body) = read_configuration(&router, &attachment_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the get must be served, got {status}: {body}"
        );
        if element(&body, "natGatewaySupport").as_deref() == Some(NAT_GATEWAY_SUPPORT_STATE_ENABLED)
        {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: NAT gateway support must reach 'enabled', last report was {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    };
    assert_eq!(
        elements(&settled, "matchSourceCidr"),
        vec!["10.20.0.0/24".to_string(), "10.21.0.0/26".to_string()],
        "case {case:?}: the get must report the source ranges that were stored, got {settled}"
    );
    assert_eq!(
        elements(&settled, "natCidr"),
        vec!["100.64.12.0/24".to_string(), "172.16.9.0/26".to_string()],
        "case {case:?}: the get must report the NAT ranges that were stored, got {settled}"
    );
    assert_eq!(
        elements(&settled, "ruleNumber"),
        vec!["10".to_string(), "20".to_string()],
        "case {case:?}: the get must report the rule numbers that were stored, got {settled}"
    );
    assert_eq!(
        elements(&settled, "state"),
        vec![
            TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED.to_string(),
            TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED.to_string(),
        ],
        "case {case:?}: every rule must be in effect once support is enabled, got {settled}"
    );
    assert_eq!(
        element(&settled, "transitGatewayAttachmentId").as_deref(),
        Some(attachment_id.as_str()),
        "case {case:?}: the get must report the attachment it was asked about, got {settled}"
    );

    // "Because you can't enable NAT gateway support without rules, also set NatGatewaySupport
    // to disable in the same request if NAT gateway support is currently enabled"
    // (`ResetNatGatewayRules`).
    let (status, body) = modify(
        &router,
        &attachment_id,
        &[
            param("ResetNatGatewayRules", "true"),
            param("NatGatewaySupport", "disable"),
            param("NatSystemRouteSupport", NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reset must be served, got {status}: {body}"
    );
    let deadline = Instant::now() + generous_deadline();
    let reset = loop {
        let (status, body) = read_configuration(&router, &attachment_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the get must be served, got {status}: {body}"
        );
        if element(&body, "natGatewaySupport").as_deref()
            == Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED)
            && elements(&body, "natCidr").is_empty()
        {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the reset must leave no rule and support disabled, last report was \
             {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    };
    assert_eq!(
        element(&reset, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        "case {case:?}: the reset must leave the system-route support it was given, got {reset}"
    );
    // The rules the reset took away are charged to nobody: the clock that removed them gave
    // their bytes back, so the store accounts for exactly what it did before any rule existed.
    let after_the_reset = engine
        .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
        .lock()
        .stored_bytes();
    assert_eq!(
        after_the_reset, before_any_rule,
        "case {case:?}: the reset must give back the bytes its rules were charged, the store \
         holds {after_the_reset} of the {before_any_rule} it held before any rule"
    );
}

/// RULE: an attachment nobody has configured is REPORTED at the resting values rather than
/// refused — NAT gateway support disabled, system routes for the translated ranges enabled, and
/// no rules — and support cannot be enabled over no rules at all.
#[tokio::test]
async fn an_unconfigured_attachment_rests_disabled_and_cannot_be_enabled_over_no_rules() {
    let case = "an attachment nobody configured";
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, case, 13).await;

    let (status, body) = read_configuration(&router, &attachment_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the get must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED),
        "case {case:?}: expected NAT gateway support disabled, got {body}"
    );
    assert_eq!(
        element(&body, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        "case {case:?}: expected system-route support enabled, got {body}"
    );
    assert!(
        elements(&body, "natCidr").is_empty(),
        "case {case:?}: expected no rules at all, got {body}"
    );

    // "To enable NAT gateway support, the attachment must have at least one NAT gateway rule"
    // (`NatGatewaySupport`).
    let case = "enabling support over no rules";
    let (status, body) = modify(
        &router,
        &attachment_id,
        &[param("NatGatewaySupport", "enable")],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
    );
}

/// RULE: the get resolves the attachment the request names before it reports anything — a value
/// that is not an attachment id at all (an id of the wrong resource kind, or a digit string
/// outside the two published id forms) is refused as MALFORMED before any lookup, while a
/// well-formed id this account holds no attachment for is refused as ABSENT, naming the id as
/// the request stated it.
///
/// The two published id forms come from the model's own resource-id patterns —
/// `smithy_query(query="shape",shape="VpcId")` reads `^vpc-([0-9a-f]{8}|[0-9a-f]{17})$` — so the
/// rows below span the digit counts around both of them, the digits outside lowercase
/// hexadecimal, and the wrong prefix.
#[tokio::test]
async fn the_attachment_an_id_names_is_resolved_before_any_configuration_is_reported() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the id the request carries, the code, the sentence AWS words for that class)
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "an id of another resource kind",
            "vpc-0123456789abcdef0",
            MALFORMED_ATTACHMENT_ID,
            MALFORMED_ATTACHMENT_ID_MESSAGE.to_string(),
        ),
        (
            "the attachment prefix with no digits at all",
            "tgw-attach-",
            MALFORMED_ATTACHMENT_ID,
            MALFORMED_ATTACHMENT_ID_MESSAGE.to_string(),
        ),
        (
            "a digit outside hexadecimal",
            "tgw-attach-0123456789abcdefg",
            MALFORMED_ATTACHMENT_ID,
            MALFORMED_ATTACHMENT_ID_MESSAGE.to_string(),
        ),
        (
            "hexadecimal digits in upper case",
            "tgw-attach-0123456789ABCDEF0",
            MALFORMED_ATTACHMENT_ID,
            MALFORMED_ATTACHMENT_ID_MESSAGE.to_string(),
        ),
        (
            "one digit short of the short form",
            "tgw-attach-0123abc",
            MALFORMED_ATTACHMENT_ID,
            MALFORMED_ATTACHMENT_ID_MESSAGE.to_string(),
        ),
        (
            "a digit count between the two forms",
            "tgw-attach-0123456789",
            MALFORMED_ATTACHMENT_ID,
            MALFORMED_ATTACHMENT_ID_MESSAGE.to_string(),
        ),
        (
            "one digit past the long form",
            "tgw-attach-0123456789abcdef01",
            MALFORMED_ATTACHMENT_ID,
            MALFORMED_ATTACHMENT_ID_MESSAGE.to_string(),
        ),
        (
            "a short-form id this account holds no attachment for",
            "tgw-attach-0123abcd",
            ATTACHMENT_ID_NOT_FOUND,
            "Transit Gateway Attachment tgw-attach-0123abcd was deleted or does not exist."
                .to_string(),
        ),
        (
            "a long-form id this account holds no attachment for",
            "tgw-attach-0123456789abcdef0",
            ATTACHMENT_ID_NOT_FOUND,
            "Transit Gateway Attachment tgw-attach-0123456789abcdef0 was deleted or does not \
             exist."
                .to_string(),
        ),
        (
            "another long-form id this account holds no attachment for",
            "tgw-attach-fedcba98765432100",
            ATTACHMENT_ID_NOT_FOUND,
            "Transit Gateway Attachment tgw-attach-fedcba98765432100 was deleted or does not \
             exist."
                .to_string(),
        ),
    ];

    for (case, attachment_id, expected_code, expected_message) in rows {
        let (status, body) = read_configuration(&router, attachment_id).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {:?}",
            error_message(&body)
        );
        assert!(
            element(&body, "natGatewaySupport").is_none(),
            "case {case:?}: a refusal must report no configuration at all, got {body}"
        );
    }
}

/// RULE: `DryRun` asks about PERMISSION rather than about the named resource, so it is answered
/// once the request's own form has been read and before the attachment is resolved — `DryRun`
/// over a well-formed id answers `DryRunOperation` whether or not an attachment answers to it,
/// `DryRun` over a value that is no id at all is still refused as malformed, and a request that
/// does not set the flag is served.
#[tokio::test]
async fn dry_run_is_answered_on_the_requests_form_and_before_the_attachment_is_resolved() {
    let case = "the dry run table";
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, case, 14).await;

    // (case, the id, what DryRun carries, the expected status, the expected code)
    let rows: Vec<(&str, &str, Option<&str>, u16, &str)> = vec![
        (
            "the flag set over an attachment that exists",
            attachment_id.as_str(),
            Some("true"),
            DRY_RUN_OPERATION_STATUS,
            DRY_RUN_OPERATION,
        ),
        (
            "the flag set over a well-formed id no attachment answers to",
            "tgw-attach-0123456789abcdef0",
            Some("true"),
            DRY_RUN_OPERATION_STATUS,
            DRY_RUN_OPERATION,
        ),
        (
            "the flag set over a value that is no id at all",
            "tgw-attach-nope",
            Some("true"),
            400,
            MALFORMED_ATTACHMENT_ID,
        ),
        (
            "the flag explicitly cleared over an attachment that exists",
            attachment_id.as_str(),
            Some("false"),
            200,
            "",
        ),
        (
            "the flag left out over an attachment that exists",
            attachment_id.as_str(),
            None,
            200,
            "",
        ),
    ];

    for (case, id, dry_run, expected_status, expected_code) in rows {
        let mut params = vec![param("TransitGatewayAttachmentId", id)];
        if let Some(dry_run) = dry_run {
            params.push(param("DryRun", dry_run));
        }
        let (status, body) = read_configuration_with(&router, &params).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body}"
        );
        if expected_code.is_empty() {
            assert_eq!(
                element(&body, "transitGatewayAttachmentId").as_deref(),
                Some(id),
                "case {case:?}: the get must report the attachment it was asked about, got {body}"
            );
            assert_eq!(
                element(&body, "natGatewaySupport").as_deref(),
                Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED),
                "case {case:?}: an unconfigured attachment must rest disabled, got {body}"
            );
            continue;
        }
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code}, got {body}"
        );
        if expected_code == DRY_RUN_OPERATION {
            assert_eq!(
                error_message(&body),
                DRY_RUN_OPERATION_MESSAGE,
                "case {case:?}: expected {DRY_RUN_OPERATION_MESSAGE:?}, got {:?}",
                error_message(&body)
            );
        }
        assert!(
            element(&body, "natGatewaySupport").is_none(),
            "case {case:?}: a request that is not served must report no configuration, got {body}"
        );
    }
}

/// RULE: a rule number is held to the values the model publishes for one — "valid values are 1
/// to 32766. Each rule number must be unique within the request"
/// (`TransitGatewayNatRuleRequest$RuleNumber`) — and a rule that leaves out a member it cannot
/// do without, or that carries a range that is no CIDR block at all, is refused naming that
/// member, each before any rule is stored.
///
/// The rows span both published bounds, one value past each of them, a rule number far below the
/// floor, the duplicate the uniqueness sentence forbids, each member a rule cannot do without,
/// and an unreadable range — so a rule set a modification stores is one every published rule
/// admits, and a refused one leaves the rules the attachment already carried exactly as they
/// were.
#[tokio::test]
async fn a_rule_number_is_held_to_the_range_and_the_uniqueness_the_model_publishes() {
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, "the rule number table", 15).await;

    // Each published bound in turn: a rule set carrying it is STORED, replacing the one before
    // it, so the last of these is what the refusals below must leave untouched.
    for (case, number, nat_cidr) in [
        ("the lowest published rule number", LOWEST_RULE_NUMBER, "172.16.30.0/24"),
        ("the highest published rule number", HIGHEST_RULE_NUMBER, "172.16.31.0/24"),
    ] {
        let (status, body) = modify(
            &router,
            &attachment_id,
            &rule(0, number, "10.30.0.0/24", nat_cidr),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body}"
        );
        assert_eq!(
            elements(&body, "ruleNumber"),
            vec![number.to_string()],
            "case {case:?}: the modify must answer the rule number it was given, got {body}"
        );
        assert_eq!(
            elements(&body, "natCidr"),
            vec![nat_cidr.to_string()],
            "case {case:?}: the modify must answer the NAT range it was given, got {body}"
        );
    }

    // (case, the rules the request carries, the code, the sentence AWS words for that class)
    let rows: Vec<(&str, Vec<Param>, &str, String)> = vec![
        (
            "a rule number one below the published floor",
            rule(0, LOWEST_RULE_NUMBER - 1, "10.32.0.0/24", "172.16.32.0/24"),
            INVALID_PARAMETER_VALUE,
            format!(
                "Value (0) for parameter RuleNumber is invalid. Valid values are \
                 {LOWEST_RULE_NUMBER} to {HIGHEST_RULE_NUMBER}."
            ),
        ),
        (
            "a negative rule number",
            rule(0, -7, "10.33.0.0/24", "172.16.33.0/24"),
            INVALID_PARAMETER_VALUE,
            format!(
                "Value (-7) for parameter RuleNumber is invalid. Valid values are \
                 {LOWEST_RULE_NUMBER} to {HIGHEST_RULE_NUMBER}."
            ),
        ),
        (
            "a rule number one past the published ceiling",
            rule(0, HIGHEST_RULE_NUMBER + 1, "10.34.0.0/24", "172.16.34.0/24"),
            INVALID_PARAMETER_VALUE,
            format!(
                "Value (32767) for parameter RuleNumber is invalid. Valid values are \
                 {LOWEST_RULE_NUMBER} to {HIGHEST_RULE_NUMBER}."
            ),
        ),
        (
            "two rules carrying one rule number",
            [
                rule(0, 9, "10.35.0.0/24", "172.16.35.0/24"),
                rule(1, 9, "10.36.0.0/24", "172.16.36.0/24"),
            ]
            .concat(),
            INVALID_PARAMETER_VALUE,
            "Value (9) for parameter RuleNumber is invalid. Each rule number must be unique \
             within the request."
                .to_string(),
        ),
        (
            "a rule carrying no rule number at all",
            partial_rule(
                0,
                &[
                    ("MatchSourceCidr", "10.37.0.0/24"),
                    ("NatCidr", "172.16.37.0/24"),
                ],
            ),
            MISSING_PARAMETER,
            "Each NAT gateway rule must have a rule number".to_string(),
        ),
        (
            "a rule carrying no source range",
            partial_rule(0, &[("RuleNumber", "11"), ("NatCidr", "172.16.38.0/24")]),
            MISSING_PARAMETER,
            "Each NAT gateway rule must have a MatchSourceCidr".to_string(),
        ),
        (
            "a rule carrying no translated range",
            partial_rule(0, &[("RuleNumber", "12"), ("MatchSourceCidr", "10.39.0.0/24")]),
            MISSING_PARAMETER,
            "Each NAT gateway rule must have a NatCidr".to_string(),
        ),
        (
            "a source range with no prefix length at all",
            rule(0, 13, "10.40.0.0", "172.16.40.0/24"),
            INVALID_PARAMETER_VALUE,
            "Value (10.40.0.0) for parameter MatchSourceCidr is invalid. This is not a valid \
             CIDR block."
                .to_string(),
        ),
    ];

    for (case, rules, expected_code, expected_message) in rows {
        let (status, body) = modify(&router, &attachment_id, &rules).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {:?}",
            error_message(&body)
        );
    }

    // Every refusal above wrote nothing: the attachment still carries the rule set the last
    // modification it ADMITTED left on it.
    let (status, body) = read_configuration(&router, &attachment_id).await;
    assert_eq!(
        status, 200,
        "case \"after the refusals\": the get must be served, got {status}: {body}"
    );
    assert_eq!(
        elements(&body, "ruleNumber"),
        vec![HIGHEST_RULE_NUMBER.to_string()],
        "case \"after the refusals\": the stored rule set must be the one that was admitted, got \
         {body}"
    );
    assert_eq!(
        elements(&body, "natCidr"),
        vec!["172.16.31.0/24".to_string()],
        "case \"after the refusals\": the stored NAT range must be the one that was admitted, got \
         {body}"
    );
}

/// RULE: the members a modification carries beside the attachment id and the dry-run flag ARE
/// the modification, so a request that asks for nothing is refused for the parameters it left
/// out, and one that asks both to replace the rule set and to remove it is refused for the pair
/// it cannot carry together ("you can't specify this parameter together with NatGatewayRules") —
/// both read off the request's own form, before anything is written.
#[tokio::test]
async fn a_modification_must_ask_for_something_the_request_can_coherently_ask_for() {
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, "the request form table", 16).await;

    // (case, the fields the request carries beside the id, the code, the sentence)
    let rows: Vec<(&str, Vec<Param>, &str, &str)> = vec![
        (
            "a request carrying the attachment id alone",
            Vec::new(),
            MISSING_PARAMETER,
            NO_MODIFICATION_AT_ALL_MESSAGE,
        ),
        (
            "a request carrying nothing but the dry-run flag",
            vec![param("DryRun", "true")],
            MISSING_PARAMETER,
            NO_MODIFICATION_AT_ALL_MESSAGE,
        ),
        (
            "a request that asks for no removal and for nothing else",
            vec![param("ResetNatGatewayRules", "false")],
            MISSING_PARAMETER,
            NO_MODIFICATION_AT_ALL_MESSAGE,
        ),
        (
            "a request that both removes the rule set and replaces it with one rule",
            [
                vec![param("ResetNatGatewayRules", "true")],
                rule(0, 1, "10.41.0.0/24", "172.16.41.0/24"),
            ]
            .concat(),
            INVALID_PARAMETER_COMBINATION,
            RESET_WITH_RULES_MESSAGE,
        ),
        (
            "a request that both removes the rule set and replaces it with several rules",
            [
                vec![
                    param("ResetNatGatewayRules", "true"),
                    param("NatGatewaySupport", "enable"),
                ],
                rule(0, 2, "10.42.0.0/24", "172.16.42.0/24"),
                rule(1, 3, "10.43.0.0/25", "172.16.43.0/25"),
            ]
            .concat(),
            INVALID_PARAMETER_COMBINATION,
            RESET_WITH_RULES_MESSAGE,
        ),
    ];

    for (case, params, expected_code, expected_message) in rows {
        let (status, body) = modify(&router, &attachment_id, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {:?}",
            error_message(&body)
        );
    }

    let (status, body) = read_configuration(&router, &attachment_id).await;
    assert_eq!(
        status, 200,
        "case \"after the refusals\": the get must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED),
        "case \"after the refusals\": NAT gateway support must still be disabled, got {body}"
    );
    assert!(
        elements(&body, "natCidr").is_empty(),
        "case \"after the refusals\": no rule must have been stored, got {body}"
    );
}

/// RULE: a member the request leaves out keeps the value it held ("if you omit this parameter,
/// the current value doesn't change"), and a configuration the transit gateway is still applying
/// a change to admits no second change ("you can't modify the NAT configuration while NAT
/// gateway support is enabling or disabling"), which is refused for the state the attachment is
/// in rather than applied over the change in flight.
#[tokio::test]
async fn members_left_out_keep_their_values_and_a_change_in_flight_admits_no_second_one() {
    let case = "a change the gateway is still applying";
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, case, 17).await;

    let mut params = rule(0, 40, "10.50.0.0/24", "100.64.50.0/24");
    params.push(param("NatGatewaySupport", "enable"));
    params.push(param("NatSystemRouteSupport", NAT_SYSTEM_ROUTE_SUPPORT_DISABLE));
    let (status, body) = modify(&router, &attachment_id, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the modify must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_ENABLING),
        "case {case:?}: the modify must answer the change being applied, got {body}"
    );

    // The change above is still being applied, so this second one is refused for the state the
    // attachment is in — asked of the state it is ACTUALLY in rather than of a span of the clock.
    let (status, body) = modify(
        &router,
        &attachment_id,
        &[param("NatSystemRouteSupport", NAT_SYSTEM_ROUTE_SUPPORT_ENABLE)],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 while the change is in flight, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        INCORRECT_STATE,
        "case {case:?}: expected {INCORRECT_STATE}, got {body}"
    );
    let expected_message = format!("{attachment_id} is in invalid state");
    assert_eq!(
        error_message(&body),
        expected_message,
        "case {case:?}: expected {expected_message:?}, got {:?}",
        error_message(&body)
    );

    // Poll for the CONDITION the clock owes — support enabled — rather than for a span.
    let deadline = Instant::now() + generous_deadline();
    loop {
        let (status, body) = read_configuration(&router, &attachment_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the get must be served, got {status}: {body}"
        );
        if element(&body, "natGatewaySupport").as_deref() == Some(NAT_GATEWAY_SUPPORT_STATE_ENABLED)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: NAT gateway support must reach 'enabled', last report was {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }

    // One member alone: the rule set and the support it was given are kept, and the support the
    // attachment is ALREADY in is left where it is rather than sent round the transient state
    // again.
    let case = "a modification carrying one member alone";
    let (status, body) = modify(
        &router,
        &attachment_id,
        &[param("NatSystemRouteSupport", NAT_SYSTEM_ROUTE_SUPPORT_ENABLE)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the modify must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_ENABLED),
        "case {case:?}: NAT gateway support must keep the value it held, got {body}"
    );
    assert_eq!(
        element(&body, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        "case {case:?}: the system-route support must be the one the request gave, got {body}"
    );
    assert_eq!(
        elements(&body, "ruleNumber"),
        vec!["40".to_string()],
        "case {case:?}: the rules must keep the values they held, got {body}"
    );
    assert_eq!(
        elements(&body, "natCidr"),
        vec!["100.64.50.0/24".to_string()],
        "case {case:?}: the NAT ranges must keep the values they held, got {body}"
    );

    // And the other way round: a request carrying only a replacement rule set keeps both the
    // support values the attachment holds.
    let case = "a modification carrying a rule set alone";
    let (status, body) = modify(
        &router,
        &attachment_id,
        &rule(0, 41, "10.51.0.0/26", "192.168.51.0/26"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the modify must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_ENABLED),
        "case {case:?}: NAT gateway support must keep the value it held, got {body}"
    );
    assert_eq!(
        element(&body, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        "case {case:?}: the system-route support must keep the value it held, got {body}"
    );
    assert_eq!(
        elements(&body, "ruleNumber"),
        vec!["41".to_string()],
        "case {case:?}: the rules the request gave must replace every rule before them, got \
         {body}"
    );
    assert_eq!(
        elements(&body, "state"),
        vec![TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING.to_string()],
        "case {case:?}: a rule just written must be answered as being applied, got {body}"
    );

    // The replacement settles the way every change does, and what the get reports is the stored
    // record rather than what any one call answered.
    let deadline = Instant::now() + generous_deadline();
    let settled = loop {
        let (status, body) = read_configuration(&router, &attachment_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the get must be served, got {status}: {body}"
        );
        if elements(&body, "state") == vec![TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED.to_string()] {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the replacement rule must reach 'activated', last report was {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    };
    assert_eq!(
        elements(&settled, "natCidr"),
        vec!["192.168.51.0/26".to_string()],
        "case {case:?}: the get must report the NAT range that was stored, got {settled}"
    );
    assert_eq!(
        element(&settled, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_ENABLED),
        "case {case:?}: NAT gateway support must still be enabled, got {settled}"
    );
}
