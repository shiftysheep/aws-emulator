// SPDX-License-Identifier: CC0-1.0

//! READING a schedule sealed under a customer managed key: end to end over the wire through
//! the real `MultiServiceRouter`, with Amazon SQS, IAM and KMS mounted beside EventBridge
//! Scheduler on ONE engine — so each key is minted with its own key policy by KMS's own
//! handlers and every read is decided by that policy.
//!
//! RULE: a schedule's key is the key EventBridge Scheduler "will use to encrypt and decrypt
//! your data" (`KmsKeyArn`), so reporting the data of a schedule sealed under one is a
//! cryptographic operation on that key in its own right — the data key the write drew is
//! OPENED again, for the caller that asked for the schedule and under the encryption context
//! naming that schedule — and a caller the key's own authorities do not admit that operation
//! for is refused 400 `ValidationException` with the sentence this service words for a key it
//! cannot use
//! ([`state::kms_key_refusal`](service_com_amazonaws_scheduler_awschronosservice::state::kms_key_refusal)),
//! and is told nothing of the schedule. Holding the key's write authority is therefore not
//! holding its read authority: the same schedule is served once the key admits the open as
//! well.
//!
//! The rows span the class rather than one recorded case: they differ along WHICH of the two
//! operations the key's policy grants (both, the write's alone), along the EFFECT deciding the
//! read (allow, explicit deny beside a grant), along the CONDITION the grant carries (none, the
//! encryption context of this very schedule, the context of another schedule) and along whether
//! the schedule is sealed under a key at all. Every row's key admits the WRITE, so what each
//! one shows is the read. A second test puts the same question to the CALLER's own documents —
//! a principal holding the write's operation and not the read's — since both authorities decide
//! the one cryptographic operation.
//!
//! What a key may be used for by a WRITE is [`crate::kms_key_use_authorization`]; whether the
//! key the identifier resolves to exists at all is [`crate::kms_key_resolution`].

use serde_json::{json, Value};
use service_com_amazonaws_scheduler_awschronosservice::state::kms_key_refusal;
use smithy_server_runtime::MultiServiceRouter;

use crate::kms_key_resolution::{emulator_with_kms, kms};
use crate::schedule_invocation::{
    at_expression_body, given_execution_role_for, given_queue, schedule_read, scheduler,
    seconds_from_now, REGION,
};
use crate::wire_harness::{account_id, error_code, error_message, given_user, scheduler_as};

/// The group a schedule lands in when a write names none.
const DEFAULT_GROUP: &str = "default";

/// The error code and status every refusal of this service's own declares for a request it
/// does not admit (`smithy_query(query="operation", operation="GetSchedule")`:
/// `ValidationException`, `@httpError 400`), which is how EventBridge Scheduler reports a key
/// it cannot use — on a read exactly as on a write.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The two cryptographic operations a schedule's key is used in: the data key the write draws,
/// and the open of that data key every read of the schedule's data performs
/// ("EventBridge Scheduler will use to encrypt and decrypt your data", `KmsKeyArn`).
const SEALING: &str = "kms:GenerateDataKey";
const OPENING: &str = "kms:Decrypt";

/// The condition key a key policy confining a key to one schedule is written against: the
/// `kms:EncryptionContext:` family over the entry EventBridge Scheduler's cryptographic
/// operations carry, which is the service's own
/// [`SCHEDULE_ARN_CONTEXT_KEY`](service_com_amazonaws_scheduler_awschronosservice::state::SCHEDULE_ARN_CONTEXT_KEY).
const SCHEDULE_ARN_CONDITION_KEY: &str = "kms:EncryptionContext:aws:scheduler:schedule:arn";

/// How far ahead each schedule states its one occurrence: far enough that no occurrence falls
/// due while the suite writes and reads it, because what is asserted here is the READ.
const OCCURRENCE_IN: u64 = 3_600;

/// The payload the schedules of this suite carry, which is the schedule DATA a read reports
/// and a sealed schedule has to be opened for.
const PAYLOAD: &str = r#"{"sealed":"payload"}"#;

/// A schedule's ARN as every reader of this service reports it, which is the value a key
/// policy's encryption-context condition is written against.
fn schedule_arn(group: &str, name: &str) -> String {
    format!(
        "arn:aws:scheduler:{REGION}:{}:schedule/{group}/{name}",
        account_id()
    )
}

/// The account's own principal, which is the principal a key policy written for this account
/// names and the principal the suite's requests speak for.
fn account_principal() -> String {
    format!("arn:aws:iam::{}:root", account_id())
}

