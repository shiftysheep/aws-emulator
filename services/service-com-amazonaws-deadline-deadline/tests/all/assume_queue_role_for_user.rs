// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `AssumeQueueRoleForUser`.
//!
//! The rules under test:
//!
//! * what the call vends is a SESSION of the queue's own `roleArn`: the access key id it
//!   answers with names a session of that role in the account's session registry — the very
//!   record every service resolves a temporary credential's principal through — whose ARN is
//!   the assumed-role ARN of that role, so a call made with the credential speaks for the queue
//!   role and not for the account;
//! * the session is recorded under the QUEUE's own id, the same session name the read-role
//!   sibling records: the request names no holder of its own, so whichever principal asks for
//!   it, the holder's `sts:GetCallerIdentity` reports
//!   `assumed-role/<queue role>/<queue id>`;
//! * the session is UNCAPPED — this operation documents no scope-down, unlike the read-role
//!   sibling whose credentials are "scoped down to have read-only access" — so what the holder
//!   may do is exactly what the queue role's own policies allow, a write included;
//! * a queue created with no role has none to vend, and this response's `credentials` member is
//!   `@required`, so such a queue is refused the modelled 400 `ValidationException` and nothing
//!   is minted for it — with the sentence AWS words that refusal in, which names the missing
//!   request parameter and interpolates nothing, so every role-less queue reads the same;
//! * vending the role means ASSUMING it, so a role whose trust policy withholds that assume
//!   from Deadline's credential-vending principal for this farm is refused the modelled 403 and
//!   nothing is minted;
//! * the queue is reached only through its farm, so each level the request names and this
//!   emulator does not hold is a 404 naming that level.
//!
//! Every call goes through the same front door a client uses — the shared [`Emulator`] harness
//! of this test target — so routing, deserialization, constraint validation, the handler and
//! serialization all run. The minted session is read back out of the account's session registry
//! in the emulator's own engine, which is the store a later signed request is resolved against,
//! and what the credential can DO is driven against the log service mounted beside this one.

use serde_json::{json, Map, Value};
use service_com_amazonaws_deadline_deadline::state::QUEUE_ROLE_SESSION_SECONDS;

use crate::assume_queue_role_for_read::{held_sessions, minted};
use crate::farm_queue_job::{
    absent_id, error_code, string_at, Emulator, DEFAULT_ACCESS_KEY_ID,
};
use crate::queue_read_credentials_cap_log_writes::{
    caller_arn, logs, logs_ok, now_ms, query, queue_log_groups, reported_code, role_with_policy,
    unscoped_session, xml_element,
};

/// The Region every call of this harness signs for, and so the Region of the farm ARN an assume
/// made for one of its farms carries.
const REGION: &str = "us-east-1";

/// The log stream a write below is made to.
const STREAM: &str = "session-1";

/// The service principal Deadline Cloud assumes a queue's role as, as AWS publishes it. Spelled
/// here independently of the crate under test.
const VENDING_PRINCIPAL: &str = "credentials.deadline.amazonaws.com";

/// The wire error code of an authorization refusal, as the AWS "Common Errors" table names it.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The sentence AWS refuses a request for a role-less queue's role with: FIXED text naming the
/// parameter the queue does not carry, which interpolates nothing of the request or of the
/// service's state. Spelled here independently of the crate under test.
const NO_QUEUE_ROLE_MESSAGE: &str = "Required parameter Queue.queueRoleArn is not provided.";

/// The emulator's account: every role, farm and identity named here belongs to it.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// `AssumeQueueRoleForUser`'s path, as the model lays it out
/// (`/2023-10-12/farms/{farmId}/queues/{queueId}/user-roles`).
fn user_roles_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/user-roles")
}

/// `AssumeQueueRoleForRead`'s path, the sibling whose credential is capped to reads.
fn read_roles_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/read-roles")
}

/// The ARN of the farm `farm_id`, as a trust policy scoped to one farm names it.
fn farm_arn(farm_id: &str) -> String {
    format!("arn:aws:deadline:{REGION}:{}:farm/{farm_id}", account())
}

/// The session ARN a credential of the role `role_name` held under the session name
/// `session_name` speaks for. Spelled here independently of the crate under test.
fn assumed_role_arn(role_name: &str, session_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/{session_name}",
        account()
    )
}

