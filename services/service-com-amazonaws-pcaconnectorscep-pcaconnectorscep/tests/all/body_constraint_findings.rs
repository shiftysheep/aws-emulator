// SPDX-License-Identifier: CC0-1.0

//! What the body-schema validator in front of this service FINDS about a value its request
//! body carried, for every class of rule the model states about one — and what it finds about
//! a value sent inside a member the model types as a UNION.
//!
//! The rule under test: a refused body is answered HTTP 400 `ValidationException` whose
//! lower-case `message` is one bracketed list of that layer's findings, one per rule each
//! value broke — the expression a string is outside, the bound it is past or under, each
//! phrased against the modelled schema of the member the value was sent for — and a value
//! sent inside a union-typed member is reported as the CHOICE it failed instead: how many of
//! that union's schemas the instance matched, out of how many the model declares, with no
//! finding about the member inside it.
//!
//! The rows differ along what the rule generalises over: the constraint CLASS a value breaks
//! (a `@pattern`, a `@length` ceiling, a `@length` floor, two at once), which member and
//! therefore which bound and expression the finding names, the DEPTH the value sits at (a
//! top-level body member, a member inside the union member's structure), and both published
//! bounds of a member with each of the values either side of them. The recorded refusals are
//! two rows: the `VpcEndpointId` one character past its ceiling, and the Intune domain outside
//! its expression.
//!
//! Every bound and expression below is quoted from the model
//! (`smithy_query(query="operation",operation="CreateConnector",model_path="services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/smithy-model/com-amazonaws-pcaconnectorscep-pcaconnectorscep.json")`
//! and `smithy_query(query="shape",shape="MobileDeviceManagement,IntuneConfiguration,AzureDomain,AzureApplicationId,VpcEndpointId,ClientToken,CertificateAuthorityArn")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, new_router, Answer};

/// The Region every call of this suite is addressed at and signed for.
const REGION: &str = "eu-west-2";

/// `CertificateAuthorityArn`'s published pattern, with `@length(5, 200)`.
const CERTIFICATE_AUTHORITY_ARN_PATTERN: &str = r"^arn:aws(-[a-z]+)*:acm-pca:[a-z]+(-[a-z]+)+-[1-9]\d*:\d{12}:certificate-authority\/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$";

/// The lower published bound of `CertificateAuthorityArn`.
const CA_ARN_MIN_LENGTH: usize = 5;

/// `VpcEndpointId`'s published pattern, with `@length(13, 22)`.
const VPC_ENDPOINT_ID_PATTERN: &str = r"^vpce-[0-9a-f]{8}([0-9a-f]{9})?$";

/// The published bounds of `VpcEndpointId`.
const VPC_ENDPOINT_ID_MIN_LENGTH: usize = 13;
const VPC_ENDPOINT_ID_MAX_LENGTH: usize = 22;

/// The upper published bound of `ClientToken`, whose expression admits any run of printable
/// ASCII characters, so a value past that bound breaks the bound alone.
const CLIENT_TOKEN_MAX_LENGTH: usize = 64;

/// The upper published bound of `AzureDomain`.
const AZURE_DOMAIN_MAX_LENGTH: usize = 256;

/// The alternatives the union `MobileDeviceManagement` declares: one, `Intune`.
const INTUNE_ALTERNATIVES: usize = 1;

/// A private-CA ARN `CertificateAuthorityArn`'s own pattern admits, for the rows whose refusal
/// is about another member.
const CA_ARN: &str =
    "arn:aws:acm-pca:eu-west-2:000000000000:certificate-authority/11111111-2222-3333-4444-555555555555";

/// An Azure application id its own pattern and bounds admit, likewise.
const AZURE_APPLICATION_ID: &str = "0123456789ab-cdef-0123-4567-89abcdef0123";

/// A VPC endpoint id at the LOWER published bound of `VpcEndpointId`, which its expression
/// admits: `vpce-` and eight hexadecimal characters.
const VPC_ENDPOINT_ID_AT_MIN: &str = "vpce-0a1b2c3d";

/// One at the UPPER published bound, which its expression also admits: the same with the
/// optional nine further characters.
const VPC_ENDPOINT_ID_AT_MAX: &str = "vpce-0a1b2c3d4e5f60718";

