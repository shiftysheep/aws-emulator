// SPDX-License-Identifier: CC0-1.0

//! How a CONNECTOR write refuses the members that name an IAM role.
//!
//! RULE under test: the role-ARN members of a connector write (`AccessRole`, `LoggingRole`) are
//! held to the IAM role ARN form — a partition, the `iam` namespace, no Region, an account id
//! and a role named after `role` — and a value that is not one is refused in one of two classes
//! a client tells apart by the code it catches:
//!
//! * a value outside that form never reached the service, so it is a PARAMETER refusal: HTTP
//!   400 `ValidationException`, whose `message` (the member the framework's own refusal
//!   renderer writes, and the one this model declares no shape for) states one clause per
//!   member refused, naming the member path and quoting the expression — and nothing of the
//!   value;
//! * a value that form admits but which no IAM role could carry — a role name or a path past
//!   IAM's own bounds on them, a value past the member's declared length ceiling, or a
//!   separator the member's published expression does not admit — is the SERVICE's own
//!   judgement: HTTP 400 `InvalidRequestException` whose `Message` is the fixed
//!   `Invalid <Member> ARN`.
//!
//! Either way nothing is written: a refused create mints no connector and a refused update
//! leaves the stored one exactly as it was. A value a role CAN carry is written and reads back.
//!
//! The rows differ along what the rule generalises over — which member carries the value, which
//! operation writes it, HOW the value misses the form (the prefix, the namespace, the resource
//! type, the Region field, the account id, the role name, whitespace), and each side of IAM's
//! own bounds — rather than along the one request a report cited. The scope is pinned too: the
//! writes this service validates ITSELF keep their own class for a value outside the published
//! expression.
//!
//! Every request goes over the real wire path (`POST /` with
//! `X-Amz-Target: TransferService.<Op>`) through the shared [`crate::harness`], so what is
//! asserted is what an SDK sees.

use serde_json::{json, Value};

use crate::harness::{member_of, Answer, Emulator, ROLE};

/// The expression a parameter clause about one of those members quotes: the IAM role ARN form
/// the validator in front of the connector writes applies, as a clause states it (without the
/// anchors a Smithy pattern is written with).
const APPLIED_ROLE_ARN_PATTERN: &str = r"arn:[a-z-]+:iam::[0-9]{12}:role[:/]\S+";

/// IAM's own bound on a role NAME ("RoleName" of `iam:CreateRole`: maximum length 64).
const ROLE_NAME_MAX: usize = 64;

/// IAM's own bound on a role's PATH ("Path" of `iam:CreateRole`: maximum length 512), counted
/// with the separator that closes it.
const ROLE_PATH_MAX: usize = 512;

/// The prefix every role ARN of this account is written with.
const ROLE_PREFIX: &str = "arn:aws:iam::000000000000:role/";

/// A role ARN whose NAME is `characters` characters long.
fn role_named(characters: usize) -> String {
    format!("{ROLE_PREFIX}{}", "r".repeat(characters))
}

/// A role ARN whose PATH is `characters` characters long, the separator that closes it
/// included.
fn role_under_a_path(characters: usize) -> String {
    format!(
        "{ROLE_PREFIX}{}/transfer",
        "p".repeat(characters.saturating_sub(1))
    )
}

/// The connector a row writes, with `member` carrying `value`: an SFTP connector, which is the
/// least a create has to name.
fn connector_with(member: &str, value: &str) -> Value {
    json!({
        "Url": "sftp://partner.example.com",
        "SftpConfig": {"UserSecretId": "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner-credentials"},
        "AccessRole": ROLE,
        member: value,
    })
}

/// The one clause a parameter refusal states about `member`.
fn clause(member: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {APPLIED_ROLE_ARN_PATTERN}"
    )
}

/// Assert `answer` is the parameter refusal stating exactly `clauses`, in that order, and
/// carries none of the request's own values.
fn assert_parameter_refusal(case: &str, answer: &Answer, clauses: &[String], absent: &[&str]) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected a 400 ValidationException, got {} with body {}",
        answer.status,
        answer.body
    );
    let expected = format!(
        "{} validation error{} detected: {}",
        clauses.len(),
        if clauses.len() == 1 { "" } else { "s" },
        clauses.join("; ")
    );
    let message = member_of(&answer.body, "message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        message, expected,
        "case {case:?}: expected the refusal to state {expected:?}, got {message:?}"
    );
    // The class this model declares no shape for keeps its text in the member the framework
    // wrote it in, so an SDK is never handed two spellings of one text.
    assert!(
        answer.body.get("Message").is_none(),
        "case {case:?}: expected no modelled Message member beside it, got {}",
        answer.body
    );
    for value in absent {
        assert!(
            !value.is_empty() && !message.contains(value),
            "case {case:?}: expected no request data in the refusal, got {message:?} carrying \
             {value:?}"
        );
    }
}