/// The statement that keeps a key MANAGEABLE by its account: the administrative actions, with
/// no cryptographic operation among them, so what a row's own statements decide is the use of
/// the key and nothing else. `kms:Put*` is what leaves the caller the path to a subsequent
/// `PutKeyPolicy` that KMS's own policy-lockout check requires of every policy it takes.
fn administration_statement() -> Value {
    json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": {"AWS": account_principal()},
        "Action": [
            "kms:Create*",
            "kms:Describe*",
            "kms:Enable*",
            "kms:Get*",
            "kms:List*",
            "kms:Put*",
            "kms:Revoke*",
            "kms:ScheduleKeyDeletion",
        ],
        "Resource": "*",
    })
}

/// One statement about the use of the key: `effect` deciding `actions`, scoped by `condition`
/// when one is given.
///
/// This suite states the two operations SEPARATELY — unlike the suite about what a WRITE is
/// admitted for, where they are granted together — because what each row shows is a key that
/// admits one of them and not the other.
fn use_statement(effect: &str, actions: Value, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": effect,
        "Principal": {"AWS": account_principal()},
        "Action": actions,
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// A key policy of `statements`, beside the administrative statement every key keeps.
fn key_policy(statements: Vec<Value>) -> String {
    let mut all = vec![administration_statement()];
    all.extend(statements);
    json!({ "Version": "2012-10-17", "Statement": all }).to_string()
}

/// The condition that confines a cryptographic operation to the schedule `name` of the default
/// group: an exact comparison of the encryption-context entry this service's operations carry.
fn for_schedule(name: &str) -> Value {
    json!({"ArnEquals": {SCHEDULE_ARN_CONDITION_KEY: schedule_arn(DEFAULT_GROUP, name)}})
}

/// Mint a key under `policy` and answer its ARN.
async fn given_key_with_policy(router: &MultiServiceRouter, case: &str, policy: &str) -> String {
    let (status, created) = kms(router, REGION, "CreateKey", &json!({ "Policy": policy })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey answered {status} {created}"
    );
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no KeyMetadata.Arn in {created}"))
        .to_string()
}

/// The schedule body a write states: one occurrence far ahead, the target the suite's role may
/// reach, the payload a read reports, and the key the row is about — or no key at all.
fn schedule_body(target_arn: &str, role_arn: &str, kms_key_arn: Option<&str>) -> Value {
    let mut body = json!({
        "ScheduleExpression":
            format!("at({})", at_expression_body(seconds_from_now(OCCURRENCE_IN))),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "ENABLED",
        "Target": { "Arn": target_arn, "RoleArn": role_arn, "Input": PAYLOAD },
    });
    if let Some(key_arn) = kms_key_arn {
        body["KmsKeyArn"] = json!(key_arn);
    }
    body
}

/// One row: the statements a key is minted with beside the administrative one, and whether a
/// READ of the schedule sealed under it is served.
struct Row {
    case: &'static str,
    /// The statements about the use of the key, built from the NAME of the schedule the row's
    /// policy is written for.
    statements: fn(&str) -> Vec<Value>,
    /// Whether the read of that schedule is served.
    read_served: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the policy grants both operations with no condition",
            statements: |_| vec![use_statement("Allow", json!([SEALING, OPENING]), None)],
            read_served: true,
        },
        Row {
            case: "the policy grants the write's operation alone",
            statements: |_| vec![use_statement("Allow", json!(SEALING), None)],
            read_served: false,
        },
        Row {
            case: "the policy grants both and denies the read's operation beside it",
            statements: |_| {
                vec![
                    use_statement("Allow", json!([SEALING, OPENING]), None),
                    use_statement("Deny", json!(OPENING), None),
                ]
            },
            read_served: false,
        },
        Row {
            case: "the policy confines the read's operation to this schedule",
            statements: |admitted| {
                vec![
                    use_statement("Allow", json!(SEALING), None),
                    use_statement("Allow", json!(OPENING), Some(for_schedule(admitted))),
                ]
            },
            read_served: true,
        },
        Row {
            case: "the policy confines the read's operation to another schedule",
            statements: |_| {
                vec![
                    use_statement("Allow", json!(SEALING), None),
                    use_statement(
                        "Allow",
                        json!(OPENING),
                        Some(for_schedule("kms-read-elsewhere")),
                    ),
                ]
            },
            read_served: false,
        },
        Row {
            case: "the policy grants the read's operation by the wildcard that covers it",
            statements: |_| vec![use_statement("Allow", json!("kms:*"), None)],
            read_served: true,
        },
    ]
}

