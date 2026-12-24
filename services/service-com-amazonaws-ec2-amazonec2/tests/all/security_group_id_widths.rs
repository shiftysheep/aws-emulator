// SPDX-License-Identifier: CC0-1.0

//! How `DescribeSecurityGroups` CLASSIFIES a `GroupIds` entry it cannot resolve, driven over
//! the wire the service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded`
//! POST whose body carries `Action=DescribeSecurityGroups`, answered with XML (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! RULE: a value EC2 can READ as a security group id — the kind's prefix and a non-empty run
//! of lowercase hexadecimal digits, at ANY width, because the width is not what decides the
//! class — is LOOKED UP, and a group the account holds none of under it is reported
//! `InvalidGroup.NotFound` with `The security group '<id>' does not exist`. Only a value EC2
//! cannot read is refused `InvalidGroupId.Malformed` with `Invalid id: "<value>"`: one outside
//! that alphabet, and one printed at the long form's width whose obfuscated identifier this
//! service never issued, which it decodes before it resolves anything.
//!
//! The two tables below span what the rule generalises over — the WIDTH of the digits (the
//! clipped id a caller cuts, the value one digit too long it pastes, and both widths EC2
//! prints) and the WAY a value leaves the alphabet (a word, a letter outside hexadecimal, an
//! upper-case digit, another kind's prefix, no digits at all) — so the one width a recording
//! happens to carry is one row among many rather than the specification. The round trip at the
//! end reads the ids this account WAS issued back, so the reading refuses nothing EC2 minted.
//!
//! The codes and sentences are spelled out here as literals rather than read from the
//! service's own constants: a suite importing those would pass by agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message, indexed};
use super::wire::param;

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The code EC2 answers a group id it can read but holds no group under.
const NOT_FOUND: &str = "InvalidGroup.NotFound";

/// The code EC2 answers a value it cannot read as a security group id at all.
const MALFORMED: &str = "InvalidGroupId.Malformed";

/// One `DescribeSecurityGroups` call naming `group_ids`, as its HTTP status and XML body.
async fn describe_ids(router: &MultiServiceRouter, group_ids: &[&str]) -> (u16, String) {
    super::ec2_query::call(
        router,
        REGION,
        "DescribeSecurityGroups",
        &indexed("GroupId", group_ids),
    )
    .await
}

/// RULE: every value in EC2's id alphabet is resolved whatever its width, so one the account
/// holds no group under is reported as the group that does not exist — never as a value that
/// is no id.
#[tokio::test]
async fn an_id_in_ec2s_alphabet_is_looked_up_at_every_width() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the id the request names). Every row is in the alphabet; the rows differ along
    // the width of the digits, including both widths EC2 prints.
    let cases = [
        ("one digit, the shortest clip there is", "sg-0"),
        ("a clipped id of five digits", "sg-12345"),
        ("a clipped id of seven digits", "sg-0a1b2c3"),
        ("one digit past the short form", "sg-012345678"),
        ("one digit short of the long form", "sg-0123456789abcde"),
        ("one digit past the long form", "sg-0123456789abcdef01"),
        ("the short form EC2 retired", "sg-0123abcd"),
        (
            "the long form, carrying an identifier the mint has already spent",
            "sg-00000000000000001",
        ),
    ];

    for (case, value) in cases {
        let (status, body) = describe_ids(&router, &[value]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {value}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            NOT_FOUND,
            "case {case:?}: expected {NOT_FOUND} for {value}, got {} with body {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            format!("The security group '{value}' does not exist"),
            "case {case:?}: expected EC2's absent-group sentence naming {value}, got {:?}",
            error_message(&body)
        );
    }
}

/// RULE: a value EC2 cannot read as a security group id — outside the alphabet, or a long-form
/// identifier this service never issued — is refused as unreadable, quoting the value the
/// request sent.
#[tokio::test]
async fn a_value_ec2_cannot_read_as_a_group_id_is_refused_as_unreadable() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the value the request names). The rows differ along the way the value leaves the
    // id alphabet, and along the long form's own decode.
    let cases = [
        ("a word in place of the digits", "sg-nope"),
        ("a long form carrying no hexadecimal", "sg-zzzzzzzzzzzzzzzzz"),
        ("a letter outside hexadecimal", "sg-0a1b2c3g"),
        ("upper-case digits at a clipped width", "sg-0A1B2C3"),
        ("another kind's prefix", "vpc-0a1b2c3"),
        ("the prefix with no digits at all", "sg-"),
        ("no prefix at all", "0123456789abcdef0"),
        (
            "the long-id shape documentation examples use, which the mint never reached",
            "sg-0123456789abcdef0",
        ),
        ("the top of the long form", "sg-fffffffffffffffff"),
    ];

    for (case, value) in cases {
        let (status, body) = describe_ids(&router, &[value]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {value}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            MALFORMED,
            "case {case:?}: expected {MALFORMED} for {value}, got {} with body {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            format!("Invalid id: \"{value}\""),
            "case {case:?}: expected EC2's unreadable-id sentence quoting {value}, got {:?}",
            error_message(&body)
        );
    }
}

/// RULE: the reading refuses nothing EC2 issued — a group this account created reads back by
/// the id the service minted for it, and an unresolvable id named BESIDE it is still the one
/// the refusal names.
#[tokio::test]
async fn a_group_the_account_holds_still_reads_back_by_its_minted_id() {
    let (router, _engine) = super::ec2_query::emulator();

    let (status, created) = super::ec2_query::call(
        &router,
        REGION,
        "CreateSecurityGroup",
        &[
            param("GroupName", "id-width-reading-group"),
            param("GroupDescription", "read back by its minted id"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the group: expected HTTP 200, got {status} with body {created}"
    );
    let minted = element(&created, "groupId").expect("a create answers the id it minted");

    let (status, body) = describe_ids(&router, &[&minted]).await;
    assert_eq!(
        status, 200,
        "case 'the id the mint issued': expected HTTP 200 for {minted}, got {status} \
         with body {body}"
    );
    assert!(
        body.contains(&minted),
        "case 'the id the mint issued': expected the report to carry {minted}, got {body}"
    );

    // A clipped id beside it is in the alphabet, so the pair is still resolved rather than
    // refused as unreadable, and the group that is not there is the one named.
    let (status, body) = describe_ids(&router, &[&minted, "sg-0a1b2c3"]).await;
    assert_eq!(
        status, 400,
        "case 'a minted id beside a clipped one': expected HTTP 400, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        NOT_FOUND,
        "case 'a minted id beside a clipped one': expected {NOT_FOUND}, got {} with body {body}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        "The security group 'sg-0a1b2c3' does not exist",
        "case 'a minted id beside a clipped one': expected the sentence to name the clipped id, \
         got {:?}",
        error_message(&body)
    );
}