/// Create a queue of `farm_id` carrying `role_arn`, plus whatever members `extra` names, and
/// return its id.
async fn create_queue(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    role_arn: Option<&str>,
    extra: &[(&str, Value)],
) -> String {
    let mut body = Map::new();
    body.insert("displayName".to_string(), json!(display_name));
    if let Some(role_arn) = role_arn {
        body.insert("roleArn".to_string(), json!(role_arn));
    }
    for (member, value) in extra {
        body.insert((*member).to_string(), value.clone());
    }
    let (status, created) = emulator
        .post(&format!("/2023-10-12/farms/{farm_id}/queues"), Value::Object(body))
        .await;
    assert_eq!(
        status, 200,
        "CreateQueue {display_name}: expected 200, got {status} with {created}"
    );
    string_at(&created, "queueId")
}

/// The `credentials` member of a successful answer, held to carrying every member the modelled
/// `AwsCredentials` declares — each of which is `@required` (`smithy_query(query="shape",
/// shape="AwsCredentials")`).
fn credentials(case: &str, body: &Value) -> Value {
    let credentials = body
        .get("credentials")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected credentials in {body}"));
    for member in ["accessKeyId", "secretAccessKey", "sessionToken", "expiration"] {
        assert!(
            credentials.get(member).is_some(),
            "case {case:?}: expected {member} in the vended credentials {credentials}"
        );
    }
    credentials
}

/// Vend the queue's user role and answer the access key id of the credential, failing the test
/// unless the call is served.
async fn vended_key(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    path: &str,
) -> String {
    let (status, body) = emulator.get(path).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the queue role to be vended for farm {farm_id} queue \
         {queue_id}, got {status} with {body}"
    );
    string_at(&credentials(case, &body), "accessKeyId")
}

/// Create an IAM user of the account and a long-term access key for it, answering that key id —
/// the record `iam:CreateUser` and `iam:CreateAccessKey` write, which is what makes a request
/// signed with the key speak for that user.
async fn long_term_key_for(aws: &Emulator, user_name: &str) -> String {
    query(
        aws,
        DEFAULT_ACCESS_KEY_ID,
        "iam",
        "2010-05-08",
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let created = query(
        aws,
        DEFAULT_ACCESS_KEY_ID,
        "iam",
        "2010-05-08",
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    xml_element(&created, "AccessKeyId")
        .unwrap_or_else(|| panic!("CreateAccessKey answers an AccessKeyId, got {created}"))
}

/// One statement granting `principal` `sts:AssumeRole` on the role, under `condition`
/// (`Value::Null` for a statement with no `Condition` element at all).
fn trust(principal: &str, condition: Value) -> String {
    let mut entry = json!({
        "Effect": "Allow",
        "Principal": {"Service": principal},
        "Action": "sts:AssumeRole",
    });
    if !condition.is_null() {
        entry["Condition"] = condition;
    }
    json!({"Version": "2012-10-17", "Statement": [entry]}).to_string()
}

/// Create an IAM role of the account carrying `trust_document`, and answer its ARN.
async fn create_role(aws: &Emulator, role_name: &str, trust_document: &str) -> String {
    query(
        aws,
        DEFAULT_ACCESS_KEY_ID,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust_document.to_string()),
        ],
    )
    .await;
    format!("arn:aws:iam::{}:role/{role_name}", account())
}