/// What one read of the table answered, asserted against what the row's policy admits.
async fn assert_read(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    key_arn: &str,
    served: bool,
) {
    let (status, read) = schedule_read(router, DEFAULT_GROUP, name).await;
    if served {
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read of {name:?} to be served, got {status} {read}"
        );
        assert_eq!(
            read["Target"]["Input"].as_str(),
            Some(PAYLOAD),
            "case {case:?}: expected the schedule's data to be reported, got {read}"
        );
        assert_eq!(
            read["KmsKeyArn"].as_str(),
            Some(key_arn),
            "case {case:?}: expected the key the schedule is sealed under, got {read}"
        );
    } else {
        assert_eq!(
            (status, error_code(&read).as_str()),
            (VALIDATION_STATUS, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled refusal for {name:?}, got {status} {read}"
        );
        let message = error_message(&read);
        assert_eq!(
            message,
            kms_key_refusal(key_arn),
            "case {case:?}: expected the key sentence for {name:?}, got {message:?}"
        );
        assert!(
            read.get("Target").is_none() && read.get("KmsKeyArn").is_none(),
            "case {case:?}: a refused read must report nothing of the schedule, got {read}"
        );
    }
}

/// Every row: the schedule is WRITTEN under a key whose policy admits the write, and the read
/// of it is served exactly where that policy also admits the open its data needs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_is_admitted_by_the_keys_own_policy_for_the_schedule_it_names() {
    let emulator = emulator_with_kms(true);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-read-target").await;
    let role = given_execution_role_for(&emulator, "the suite", "kms-read-role", &[&target_arn]).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("kms-read-{index}");
        // Each row mints its own key, whose policy is written for that row's own schedule, so
        // one row's authorities never decide another's read.
        let key = given_key_with_policy(
            &emulator,
            case,
            &key_policy((row.statements)(&name)),
        )
        .await;
        let (status, created) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(schedule_body(&target_arn, &role, Some(&key))),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the write under a key that admits it to be served, got \
             {status} {created}"
        );
        assert_read(&emulator, case, &name, &key, row.read_served).await;
    }

    // ...and the control: a schedule sealed under no customer managed key has nothing to open,
    // so its data is reported without any key being asked about it.
    let name = "kms-read-unsealed";
    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedules/{name}"),
        Some(schedule_body(&target_arn, &role, None)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a schedule sealed under no key\": CreateSchedule answered {status} {created}"
    );
    let (read_status, read) = schedule_read(&emulator, DEFAULT_GROUP, name).await;
    assert_eq!(
        (read_status, read["Target"]["Input"].as_str()),
        (200, Some(PAYLOAD)),
        "case \"a schedule sealed under no key\": expected the read to be served, got \
         {read_status} {read}"
    );
}

/// The decision is the key's, taken afresh on every read: a key that withheld the open serves
/// the very same read once its policy grants it, and the schedule it reports is the one the
/// write stated — the refusal left it untouched.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn granting_the_open_serves_the_same_read() {
    let emulator = emulator_with_kms(true);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-read-granted-target").await;
    let role = given_execution_role_for(
        &emulator,
        "the suite",
        "kms-read-granted-role",
        &[&target_arn],
    )
    .await;
    let name = "kms-read-granted";
    let case = "a key that admits the write and not the read";
    let key = given_key_with_policy(
        &emulator,
        case,
        &key_policy(vec![use_statement("Allow", json!(SEALING), None)]),
    )
    .await;

    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedules/{name}"),
        Some(schedule_body(&target_arn, &role, Some(&key))),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSchedule answered {status} {created}"
    );
    assert_read(&emulator, case, name, &key, false).await;

    // The key's owner grants the open, and nothing else changes.
    let (status, answered) = kms(
        &emulator,
        REGION,
        "PutKeyPolicy",
        &json!({
            "KeyId": key,
            "PolicyName": "default",
            "Policy": key_policy(vec![use_statement("Allow", json!([SEALING, OPENING]), None)]),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutKeyPolicy answered {status} {answered}"
    );

    assert_read(&emulator, "the same key, once it admits the read", name, &key, true).await;
}

/// With no key service to ask, nothing is established about what a key admits — so no read is
/// refused on it. A refusal has to be grounded in what the key service answered, never assumed
/// from silence.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_no_key_service_to_ask_a_read_is_served() {
    let emulator = emulator_with_kms(false);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-read-silent-target").await;
    let role = given_execution_role_for(
        &emulator,
        "the suite",
        "kms-read-silent-role",
        &[&target_arn],
    )
    .await;
    let key = format!(
        "arn:aws:kms:{REGION}:{}:key/66666666-6666-4666-8666-666666666666",
        account_id()
    );
    let name = "kms-read-unasked";

    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedules/{name}"),
        Some(schedule_body(&target_arn, &role, Some(&key))),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"no key service to ask\": CreateSchedule answered {status} {created}"
    );
    assert_read(&emulator, "no key service to ask", name, &key, true).await;
}

