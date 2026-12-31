// SPDX-License-Identifier: CC0-1.0

//! The SECRET an SFTP connector reads its user's credentials out of: how a connector write
//! names it, and which of that secret's versions a connection reads.
//!
//! Three rules, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! 1. `SftpConfig.UserSecretId` names the secret by its ARN — "the identifier must be the
//!    Amazon Resource Name (ARN) of the secret" — so a connector write carrying anything else
//!    is refused with HTTP 400 `ValidationException` whose message is this service's counted
//!    constraint envelope over one clause naming the member path and quoting the expression,
//!    and nothing is written: no connector is minted by a refused create, and a refused update
//!    leaves the connector the secret it already had
//!    ([`a_connector_write_names_its_secret_by_the_secrets_arn`]);
//! 2. `OrderedUserSecretVersionStages` must not repeat a staging label: a list that does names
//!    one version twice, which the service refuses with its modelled `InvalidRequestException`
//!    — and the connector keeps the stage list it already had
//!    ([`a_repeated_secret_version_stage_is_refused_and_changes_nothing`]);
//! 3. a connection on the connector "attempts to retrieve the SFTP user's credentials from
//!    each version stage in the order listed", and is opened with the first listed version it
//!    can establish a session with — which is what lets the secret be rotated under a running
//!    connector without interrupting it
//!    ([`a_connection_offers_the_first_version_stage_it_can_establish_a_session_with`]).
//!
//! The rows differ along what each rule generalises over: which part of the ARN a value breaks
//! and the forms a secret is really referred to by (rule 1), which label is repeated and where
//! in the list it sits (rule 2), and which listed stage the secret holds a version at and
//! whether that version's credentials authenticate (rule 3). Rule 3 mounts Secrets Manager
//! beside this service ([`Target`]), because the credentials a session offers are read out of
//! the real emulated secret.

use serde_json::{json, Value};

use crate::connector_gated_workflow::{key_pair, secrets_manager, Target, DEFAULT_SESSION_USER};
use crate::harness::{member_of, Answer, Emulator, ROLE};

/// `Status`'s two documented values ("Returns OK for successful test, or ERROR if the test
/// fails").
const STATUS_OK: &str = "OK";
const STATUS_ERROR: &str = "ERROR";

/// The error code a parameter the validator in front of this service refuses travels under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code this service's own judgement of a request travels under
/// (`smithy_query(query="operation",operation="UpdateConnector")` lists
/// `InvalidRequestException` for both connector writes).
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// A `UserSecretId` in the form the member requires.
const SECRET_ARN: &str = "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner";

/// The expression the refusal of rule 1 quotes: the ARN of a secret in Secrets Manager,
/// written here as the rule rather than read out of the code under test.
const USER_SECRET_PATTERN: &str =
    r"arn:[\w-]+:secretsmanager:[\w-]+:[0-9]{12}:secret:[0-9a-zA-Z-\/_+=.@!]+";

/// The whole message a refusal of ONE constraint carries: the AWS envelope over the clause
/// naming the member path and the requirement.
fn one_violation(path: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The sentence this service refuses a repeated staging label with — the whole of it fixed
/// text about the member's own rule.
const DUPLICATE_STAGES_MESSAGE: &str =
    "OrderedUserSecretVersionStages must not contain duplicate values";

/// One `CreateConnector` carrying `sftp_config`.
async fn create(emulator: &Emulator, sftp_config: Value) -> Answer {
    emulator
        .call(
            "CreateConnector",
            json!({
                "AccessRole": ROLE,
                "Url": "sftp://partner.example.com",
                "SftpConfig": sftp_config,
            }),
        )
        .await
}

/// One `UpdateConnector` carrying `sftp_config`.
async fn update(emulator: &Emulator, connector_id: &str, sftp_config: Value) -> Answer {
    emulator
        .call(
            "UpdateConnector",
            json!({"ConnectorId": connector_id, "SftpConfig": sftp_config}),
        )
        .await
}

/// The `ConnectorId` of a create asserted to have succeeded.
fn created_id(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected CreateConnector 200, got {} with body {}",
        answer.status, answer.body
    );
    answer
        .get("ConnectorId")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ConnectorId, got {}", answer.body))
        .to_string()
}