#[tokio::test]
async fn a_vended_credential_is_a_session_of_the_queues_own_role() {
    // The rule: the credentials are a session of the queue's `roleArn`, so the access key id
    // they carry names a session of THAT role whose ARN is the assumed-role ARN of it, and
    // nothing caps it. The rows differ along the form of the role ARN the queue carries — the
    // account it names, whether the role sits under an IAM path, and the symbols its name
    // uses — each of which the modelled `IamRoleArn` pattern admits (`smithy_query(query="shape",
    // shape="IamRoleArn")`: `^arn:(aws[a-zA-Z-]*):iam::\d{12}:role(/[!-.0-~]+)*/[\w+=,.@-]+$`).
    let cases = [
        (
            "a role at the account root",
            "arn:aws:iam::111122223333:role/DeadlineQueue",
            "DeadlineQueue",
        ),
        (
            "a role under a path",
            "arn:aws:iam::444455556666:role/service-role/deadline/QueueRole",
            "QueueRole",
        ),
        (
            "a role name using the symbols the pattern admits",
            "arn:aws-us-gov:iam::777788889999:role/queue+role=1.2@render-eu",
            "queue+role=1.2@render-eu",
        ),
    ];

    for (case, role_arn, role_name) in cases {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(case).await;
        let queue_id = create_queue(&emulator, &farm_id, case, Some(role_arn), &[]).await;

        let path = user_roles_path(&farm_id, &queue_id);
        let access_key_id = vended_key(&emulator, case, &farm_id, &queue_id, &path).await;

        let session = minted(case, &emulator, &access_key_id);
        // The session is of the queue's role and named after the queue, which is the only
        // holder the request names.
        let expected_arn = format!(
            "arn:aws:sts::{}:assumed-role/{role_name}/{queue_id}",
            role_arn
                .split(':')
                .nth(4)
                .expect("an IAM role ARN carries an account field"),
        );
        assert_eq!(
            session.identity_arn, expected_arn,
            "case {case:?}: expected the credential to speak for {expected_arn}, got {}",
            session.identity_arn
        );
        assert_eq!(
            session.role_arn.as_deref(),
            Some(role_arn),
            "case {case:?}: expected the session to be recorded for {role_arn}, got {:?}",
            session.role_arn
        );
        assert_eq!(
            session.duration_seconds, QUEUE_ROLE_SESSION_SECONDS,
            "case {case:?}: expected a session lasting {QUEUE_ROLE_SESSION_SECONDS} seconds, got \
             {}",
            session.duration_seconds
        );
        // Nothing narrows it: this operation documents no scope-down, so the session carries no
        // scope of its own and the role's policies alone decide what the holder may do.
        assert_eq!(
            session.scope, None,
            "case {case:?}: expected the vended session to carry no scope, got {:?}",
            session.scope
        );

        // Two calls are two sessions: a vend mints its own credential rather than handing back
        // one it minted before.
        let again = vended_key(&emulator, case, &farm_id, &queue_id, &path).await;
        assert_ne!(
            again, access_key_id,
            "case {case:?}: expected a credential of its own per vend, got {access_key_id} twice"
        );
    }
}

#[tokio::test]
async fn the_session_is_the_queues_whichever_principal_asks_for_it() {
    // The rule: the request names no holder but the queue, so the session a vend records is
    // named after the QUEUE and speaks for the queue's role — the credential does not take on
    // the identity of whoever asked for it. The rows differ along the kind of credential the
    // call is signed with: the account's own published long-term key, a long-term key the
    // account holds for an IAM user, and the session credential of an assumed role, each of
    // which speaks for a different principal before the vend.
    let aws = Emulator::with_cloud_watch_logs_and_identity();
    let farm_id = aws.farm("named-after-the-queue").await;
    let role_name = "DeadlineQueueUserNamed";
    // The role is reachable both ways: this service may assume it to vend, and the account may
    // assume it directly to mint the session credential one row calls with.
    let role_arn = role_with_policy(
        &aws,
        role_name,
        &json!({
            "Version": "2012-10-17",
            "Statement": [{"Effect": "Allow", "Action": "logs:Get*", "Resource": "*"}],
        })
        .to_string(),
    )
    .await;
    let queue_id = create_queue(&aws, &farm_id, "named-after-the-queue", Some(&role_arn), &[]).await;

    let user_key = long_term_key_for(&aws, "Mary_Major").await;
    let session_key = unscoped_session(&aws, &role_arn, "monitor").await;

    let rows = [
        (
            "the account's own published long-term key",
            DEFAULT_ACCESS_KEY_ID.to_string(),
        ),
        (
            "a long-term key the account holds for an IAM user",
            user_key,
        ),
        ("the session credential of an assumed role", session_key),
    ];

    for (case, signing_key) in rows {
        // Who the CALLER speaks for differs per row, which is what makes the answer below one
        // about the queue rather than about the caller.
        let asked_by = caller_arn(&aws, &signing_key).await;
        let (status, body) = aws
            .call_as(
                &signing_key,
                "GET",
                &user_roles_path(&farm_id, &queue_id),
                None,
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the queue role to be vended, got {status} with {body}"
        );
        let vended = string_at(&credentials(case, &body), "accessKeyId");

        // Who the vended credential speaks for, as the token service reports it for that very
        // credential — the one record every service resolves a principal through.
        let principal = caller_arn(&aws, &vended).await;
        let expected = assumed_role_arn(role_name, &queue_id);
        assert_eq!(
            principal, expected,
            "case {case:?}: expected the credential vended to {asked_by} to speak for \
             {expected}, got {principal}"
        );
    }
}