/// The finding that layer states for a string outside its member's expression.
fn pattern_finding(pattern: &str, value: &str) -> String {
    format!("ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"")
}

/// The finding it states for a string past its member's `@length` ceiling.
fn too_long_finding(value: &str, max: usize) -> String {
    format!(
        "string \"{value}\" is too long (length: {}, maximum allowed: {max})",
        value.chars().count()
    )
}

/// The finding it states for a string under its member's `@length` floor.
fn too_short_finding(value: &str, min: usize) -> String {
    format!(
        "string \"{value}\" is too short (length: {}, required minimum: {min})",
        value.chars().count()
    )
}

/// The clause it states for an instance validated against a CHOICE of schemas that matches
/// none of them: the counts, and nothing of the value.
fn choice_finding(alternatives: usize) -> String {
    format!("instance failed to match exactly one schema (matched 0 out of {alternatives})")
}

/// The whole message: that layer's findings inside ONE pair of brackets.
fn listed(findings: &[String]) -> String {
    format!("[{}]", findings.join(", "))
}

/// One row: the body a request carries, and the message the rule requires for it.
struct Row {
    name: &'static str,
    body: Value,
    expected: String,
}

/// The rows whose body breaks a rule about ONE value, where the ORDER the findings are listed
/// in is part of the answer: that layer states the floor a value is under first, then the
/// expression it is outside, then the ceiling it is past.
fn one_value_rows() -> Vec<Row> {
    // One character past `VpcEndpointId`'s ceiling, which its expression therefore also
    // refuses (the expression admits 13 or 22 characters and nothing between or beyond).
    let past_ceiling = "vpce-0a1b2c3d4e5f607182";
    // One character under its floor, likewise outside the expression.
    let under_floor = "vpce-0a1b2c3";
    // A `ClientToken` past its own ceiling whose characters its expression admits, so the one
    // rule it breaks is the bound.
    let long_token = "t".repeat(CLIENT_TOKEN_MAX_LENGTH + 1);
    // A `CertificateAuthorityArn` under its floor.
    let short_ca = "arn:";
    vec![
        Row {
            name: "a VpcEndpointId one character past its length ceiling (recorded)",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "VpcEndpointId": past_ceiling,
            }),
            expected: listed(&[
                pattern_finding(VPC_ENDPOINT_ID_PATTERN, past_ceiling),
                too_long_finding(past_ceiling, VPC_ENDPOINT_ID_MAX_LENGTH),
            ]),
        },
        Row {
            name: "a VpcEndpointId one character under its length floor",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "VpcEndpointId": under_floor,
            }),
            expected: listed(&[
                too_short_finding(under_floor, VPC_ENDPOINT_ID_MIN_LENGTH),
                pattern_finding(VPC_ENDPOINT_ID_PATTERN, under_floor),
            ]),
        },
        Row {
            name: "a VpcEndpointId its expression refuses inside both bounds",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "VpcEndpointId": "vpce-zzzzzzzzz",
            }),
            expected: listed(&[pattern_finding(VPC_ENDPOINT_ID_PATTERN, "vpce-zzzzzzzzz")]),
        },
        Row {
            name: "a ClientToken past its ceiling whose characters its expression admits",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "ClientToken": long_token,
            }),
            expected: listed(&[too_long_finding(&long_token, CLIENT_TOKEN_MAX_LENGTH)]),
        },
        Row {
            name: "a CertificateAuthorityArn under its floor",
            body: json!({ "CertificateAuthorityArn": short_ca }),
            expected: listed(&[
                too_short_finding(short_ca, CA_ARN_MIN_LENGTH),
                pattern_finding(CERTIFICATE_AUTHORITY_ARN_PATTERN, short_ca),
            ]),
        },
    ]
}

/// The rows whose refused value sits INSIDE the union-typed member, whatever rule it broke and
/// whichever member of the union's structure carried it.
fn union_rows() -> Vec<Row> {
    let long_domain = "d".repeat(AZURE_DOMAIN_MAX_LENGTH + 1);
    vec![
        Row {
            name: "an Intune domain outside its expression (recorded)",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "MobileDeviceManagement": {
                    "Intune": {
                        "AzureApplicationId": AZURE_APPLICATION_ID,
                        "Domain": "corp-1.example_test.com!",
                    }
                },
            }),
            expected: listed(&[choice_finding(INTUNE_ALTERNATIVES)]),
        },
        Row {
            name: "an Intune domain past its length ceiling",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "MobileDeviceManagement": {
                    "Intune": {
                        "AzureApplicationId": AZURE_APPLICATION_ID,
                        "Domain": long_domain,
                    }
                },
            }),
            expected: listed(&[choice_finding(INTUNE_ALTERNATIVES)]),
        },
        Row {
            name: "an empty Intune application id, under its floor and outside its expression",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "MobileDeviceManagement": {
                    "Intune": {
                        "AzureApplicationId": "",
                        "Domain": "example.onmicrosoft.com",
                    }
                },
            }),
            expected: listed(&[choice_finding(INTUNE_ALTERNATIVES)]),
        },
        Row {
            name: "both members of the Intune structure refused at once",
            body: json!({
                "CertificateAuthorityArn": CA_ARN,
                "MobileDeviceManagement": {
                    "Intune": {
                        "AzureApplicationId": "not-an-application-id!!",
                        "Domain": "not a domain",
                    }
                },
            }),
            expected: listed(&[choice_finding(INTUNE_ALTERNATIVES)]),
        },
    ]
}

async fn send(router: &MultiServiceRouter, body: &Value) -> Answer {
    harness::call(router, REGION, "POST", "/connectors", Some(body.clone())).await
}

/// The `message` a refused body carries: the layer that reads the body keys it at the
/// lower-case member, which is where a client reads this refusal.
fn stated(answer: &Answer) -> &str {
    answer.body["message"].as_str().unwrap_or_default()
}