/// The `SftpConfig` a later read reports for `connector_id`.
async fn described_sftp_config(emulator: &Emulator, case: &str, connector_id: &str) -> Value {
    let answer = emulator
        .call("DescribeConnector", json!({"ConnectorId": connector_id}))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected DescribeConnector 200, got {} with body {}",
        answer.status, answer.body
    );
    member_of(answer.get("Connector"), "SftpConfig").clone()
}

/// How many connectors the store holds, read back through `ListConnectors`.
async fn listed_connectors(emulator: &Emulator, case: &str) -> usize {
    let answer = emulator.call("ListConnectors", json!({})).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListConnectors 200, got {} with body {}",
        answer.status, answer.body
    );
    answer
        .get("Connectors")
        .as_array()
        .map_or(0, |connectors| connectors.len())
}

/// Assert `answer` is a refusal carrying `code` and stating `message`, read from the member
/// that class of error carries its text in: the framework's `message` for a constraint
/// refusal, this model's own `Message` for one of its modelled errors.
fn assert_refused(case: &str, answer: &Answer, code: &str, message: &str) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, code),
        "case {case:?}: expected 400 {code}, got {} with body {}",
        answer.status,
        answer.body
    );
    let stated = ["Message", "message"]
        .iter()
        .find_map(|member| member_of(&answer.body, member).as_str())
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        stated, message,
        "case {case:?}: expected the refusal to state {message:?}, got {stated:?}"
    );
}

/// RULE: the value `UserSecretId` names must be the ARN of a Secrets Manager secret; a value
/// outside that class is refused with the one clause naming the member path and the
/// expression, and neither connector write stores anything for it.
///
/// The rows differ along WHICH part of the ARN the value breaks — the prefix, the service
/// namespace, the resource type, the account id's digits — and along the forms a secret is
/// really referred to by: the bare name a caller mis-specifies, a name under a path, and the
/// ARN forms a stored secret answers with, including the punctuation a secret's name may
/// carry.
#[tokio::test]
async fn a_connector_write_names_its_secret_by_the_secrets_arn() {
    // (case, the UserSecretId, whether the member can hold it)
    let rows: &[(&str, &str, bool)] = &[
        (
            "the ARN of a secret, as Secrets Manager answers one",
            "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner-AbCdEf",
            true,
        ),
        (
            "the same ARN in another partition and Region",
            "arn:aws-us-gov:secretsmanager:us-gov-west-1:000000000000:secret:sftp-partner",
            true,
        ),
        (
            "a secret named under a path, with the punctuation its name may carry",
            "arn:aws:secretsmanager:eu-west-1:000000000000:secret:aws/transfer/partner_1+2=3.4@5!",
            true,
        ),
        ("a bare secret name", "sftp-partner-login", false),
        ("a bare name carrying a path", "aws/transfer/partner", false),
        (
            "an ARN of another service",
            "arn:aws:ssm:us-east-1:000000000000:parameter/sftp-partner",
            false,
        ),
        (
            "a Secrets Manager ARN of another resource type",
            "arn:aws:secretsmanager:us-east-1:000000000000:rotation:sftp-partner",
            false,
        ),
        (
            "an account id of fewer digits",
            "arn:aws:secretsmanager:us-east-1:1:secret:sftp-partner",
            false,
        ),
        (
            "an ARN naming no secret at all",
            "arn:aws:secretsmanager:us-east-1:000000000000:secret:",
            false,
        ),
        (
            "a value only a tail of which is such an ARN",
            "secret=arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner",
            false,
        ),
    ];
    let refusal = one_violation(
        "sftpConfig.userSecretId",
        &format!("Member must satisfy regular expression pattern: {USER_SECRET_PATTERN}"),
    );

    for (case, value, held) in rows {
        // The CREATE: a value the member cannot hold mints no connector at all.
        let emulator = Emulator::new();
        let answer = create(&emulator, json!({"UserSecretId": value})).await;
        if *held {
            let connector_id = created_id(case, &answer);
            let reported = described_sftp_config(&emulator, case, &connector_id).await;
            let stored = member_of(&reported, "UserSecretId").as_str().unwrap_or_default();
            assert_eq!(
                stored, *value,
                "case {case:?}: expected the connector to report the secret it was created \
                 with, got {stored:?}"
            );
        } else {
            assert_refused(case, &answer, VALIDATION_EXCEPTION, &refusal);
            let held_connectors = listed_connectors(&emulator, case).await;
            assert_eq!(
                held_connectors, 0,
                "case {case:?}: expected a refused create to mint no connector, got \
                 {held_connectors}"
            );
        }

        // The UPDATE: the same requirement, and a refused update leaves the connector the
        // secret it already had.
        let emulator = Emulator::new();
        let answer = create(&emulator, json!({"UserSecretId": SECRET_ARN})).await;
        let connector_id = created_id(case, &answer);
        let answer = update(&emulator, &connector_id, json!({"UserSecretId": value})).await;
        if *held {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected UpdateConnector 200, got {} with body {}",
                answer.status, answer.body
            );
        } else {
            assert_refused(case, &answer, VALIDATION_EXCEPTION, &refusal);
        }
        let reported = described_sftp_config(&emulator, case, &connector_id).await;
        let stored = member_of(&reported, "UserSecretId").as_str().unwrap_or_default();
        let expected = if *held { *value } else { SECRET_ARN };
        assert_eq!(
            stored, expected,
            "case {case:?}: expected the connector to hold {expected:?}, got {stored:?}"
        );
    }
}