#[tokio::test]
async fn the_vended_credential_may_write_where_the_read_credential_may_not() {
    // The rule's consequence: this operation caps nothing, so a call signed with its credential
    // is decided by the queue role's own policies alone — a write the role allows is SERVED,
    // while the same write with the read-role sibling's capped credential is refused. Both
    // credentials are of the same role, so what tells them apart is the cap and nothing else.
    let aws = Emulator::with_cloud_watch_logs_and_identity();
    let role_arn = role_with_policy(
        &aws,
        "DeadlineQueueUserLogs",
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "logs:*",
                "Resource": queue_log_groups(),
            }],
        })
        .to_string(),
    )
    .await;

    let farm_id = aws.farm("queue-user-credentials").await;
    let queue_id = create_queue(
        &aws,
        &farm_id,
        "queue-user-credentials",
        Some(&role_arn),
        &[],
    )
    .await;
    // The group creating the queue opened, named from the two ids and nothing else.
    let group = format!("/aws/deadline/{farm_id}/{queue_id}");
    logs_ok(
        &aws,
        "CreateLogStream",
        &json!({"logGroupName": &group, "logStreamName": STREAM}),
    )
    .await;

    let user_key = vended_key(
        &aws,
        "the user-role credential",
        &farm_id,
        &queue_id,
        &user_roles_path(&farm_id, &queue_id),
    )
    .await;
    let read_key = vended_key(
        &aws,
        "the read-role credential",
        &farm_id,
        &queue_id,
        &read_roles_path(&farm_id, &queue_id),
    )
    .await;

    let written = "by the user's own credential";
    let write = json!({
        "logGroupName": &group,
        "logStreamName": STREAM,
        "logEvents": [{"timestamp": now_ms(), "message": written}],
    });
    let (status, answered) = logs(&aws, &user_key, "PutLogEvents", &write).await;
    assert_eq!(
        (status, reported_code(&answered)),
        (200, None),
        "case \"a credential this operation vended\": expected the write the queue role allows \
         to be served, got {status} with {answered}"
    );

    let refused = json!({
        "logGroupName": &group,
        "logStreamName": STREAM,
        "logEvents": [{"timestamp": now_ms(), "message": "by the read-only credential"}],
    });
    let (status, answered) = logs(&aws, &read_key, "PutLogEvents", &refused).await;
    assert_eq!(
        (status, reported_code(&answered).as_deref()),
        (400, Some(ACCESS_DENIED)),
        "case \"the read-role credential of the same role\": expected the same write to be \
         refused, got {status} with {answered}"
    );

    // What the stream holds: the event the uncapped credential wrote, and nothing the capped
    // one tried to write.
    let page = logs_ok(
        &aws,
        "GetLogEvents",
        &json!({"logGroupName": &group, "logStreamName": STREAM}),
    )
    .await;
    let held: Vec<String> = page["events"]
        .as_array()
        .unwrap_or_else(|| panic!("GetLogEvents reports an events list, got {page}"))
        .iter()
        .map(|event| {
            event["message"]
                .as_str()
                .unwrap_or_else(|| panic!("an event carries a message, got {event}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        held,
        vec![written.to_string()],
        "expected the stream to hold only what the vended credential wrote, got {held:?}"
    );
}

#[tokio::test]
async fn the_queue_roles_trust_policy_decides_whether_the_role_is_vended() {
    // The rule: vending the role means assuming it, so the role's own trust policy decides —
    // for the FARM the queue belongs to, which is the `aws:SourceArn` such an assume carries.
    // The rows differ along what that trust says: the published grant scoped to this farm, a
    // grant with no condition, the same guard naming ANOTHER farm, and a grant to another
    // service's principal.
    let aws = Emulator::with_cloud_watch_logs_and_identity();
    let farm_id = aws.farm("user-trust").await;
    let other_farm_id = aws.farm("user-trust-elsewhere").await;

    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the published trust policy, scoped to this farm",
            trust(
                VENDING_PRINCIPAL,
                json!({"ArnEquals": {"aws:SourceArn": farm_arn(&farm_id)}}),
            ),
            true,
        ),
        (
            "a grant with no condition at all",
            trust(VENDING_PRINCIPAL, Value::Null),
            true,
        ),
        (
            "the same guard naming ANOTHER farm",
            trust(
                VENDING_PRINCIPAL,
                json!({"ArnEquals": {"aws:SourceArn": farm_arn(&other_farm_id)}}),
            ),
            false,
        ),
        (
            "a grant to another service's principal only",
            trust("ec2.amazonaws.com", Value::Null),
            false,
        ),
    ];

    for (index, (case, document, served)) in rows.iter().enumerate() {
        let role_name = format!("DeadlineQueueUserTrust{index}");
        let role_arn = create_role(&aws, &role_name, document).await;
        let queue_id = create_queue(&aws, &farm_id, case, Some(&role_arn), &[]).await;
        let before = held_sessions(&aws);
        let (status, body) = aws.get(&user_roles_path(&farm_id, &queue_id)).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the vend to be served, got {status} with {body}"
            );
            credentials(case, &body);
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (403, ACCESS_DENIED),
                "case {case:?}: expected a 403 {ACCESS_DENIED}, got {status} with {body}"
            );
            let expected = format!(
                "Could not sts:AssumeRole {role_arn}. Please check its trust policy to verify \
                 that it allows sts:AssumeRole by {VENDING_PRINCIPAL}"
            );
            assert_eq!(
                body.get("message").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected the refusal to read {expected:?}, got {body}"
            );
            assert_eq!(
                held_sessions(&aws),
                before,
                "case {case:?}: expected a refused vend to mint no session, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_queue_with_no_queue_role_is_refused_and_nothing_is_minted() {
    // The rule: a credential this call vends is a session of the queue's role, and the
    // response's `credentials` member is `@required`, so a queue carrying no role is refused
    // rather than answered with nothing. The rows differ along what ELSE the role-less queue
    // carries and which farm holds it, so the refusal rests on the absent role alone.
    let emulator = Emulator::new();
    let farm_id = emulator.farm("roleless-user").await;
    let other_farm_id = emulator.farm("roleless-user-second").await;

    let bare = create_queue(&emulator, &farm_id, "bare", None, &[]).await;
    let furnished = create_queue(
        &emulator,
        &farm_id,
        "furnished",
        None,
        &[
            ("description", json!("a queue with every member but a role")),
            ("defaultBudgetAction", json!("STOP_SCHEDULING_AND_CANCEL_TASKS")),
        ],
    )
    .await;
    let elsewhere = create_queue(&emulator, &other_farm_id, "elsewhere", None, &[]).await;

    let cases = [
        ("a queue created with no role", farm_id.clone(), bare),
        (
            "a role-less queue carrying every other member",
            farm_id.clone(),
            furnished,
        ),
        (
            "a role-less queue of another farm",
            other_farm_id.clone(),
            elsewhere,
        ),
    ];

    for (case, farm, queue_id) in cases {
        let before = held_sessions(&emulator);
        let (status, body) = emulator.get(&user_roles_path(&farm, &queue_id)).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(NO_QUEUE_ROLE_MESSAGE),
            "case {case:?}: expected the refusal to read {NO_QUEUE_ROLE_MESSAGE:?}, got {body}"
        );
        assert_eq!(
            body.get("reason").and_then(Value::as_str),
            Some("OTHER"),
            "case {case:?}: expected the refusal to carry reason OTHER, got {body}"
        );
        assert_eq!(
            held_sessions(&emulator),
            before,
            "case {case:?}: expected a refused vend to mint no session, got {body}"
        );
    }
}