/// Assert `answer` is the service's own refusal of `member`, in its fixed text, with nothing of
/// the request echoed into it.
fn assert_service_refusal(case: &str, answer: &Answer, member: &str, absent: &str) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected a 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );
    let expected = format!("Invalid {member} ARN");
    let message = member_of(&answer.body, "Message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        message, expected,
        "case {case:?}: expected the service's fixed text {expected:?}, got {message:?}"
    );
    assert!(
        answer.body.get("message").is_none(),
        "case {case:?}: this service's own error carries its text in Message alone, got {}",
        answer.body
    );
    assert!(
        !message.contains(absent),
        "case {case:?}: expected no request data in the refusal, got {message:?}"
    );
}

/// How many connectors the store holds.
async fn connectors_held(emulator: &Emulator) -> usize {
    let listed = emulator.call("ListConnectors", json!({})).await;
    assert_eq!(
        listed.status, 200,
        "the listing is served, got {} with body {}",
        listed.status, listed.body
    );
    listed.get("Connectors").as_array().map_or(0, Vec::len)
}

/// RULE: a role ARN outside the form the connector writes hold those members to is a parameter
/// refusal naming the member and quoting the expression, with one clause per member refused,
/// and nothing is written.
///
/// The rows differ along the member that carries the value (the required access role and the
/// optional logging role), the operation that writes it, and HOW the value misses the form: no
/// ARN at all, another namespace, another IAM entity, a Region field an identity ARN never
/// carries, an account that is not an id, a role with no name, whitespace, and a value only a
/// tail of which is a role ARN. The last case carries a bad value on BOTH members, so the
/// envelope counts what it found.
#[tokio::test]
async fn a_role_arn_outside_the_applied_form_is_a_parameter_refusal() {
    let emulator = Emulator::new();
    // A stored connector the update rows address, so a refusal cannot be mistaken for a
    // connector that does not exist.
    let created = emulator
        .call(
            "CreateConnector",
            json!({
                "AccessRole": ROLE,
                "Url": "sftp://partner.example.com",
                "SftpConfig": {"UserSecretId": "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner-credentials"},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the connector every update row addresses is created, got {} with body {}",
        created.status, created.body
    );
    let connector_id = created
        .get("ConnectorId")
        .as_str()
        .unwrap_or_default()
        .to_string();

    // (case, the member, the value it carries)
    let rows: Vec<(&str, &str, String)> = vec![
        ("no ARN at all", "AccessRole", "transfer-s3".to_string()),
        (
            "an ARN of another namespace",
            "AccessRole",
            "arn:aws:transfer:us-east-1:000000000000:role/transfer".to_string(),
        ),
        (
            "an IAM user, which names no role",
            "AccessRole",
            "arn:aws:iam::000000000000:user/transfer".to_string(),
        ),
        (
            "a Region field an identity ARN never carries",
            "AccessRole",
            "arn:aws:iam:us-east-1:000000000000:role/transfer".to_string(),
        ),
        (
            "an account that is no account id",
            "AccessRole",
            "arn:aws:iam::my-account:role/transfer".to_string(),
        ),
        (
            "an account id of too few digits",
            "AccessRole",
            "arn:aws:iam::1:role/transfer".to_string(),
        ),
        (
            "a role with no name",
            "AccessRole",
            "arn:aws:iam::000000000000:role/".to_string(),
        ),
        (
            "whitespace in the role name",
            "AccessRole",
            "arn:aws:iam::000000000000:role/transfer s3".to_string(),
        ),
        (
            "a value only a tail of which is a role ARN",
            "AccessRole",
            format!("role={ROLE}"),
        ),
        (
            "the logging role, which the same form holds",
            "LoggingRole",
            "transfer-logs".to_string(),
        ),
        (
            "the logging role naming another IAM entity",
            "LoggingRole",
            "arn:aws:iam::000000000000:user/transfer".to_string(),
        ),
    ];

    for (case, member, value) in rows {
        let wire = member[..1].to_lowercase() + &member[1..];
        let create = emulator
            .call("CreateConnector", connector_with(member, &value))
            .await;
        assert_parameter_refusal(
            &format!("CreateConnector: {case}"),
            &create,
            &[clause(&wire)],
            &[value.as_str()],
        );

        let mut update = json!({"ConnectorId": &connector_id});
        update[member] = json!(&value);
        let updated = emulator.call("UpdateConnector", update).await;
        assert_parameter_refusal(
            &format!("UpdateConnector: {case}"),
            &updated,
            &[clause(&wire)],
            &[value.as_str()],
        );
    }

    // Both members outside the form: the envelope counts the clauses it found, in the order the
    // input declares the members.
    let both = emulator
        .call(
            "CreateConnector",
            json!({
                "Url": "sftp://partner.example.com",
                "SftpConfig": {"UserSecretId": "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner-credentials"},
                "AccessRole": "transfer-s3",
                "LoggingRole": "transfer-logs",
            }),
        )
        .await;
    assert_parameter_refusal(
        "both roles outside the form",
        &both,
        &[clause("accessRole"), clause("loggingRole")],
        &["transfer-s3", "transfer-logs"],
    );

    // Nothing above was written: the store still holds exactly the one connector the suite
    // created, and its access role is the one it was created with.
    assert_eq!(
        connectors_held(&emulator).await,
        1,
        "a refused write mints no connector"
    );
    let described = emulator
        .call("DescribeConnector", json!({"ConnectorId": &connector_id}))
        .await;
    assert_eq!(
        member_of(described.get("Connector"), "AccessRole").as_str(),
        Some(ROLE),
        "a refused update leaves the stored connector as it was, got {}",
        described.body
    );

    // The scope: a write this service validates ITSELF keeps its own class for a value outside
    // the member's PUBLISHED expression, so the narrower form is not applied service-wide.
    let user = emulator
        .call(
            "CreateUser",
            json!({
                "ServerId": crate::harness::UNMINTED_SERVER_ID,
                "UserName": "u-role",
                "Role": "arn:aws:iam::000000000000:user/not-a-role",
            }),
        )
        .await;
    assert_service_refusal(
        "a user write, which this service validates itself",
        &user,
        "Role",
        "not-a-role",
    );
}

/// RULE: a role ARN the applied form admits but that no IAM role could carry is the service's
/// own client error, in its fixed text naming the member — never the parameter class and never
/// an accepted write.
///
/// The rows differ along WHY no role could carry the value — a role name past IAM's bound on
/// one, a path past IAM's bound on one, a value far past the member's declared length ceiling,
/// and the separator the member's published expression does not admit — crossed with the member
/// and with the operation that writes it.
#[tokio::test]
async fn a_role_arn_no_role_could_carry_is_the_services_own_refusal() {
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "CreateConnector",
            json!({
                "AccessRole": ROLE,
                "Url": "sftp://partner.example.com",
                "SftpConfig": {"UserSecretId": "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner-credentials"},
            }),
        )
        .await;
    let connector_id = created
        .get("ConnectorId")
        .as_str()
        .unwrap_or_default()
        .to_string();

    // (case, the value)
    let rows: Vec<(&str, String)> = vec![
        (
            "a role name one character past IAM's bound on one",
            role_named(ROLE_NAME_MAX + 1),
        ),
        (
            "a path one character past IAM's bound on one",
            role_under_a_path(ROLE_PATH_MAX + 1),
        ),
        (
            "a value far past the member's declared length ceiling",
            role_named(2100),
        ),
        (
            "the colon separator the published expression does not admit",
            "arn:aws:iam::000000000000:role:transfer".to_string(),
        ),
    ];

    for (case, value) in rows {
        for member in ["AccessRole", "LoggingRole"] {
            let create = emulator
                .call("CreateConnector", connector_with(member, &value))
                .await;
            assert_service_refusal(
                &format!("CreateConnector {member}: {case}"),
                &create,
                member,
                &value,
            );

            let mut update = json!({"ConnectorId": &connector_id});
            update[member] = json!(&value);
            let updated = emulator.call("UpdateConnector", update).await;
            assert_service_refusal(
                &format!("UpdateConnector {member}: {case}"),
                &updated,
                member,
                &value,
            );
        }
    }

    assert_eq!(
        connectors_held(&emulator).await,
        1,
        "a refused write mints no connector"
    );
}

/// RULE: a role ARN a role COULD carry is written and reads back, so the two refusals above are
/// about the values they name and nothing wider.
///
/// The rows span the accepted side of each bound the refusals are stated at — a role name at
/// IAM's own bound, a path at it, a role under a path as a service-linked role is written — and
/// another partition, each carried on both members and read back through `DescribeConnector`.
#[tokio::test]
async fn a_role_arn_a_role_could_carry_is_written_and_reads_back() {
    let emulator = Emulator::new();

    // (case, the value)
    let rows: Vec<(&str, String)> = vec![
        ("a role ARN as IAM writes one", ROLE.to_string()),
        ("a role name at IAM's own bound", role_named(ROLE_NAME_MAX)),
        ("a path at IAM's own bound", role_under_a_path(ROLE_PATH_MAX)),
        (
            "a role under a path, as a service-linked role is written",
            "arn:aws:iam::000000000000:role/service-role/transfer".to_string(),
        ),
        (
            "a role of another partition",
            "arn:aws-us-gov:iam::000000000000:role/transfer".to_string(),
        ),
    ];

    for (case, value) in rows {
        let created = emulator
            .call("CreateConnector", connector_with("AccessRole", &value))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be served, got {} with body {}",
            created.status, created.body
        );
        let connector_id = created
            .get("ConnectorId")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let described = emulator
            .call("DescribeConnector", json!({"ConnectorId": &connector_id}))
            .await;
        assert_eq!(
            member_of(described.get("Connector"), "AccessRole").as_str(),
            Some(value.as_str()),
            "case {case:?}: expected the access role to read back, got {}",
            described.body
        );

        // The same value on the optional member, through the update that sets it.
        let updated = emulator
            .call(
                "UpdateConnector",
                json!({"ConnectorId": &connector_id, "LoggingRole": &value}),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected the update to be served, got {} with body {}",
            updated.status, updated.body
        );
        let described = emulator
            .call("DescribeConnector", json!({"ConnectorId": &connector_id}))
            .await;
        assert_eq!(
            member_of(described.get("Connector"), "LoggingRole").as_str(),
            Some(value.as_str()),
            "case {case:?}: expected the logging role to read back, got {}",
            described.body
        );
    }
}