/// RULE: a repeated staging label in `OrderedUserSecretVersionStages` names one version
/// twice, which the service refuses with its own modelled client error — on either connector
/// write — and the connector keeps the stage list it already had.
///
/// The rows differ along WHICH label is repeated (the two Secrets Manager keeps itself and a
/// staging label of the caller's own), and along the lists that name two DISTINCT stages in
/// either order, which the member admits.
#[tokio::test]
async fn a_repeated_secret_version_stage_is_refused_and_changes_nothing() {
    // (case, the listed stages, whether the member can hold them)
    let rows: &[(&str, &[&str], bool)] = &[
        ("the previous stage twice", &["AWSPREVIOUS", "AWSPREVIOUS"], false),
        ("the current stage twice", &["AWSCURRENT", "AWSCURRENT"], false),
        (
            "a staging label of the caller's own, twice",
            &["partner-rotation", "partner-rotation"],
            false,
        ),
        (
            "the previous stage ahead of the current one",
            &["AWSPREVIOUS", "AWSCURRENT"],
            true,
        ),
        (
            "the current stage ahead of the previous one",
            &["AWSCURRENT", "AWSPREVIOUS"],
            true,
        ),
        ("one stage alone", &["AWSCURRENT"], true),
    ];

    for (case, stages, held) in rows {
        // The CREATE: a list the member cannot hold mints no connector at all.
        let emulator = Emulator::new();
        let answer = create(
            &emulator,
            json!({"UserSecretId": SECRET_ARN, "OrderedUserSecretVersionStages": stages}),
        )
        .await;
        if *held {
            created_id(case, &answer);
        } else {
            assert_refused(
                case,
                &answer,
                INVALID_REQUEST_EXCEPTION,
                DUPLICATE_STAGES_MESSAGE,
            );
            let held_connectors = listed_connectors(&emulator, case).await;
            assert_eq!(
                held_connectors, 0,
                "case {case:?}: expected a refused create to mint no connector, got \
                 {held_connectors}"
            );
        }

        // The UPDATE: the same rule, over a connector that already carries a stage list.
        let emulator = Emulator::new();
        let answer = create(
            &emulator,
            json!({
                "UserSecretId": SECRET_ARN,
                "OrderedUserSecretVersionStages": ["AWSPREVIOUS", "AWSCURRENT"],
            }),
        )
        .await;
        let connector_id = created_id(case, &answer);
        let answer = update(
            &emulator,
            &connector_id,
            json!({"OrderedUserSecretVersionStages": stages}),
        )
        .await;
        if !*held {
            assert_refused(
                case,
                &answer,
                INVALID_REQUEST_EXCEPTION,
                DUPLICATE_STAGES_MESSAGE,
            );
        }
        let reported = described_sftp_config(&emulator, case, &connector_id).await;
        let stored: Vec<String> = member_of(&reported, "OrderedUserSecretVersionStages")
            .as_array()
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(|stage| stage.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = if *held {
            stages.iter().map(|stage| (*stage).to_string()).collect()
        } else {
            vec!["AWSPREVIOUS".to_string(), "AWSCURRENT".to_string()]
        };
        assert_eq!(
            stored, expected,
            "case {case:?}: expected the connector to hold the stages {expected:?}, got \
             {stored:?}"
        );
    }
}

/// RULE: a connection on a connector works through the listed version stages in order and is
/// opened with the FIRST listed version it can establish a session with — so a stage the
/// secret holds no version at, and one holding credentials the target server does not
/// authenticate, are both walked past, which is what rotating the secret under a running
/// connector means.
///
/// One secret holds two versions: the one the user of this server authenticates with, which a
/// rotation moved to `AWSPREVIOUS`, and the one `AWSCURRENT` now carries, whose user the
/// server does not hold. The rows differ along which stages the connector lists, in which
/// order, and whether the secret holds a version at the leading one — so what decides the
/// verdict is whether the listed order reaches the version the server admits rather than which
/// version is current.
#[tokio::test]
async fn a_connection_offers_the_first_version_stage_it_can_establish_a_session_with() {
    let target = Target::stand_up_as(DEFAULT_SESSION_USER, "PATH", "", Value::Null).await;
    // The version the user of this server authenticates with.
    let secret = target
        .store_secret(
            "aws/transfer/rotating",
            &target.user_name,
            &target.user_key.private,
        )
        .await;
    // The rotation: a new version takes `AWSCURRENT`, and the one above becomes
    // `AWSPREVIOUS`. Its credentials name a user this server does not hold, so a session
    // offered them is not authenticated.
    let rotated = key_pair();
    secrets_manager(&target.emulator)
        .put_secret_value()
        .secret_id(&secret)
        .secret_string(
            json!({"Username": "rotated-away", "PrivateKey": rotated.private}).to_string(),
        )
        .send()
        .await
        .expect("the emulated Secrets Manager stores the rotated version");

    // (case, the stages the connector lists, the Status the test answers)
    let rows: &[(&str, Option<&[&str]>, &str)] = &[
        (
            "the stage the rotation moved the working credentials to",
            Some(&["AWSPREVIOUS"]),
            STATUS_OK,
        ),
        (
            "that stage ahead of the current one",
            Some(&["AWSPREVIOUS", "AWSCURRENT"]),
            STATUS_OK,
        ),
        (
            "a stage the secret holds no version at, then the stage it does",
            Some(&["AWSPENDING", "AWSPREVIOUS"]),
            STATUS_OK,
        ),
        (
            "the current stage alone, whose credentials the server does not authenticate",
            Some(&["AWSCURRENT"]),
            STATUS_ERROR,
        ),
        (
            "the current stage ahead of the previous one: the rotation the order is for",
            Some(&["AWSCURRENT", "AWSPREVIOUS"]),
            STATUS_OK,
        ),
        (
            "no stage listed at all, which reads the current version",
            None,
            STATUS_ERROR,
        ),
    ];

    for (case, stages, expected) in rows {
        let mut sftp_config = json!({
            "UserSecretId": &secret,
            "TrustedHostKeys": [&target.host_key],
        });
        if let Some(stages) = stages {
            sftp_config["OrderedUserSecretVersionStages"] = json!(stages);
        }
        let connector_id = target.create_connector(case, sftp_config, None).await;
        let answer = target.test_connection(&connector_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected TestConnection 200, got {} with body {}",
            answer.status, answer.body
        );
        let status = answer.get("Status").as_str().unwrap_or_default();
        assert_eq!(
            status,
            *expected,
            "case {case:?}: expected Status {expected:?}, got {status:?} with body {}",
            answer.body
        );
    }
}