#[tokio::test]
async fn a_level_this_emulator_does_not_hold_is_a_404_naming_that_level() {
    // The rule: the queue is reached only through its farm, so each level the request names and
    // this emulator does not hold is a 404 naming that level. The rows differ along WHICH level
    // is absent, including a queue that EXISTS under another farm — which this farm does not
    // hold.
    let emulator = Emulator::new();
    let farm_id = emulator.farm("absent-user").await;
    let other_farm_id = emulator.farm("absent-user-second").await;
    let role_arn = "arn:aws:iam::111122223333:role/DeadlineQueue";
    let queue_id = create_queue(&emulator, &farm_id, "present", Some(role_arn), &[]).await;
    let other_queue_id =
        create_queue(&emulator, &other_farm_id, "elsewhere", Some(role_arn), &[]).await;
    let absent_farm = absent_id("farm", &"b".repeat(32));
    let absent_queue = absent_id("queue", &"e".repeat(32));
    // Each row carries the id it expects the refusal to name, because the ids of the resources
    // this suite CREATED are minted per run.
    let cases = [
        (
            "an absent farm",
            absent_farm.clone(),
            queue_id.clone(),
            absent_farm.clone(),
            "farm",
        ),
        (
            "an absent queue",
            farm_id.clone(),
            absent_queue.clone(),
            absent_queue.clone(),
            "queue",
        ),
        (
            "a queue of another farm",
            farm_id.clone(),
            other_queue_id.clone(),
            other_queue_id.clone(),
            "queue",
        ),
    ];

    for (case, farm, queue, absent, resource_type) in cases {
        let (status, body) = emulator.get(&user_roles_path(&farm, &queue)).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected a 404 naming the absent level, got {status} with {body}"
        );
        assert_eq!(
            (
                body.get("resourceId").and_then(Value::as_str),
                body.get("resourceType").and_then(Value::as_str),
            ),
            (Some(absent.as_str()), Some(resource_type)),
            "case {case:?}: expected the refusal to name {absent} as a {resource_type}, got {body}"
        );
    }
}