/// RULE: the open a read performs is performed FOR THE CALLER, so where the key's own policy
/// delegates its use to the account the authority that decides the read is the calling
/// principal's own documents — and a principal holding the operation the WRITE performs and
/// not the one the READ performs writes the schedule and cannot read it back, with the same
/// sentence a key that cannot be used is refused with.
///
/// This is the caller-side half of the rule the table above shows key-side: there the key's
/// policy withheld the open, here the caller's own documents do.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_the_callers_own_documents_withhold_is_refused_the_same_way() {
    let emulator = emulator_with_kms(true);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-read-caller-target").await;
    let role = given_execution_role_for(
        &emulator,
        "the suite",
        "kms-read-caller-role",
        &[&target_arn],
    )
    .await;
    // A key minted with NO policy of its own carries the default key policy, which delegates
    // every use of the key to the account: what decides each operation is then the calling
    // principal's own documents.
    let case = "a caller holding the write's operation alone";
    let (status, created) = kms(&emulator, REGION, "CreateKey", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey answered {status} {created}"
    );
    let key = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no KeyMetadata.Arn in {created}"))
        .to_string();

    let (access_key, _) = given_user(
        &emulator,
        case,
        "kms-read-author",
        &json!({
            "Version": "2012-10-17",
            "Statement": [
                {"Effect": "Allow", "Action": "scheduler:*", "Resource": "*"},
                {"Effect": "Allow", "Action": "iam:PassRole", "Resource": role},
                // The draw a write performs, and nothing about the open a read performs.
                {"Effect": "Allow", "Action": format!("{SEALING}*"), "Resource": "*"},
            ],
        }),
    )
    .await;

    let name = "kms-read-caller";
    let (status, written) = scheduler_as(
        &emulator,
        &access_key,
        "POST",
        &format!("/schedules/{name}"),
        Some(schedule_body(&target_arn, &role, Some(&key))),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the write the caller's documents admit to be served, got \
         {status} {written}"
    );

    let (status, read) = scheduler_as(
        &emulator,
        &access_key,
        "GET",
        &format!("/schedules/{name}?groupName={DEFAULT_GROUP}"),
        None,
    )
    .await;
    assert_eq!(
        (status, error_code(&read).as_str()),
        (VALIDATION_STATUS, VALIDATION_EXCEPTION),
        "case {case:?}: expected the modelled refusal, got {status} {read}"
    );
    let message = error_message(&read);
    assert_eq!(
        message,
        kms_key_refusal(&key),
        "case {case:?}: expected the key sentence, got {message:?}"
    );
    assert!(
        read.get("Target").is_none(),
        "case {case:?}: a refused read must report nothing of the schedule, got {read}"
    );

    // ...and the same read, by a principal whose documents DO hold the open, is served with the
    // schedule's data: what differs between the two callers is that one permission.
    let opener = "a caller holding both operations";
    let (opening_key, _) = given_user(
        &emulator,
        opener,
        "kms-read-opener",
        &json!({
            "Version": "2012-10-17",
            "Statement": [
                {"Effect": "Allow", "Action": "scheduler:*", "Resource": "*"},
                {"Effect": "Allow", "Action": "iam:PassRole", "Resource": role},
                {"Effect": "Allow", "Action": [format!("{SEALING}*"), OPENING], "Resource": "*"},
            ],
        }),
    )
    .await;
    let (status, read) = scheduler_as(
        &emulator,
        &opening_key,
        "GET",
        &format!("/schedules/{name}?groupName={DEFAULT_GROUP}"),
        None,
    )
    .await;
    assert_eq!(
        (status, read["Target"]["Input"].as_str()),
        (200, Some(PAYLOAD)),
        "case {opener:?}: expected the read to be served, got {status} {read}"
    );
}