/// Assert one row: the status, the error code and the whole bracketed list.
async fn assert_row(router: &MultiServiceRouter, row: &Row) {
    let case = row.name;
    let answer = send(router, &row.body).await;
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {} / {:?}",
        answer.status,
        answer.body
    );
    let message = stated(&answer);
    assert_eq!(
        message, row.expected,
        "case {case:?}: expected the body validator's findings {:?}, got {message:?}",
        row.expected
    );
    // What this wording is NOT: the envelope a value bound to the REQUEST LINE is refused in,
    // which counts the clauses and names each member.
    assert!(
        !message.contains("validation error") && !message.contains(" at '"),
        "case {case:?}: a refused body names no member and counts nothing, got {message:?}"
    );
}

/// Every class of rule the model states about a body value is reported by that layer's own
/// finding for the class, and a value breaking two is reported by both, in the layer's order.
#[tokio::test]
async fn every_constraint_class_a_body_value_breaks_gets_its_own_finding() {
    let (router, _engine) = new_router();
    for row in one_value_rows() {
        assert_row(&router, &row).await;
    }
}

/// A value sent inside the union-typed member is reported as the choice it failed, whatever
/// rule it broke and whichever member of the union's structure carried it — never by a finding
/// naming that member's own expression or bound.
#[tokio::test]
async fn a_value_inside_a_union_member_is_reported_as_the_choice_it_failed() {
    let (router, _engine) = new_router();
    for row in union_rows() {
        assert_row(&router, &row).await;
        let answer = send(&router, &row.body).await;
        let message = stated(&answer);
        assert!(
            !message.contains("ECMA 262") && !message.contains("string \""),
            "case {:?}: a choice states its own outcome and no value, got {message:?}",
            row.name
        );
    }
}

/// Findings about SEVERAL refused values are listed together inside the one pair of brackets —
/// including the choice clause for the union member beside a finding about a top-level one.
///
/// Compared as a SET: which values are reported is the rule, the order the validating walk
/// reached them in is not.
#[tokio::test]
async fn findings_about_several_refused_values_are_listed_together() {
    let (router, _engine) = new_router();
    let long_token = "t".repeat(CLIENT_TOKEN_MAX_LENGTH + 1);
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "a top-level value beside the union member",
            json!({
                "CertificateAuthorityArn": CA_ARN,
                "VpcEndpointId": "vpce-zzzzzzzzz",
                "MobileDeviceManagement": {
                    "Intune": {
                        "AzureApplicationId": AZURE_APPLICATION_ID,
                        "Domain": "not a domain",
                    }
                },
            }),
            vec![
                pattern_finding(VPC_ENDPOINT_ID_PATTERN, "vpce-zzzzzzzzz"),
                choice_finding(INTUNE_ALTERNATIVES),
            ],
        ),
        (
            "two top-level values, one of them breaking two rules",
            json!({
                "CertificateAuthorityArn": "not-an-arn",
                "ClientToken": long_token,
            }),
            vec![
                pattern_finding(CERTIFICATE_AUTHORITY_ARN_PATTERN, "not-an-arn"),
                too_long_finding(&long_token, CLIENT_TOKEN_MAX_LENGTH),
            ],
        ),
    ];

    for (case, body, findings) in rows {
        let answer = send(&router, &body).await;
        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {} / {:?}",
            answer.status,
            answer.body
        );
        let message = stated(&answer);
        // Either order of the two values, so the rule under test is which findings the one
        // list holds and not the order the validating walk reached the values in. The list is
        // compared whole rather than split on its separator, because a finding that quotes a
        // bound carries that separator itself.
        let [first, second] = [&findings[0], &findings[1]];
        let orders = [
            listed(&[first.clone(), second.clone()]),
            listed(&[second.clone(), first.clone()]),
        ];
        assert!(
            orders.contains(&message.to_string()),
            "case {case:?}: expected one finding per refused value, in either order ({orders:?}), \
             got {message:?}"
        );
    }
}

/// The other side of the rule: a value AT either published bound of `VpcEndpointId` is refused
/// by nothing, so the bounds the findings above name are the model's and not this layer's.
#[tokio::test]
async fn a_value_at_either_published_bound_is_admitted() {
    let (router, _engine) = new_router();
    for (case, value, length) in [
        ("at the length floor", VPC_ENDPOINT_ID_AT_MIN, VPC_ENDPOINT_ID_MIN_LENGTH),
        ("at the length ceiling", VPC_ENDPOINT_ID_AT_MAX, VPC_ENDPOINT_ID_MAX_LENGTH),
    ] {
        assert_eq!(
            value.chars().count(),
            length,
            "case {case:?}: the case must sit exactly at the published bound, got {value:?}"
        );
        let answer = send(
            &router,
            &json!({ "CertificateAuthorityArn": CA_ARN, "VpcEndpointId": value }),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (202, ""),
            "case {case:?}: expected the create to be admitted, got {} / {:?}",
            answer.status,
            answer.body
        );
    }
}
