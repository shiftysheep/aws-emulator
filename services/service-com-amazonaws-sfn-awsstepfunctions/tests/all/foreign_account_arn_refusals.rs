// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO a request of this service may reach a resource for: the ACCOUNT
//! field of the ARN it carries.
//!
//! The rule under test: **authorization is decided in FRONT of resource resolution, and a
//! policy of an account grants over that account's own resources alone — so a request that
//! addresses its resource by an ARN whose account field is not the one this endpoint serves
//! is refused as a resource the caller may not access, whichever operation carries it and
//! whether that operation reads or writes, before anything is looked up.** The refusal is
//! the framework's own class, named in full in the `awsJson1_0` envelope's `__type`, with
//! the principal ALONE in its `Message`: a caller must not learn from the refusal whether
//! the other account holds the resource, so neither the action nor the ARN is named and no
//! per-resource not-found error is answered.
//!
//! What the rows generalise over: the OPERATION (every one whose input names a resource ARN
//! — reads, writes, listings, settlements and deletes alike), the ARN's resource TYPE (state
//! machine, activity, execution, Map Run), its FORM (unqualified, version-qualified,
//! alias-qualified), the foreign ACCOUNT id and the PARTITION. The recorded cross-account
//! reads of one account id are a handful of those rows. An operation whose model declares two
//! ARN members is driven with the foreign one in each position, beside a local one, because
//! the screen is about every reference the request makes.
//!
//! Beside them, the two readings that keep the screen honest: the same requests naming THIS
//! account are answered by the operation itself (its own modelled error for a resource that
//! is absent, never the access refusal), and a refusal neither depends on nor changes what
//! this account holds — the same refusal, to the byte, for a foreign ARN naming a resource
//! whose name this account does hold and for one it does not, with the local resource
//! untouched.
//!
//! Driven through the production `MultiServiceRouter` with Step Functions, IAM and STS on
//! ONE engine (`crate::identity_policy_authorization::Emulator`), so the caller a refusal
//! blames is the identity IAM and STS hold for the key the request was signed with.

use serde_json::{json, Value};

use crate::identity_policy_authorization::{
    allowing, Emulator, ACCESS_DENIED, ACCESS_DENIED_STATUS, ACCOUNT_KEY, MODEL_PATH,
};
use crate::state_machine_lifecycle::{
    error_code, string, ACCOUNT, HELLO_DEFINITION, REGION, ROLE_ARN,
};

/// The shape id the `__type` of this class of refusal carries, as the recordings of this
/// API's refusals show it: the framework's own shape, named in full because this service's
/// model declares none for an authorization denial
/// (`smithy_query(query="digest",model_path="services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json")`
/// lists an access error on no operation of it).
///
/// Spelled literally here, so a reworded constant in the crate fails in this suite.
const ACCESS_DENIED_SHAPE_ID: &str = "com.amazon.coral.service#AccessDeniedException";

/// The member that envelope carries the refusal's sentence under — capitalised, unlike the
/// `message` every error shape of this model declares.
const MESSAGE_MEMBER: &str = "Message";

/// The other spelling of that member, which this class of refusal never uses: a client
/// reading the framework's own member would find nothing if the sentence travelled under
/// this.
const OTHER_MESSAGE_SPELLING: &str = "message";

/// The names the ARNs below are written for. Nothing is created under them in the
/// account-screen rows, which is the point: the decision cannot depend on whether the
/// resource exists.
const MACHINE_NAME: &str = "owner-screen-runner";
const ACTIVITY_NAME: &str = "owner-screen-work";
const EXECUTION_NAME: &str = "owner-screen-run";

/// The label and id a Map Run ARN of this service carries beside the state machine's name
/// (`mapRun:<stateMachineName>/<label>:<id>`).
const MAP_RUN_LABEL: &str = "Fan";
const MAP_RUN_ID: &str = "bd0b1f44-6f67-4f5b-9b2b-1b8d3d6f7a21";

/// The alias name the alias-qualified rows name.
const ALIAS_NAME: &str = "PROD";

/// The clause a refusal of a request whose resource belongs to another account carries: the
/// principal and nothing else, since a caller must not learn from a refusal what another
/// account holds.
fn no_access(principal: &str) -> String {
    format!("User: {principal} is not authorized to access this resource")
}

/// Every request of this API that addresses its resource by an ARN the request CARRIES, one
/// row per such member, written for the account `account` in the partition `partition`.
///
/// Source: every operation whose input declares a resource ARN member
/// (`smithy_query(query="digest",...)` and each input shape beside it), which is the catalog
/// the gate reads that member through
/// (`service::identity_authorization::ADDRESSED_BY`, re-derived from the model by
/// `tests/all/identity_policy_authorization.rs`). Each body carries the members its
/// operation requires beside the ARN, so what an answer reports is the ARN and never an
/// absent member.
fn arn_addressed_requests(
    partition: &str,
    region: &str,
    account: &str,
) -> Vec<(String, &'static str, Value)> {
    let machine = format!("arn:{partition}:states:{region}:{account}:stateMachine:{MACHINE_NAME}");
    let version = format!("{machine}:1");
    let alias = format!("{machine}:{ALIAS_NAME}");
    let activity = format!("arn:{partition}:states:{region}:{account}:activity:{ACTIVITY_NAME}");
    let execution =
        format!("arn:{partition}:states:{region}:{account}:execution:{MACHINE_NAME}:{EXECUTION_NAME}");
    let map_run = format!(
        "arn:{partition}:states:{region}:{account}:mapRun:{MACHINE_NAME}/{MAP_RUN_LABEL}:{MAP_RUN_ID}"
    );

    let rows: Vec<(&'static str, &'static str, Value)> = vec![
        ("an activity deleted", "DeleteActivity", json!({ "activityArn": activity })),
        (
            "a state machine deleted",
            "DeleteStateMachine",
            json!({ "stateMachineArn": machine }),
        ),
        (
            "an alias deleted",
            "DeleteStateMachineAlias",
            json!({ "stateMachineAliasArn": alias }),
        ),
        (
            "a version deleted",
            "DeleteStateMachineVersion",
            json!({ "stateMachineVersionArn": version }),
        ),
        ("an activity read", "DescribeActivity", json!({ "activityArn": activity })),
        (
            "an execution read",
            "DescribeExecution",
            json!({ "executionArn": execution }),
        ),
        ("a Map Run read", "DescribeMapRun", json!({ "mapRunArn": map_run })),
        (
            "a state machine read",
            "DescribeStateMachine",
            json!({ "stateMachineArn": machine }),
        ),
        (
            "a state machine read by its version ARN",
            "DescribeStateMachine",
            json!({ "stateMachineArn": version }),
        ),
        (
            "an alias read",
            "DescribeStateMachineAlias",
            json!({ "stateMachineAliasArn": alias }),
        ),
        (
            "the state machine of an execution read",
            "DescribeStateMachineForExecution",
            json!({ "executionArn": execution }),
        ),
        (
            "an activity task polled",
            "GetActivityTask",
            json!({ "activityArn": activity }),
        ),
        (
            "an execution history read",
            "GetExecutionHistory",
            json!({ "executionArn": execution }),
        ),
        (
            "the executions of a state machine listed",
            "ListExecutions",
            json!({ "stateMachineArn": machine }),
        ),
        (
            "the executions of a Map Run listed",
            "ListExecutions",
            json!({ "mapRunArn": map_run }),
        ),
        (
            "the Map Runs of an execution listed",
            "ListMapRuns",
            json!({ "executionArn": execution }),
        ),
        (
            "the aliases of a state machine listed",
            "ListStateMachineAliases",
            json!({ "stateMachineArn": machine }),
        ),
        (
            "the versions of a state machine listed",
            "ListStateMachineVersions",
            json!({ "stateMachineArn": machine }),
        ),
        (
            "the tags of a state machine listed",
            "ListTagsForResource",
            json!({ "resourceArn": machine }),
        ),
        (
            "the tags of an activity listed",
            "ListTagsForResource",
            json!({ "resourceArn": activity }),
        ),
        (
            "a version published",
            "PublishStateMachineVersion",
            json!({ "stateMachineArn": machine }),
        ),
        (
            "an execution redriven",
            "RedriveExecution",
            json!({ "executionArn": execution }),
        ),
        (
            "an execution started",
            "StartExecution",
            json!({ "stateMachineArn": machine, "name": EXECUTION_NAME }),
        ),
        (
            "a synchronous execution started",
            "StartSyncExecution",
            json!({ "stateMachineArn": machine, "name": EXECUTION_NAME }),
        ),
        (
            "an execution stopped",
            "StopExecution",
            json!({ "executionArn": execution }),
        ),
        (
            "a state machine tagged",
            "TagResource",
            json!({ "resourceArn": machine, "tags": [{ "key": "team", "value": "orders" }] }),
        ),
        (
            "a state machine untagged",
            "UntagResource",
            json!({ "resourceArn": machine, "tagKeys": ["team"] }),
        ),
        (
            "a Map Run updated",
            "UpdateMapRun",
            json!({ "mapRunArn": map_run, "toleratedFailurePercentage": 5 }),
        ),
        (
            "a state machine updated",
            "UpdateStateMachine",
            json!({ "stateMachineArn": machine, "definition": HELLO_DEFINITION }),
        ),
        (
            "an alias repointed",
            "UpdateStateMachineAlias",
            json!({ "stateMachineAliasArn": alias, "description": "repointed" }),
        ),
    ];

    rows.into_iter()
        .map(|(case, operation, body)| {
            (format!("{case} in {partition}/{account}"), operation, body)
        })
        .collect()
}

/// Assert `answered` is this endpoint's authorization refusal of `principal` and nothing
/// else: the one client-error status, the framework shape named in full, the sentence under
/// the capitalised member and no other spelling of it.
fn assert_refused_as_inaccessible(case: &str, status: u16, answered: &Value, principal: &str) {
    assert_eq!(
        (status, error_code(answered).as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {status} with \
         {answered:?}"
    );
    assert_eq!(
        answered.get("__type").and_then(Value::as_str),
        Some(ACCESS_DENIED_SHAPE_ID),
        "case {case:?}: expected __type {ACCESS_DENIED_SHAPE_ID:?}, got {answered:?}"
    );
    let expected = no_access(principal);
    assert_eq!(
        answered.get(MESSAGE_MEMBER).and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected {MESSAGE_MEMBER} {expected:?}, got {answered:?}"
    );
    assert!(
        answered.get(OTHER_MESSAGE_SPELLING).is_none(),
        "case {case:?}: expected no {OTHER_MESSAGE_SPELLING:?} member beside \
         {MESSAGE_MEMBER:?}, got {answered:?}"
    );
}

/// THE RULE: every request that names its resource by an ARN of ANOTHER account is refused
/// as a resource the caller may not access — whichever operation, resource type, ARN form,
/// account id or partition the row varies along.
///
/// The caller holds every action of this service on every resource, so a refusal here can
/// only be the owner screen and never a missing grant.
#[tokio::test]
async fn a_foreign_account_arn_is_refused_whichever_operation_carries_it() {
    let emulator = Emulator::new();
    let caller = emulator
        .user("owner-screen-reader", &allowing(&["states:*"], &["*"]))
        .await;

    // (partition, account) — two accounts that are not this endpoint's, and one of them in
    // another partition: what the screen reads is the ACCOUNT field, so the partition only
    // shows that it reads nothing else.
    let elsewhere = [
        ("aws", "111122223333"),
        ("aws", "444455556666"),
        ("aws-cn", "111122223333"),
    ];

    let mut rows = 0;
    for (partition, account) in elsewhere {
        for (case, operation, body) in arn_addressed_requests(partition, REGION, account) {
            let (status, answered) = emulator
                .call_as(&caller.access_key_id, operation, &body)
                .await;
            assert_refused_as_inaccessible(&case, status, &answered, &caller.arn);
            rows += 1;
        }
    }
    assert!(
        rows >= 3 * 30,
        "expected one row per ARN-addressed request per foreign account, got {rows}"
    );
}

/// The counterpart reading: the SAME requests naming THIS account are answered by the
/// operation itself — its own modelled channel for a resource the account does not hold — so
/// the screen is on the account field and on nothing else.
///
/// What "the operation itself" is asserted against is the MODEL: a refused row names an error
/// shape this service's own model declares ([`declared_error_shapes`]), never the framework
/// class, and a served row is the operation's own success.
#[tokio::test]
async fn the_same_request_naming_this_account_is_answered_by_the_operation() {
    let emulator = Emulator::new();
    let caller = emulator
        .user("own-account-reader", &allowing(&["states:*"], &["*"]))
        .await;
    let declared = declared_error_shapes();

    for (case, operation, body) in arn_addressed_requests("aws", REGION, ACCOUNT) {
        let (status, answered) = emulator
            .call_as(&caller.access_key_id, operation, &body)
            .await;
        let code = error_code(&answered);
        assert_ne!(
            code.as_str(),
            ACCESS_DENIED,
            "case {case:?}: expected the operation's own answer for a resource of this \
             account, got {status} with {answered:?}"
        );
        assert!(
            answered.get("__type").and_then(Value::as_str) != Some(ACCESS_DENIED_SHAPE_ID),
            "case {case:?}: expected no authorization refusal, got {answered:?}"
        );
        if status == SERVED {
            continue;
        }
        assert_eq!(
            status, ACCESS_DENIED_STATUS,
            "case {case:?}: expected the operation's own answer, got {status} with {answered:?}"
        );
        assert!(
            declared.contains(&code),
            "case {case:?}: expected an error shape this model declares, got {code:?} in \
             {answered:?}"
        );
    }
}

/// The status an operation of this service answers a request it SERVES under.
const SERVED: u16 = 200;

/// Every shape this service's model declares as an ERROR, by name: what an answer of the
/// model's own channel can name, as against the framework class the account screen answers.
///
/// Read off the model itself (`crate::identity_policy_authorization::MODEL_PATH`, the shapes
/// carrying the `smithy.api#error` trait), so this reads the service's own declaration rather
/// than a list written here.
fn declared_error_shapes() -> Vec<String> {
    let source = std::fs::read_to_string(MODEL_PATH).unwrap_or_else(|error| {
        panic!("the Smithy model at {MODEL_PATH} must be readable: {error}")
    });
    let model: Value = serde_json::from_str(&source).expect("the Smithy model parses as JSON");
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the Smithy model carries a shapes map");
    let declared: Vec<String> = shapes
        .iter()
        .filter(|(_, shape)| {
            shape
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#error"))
                .is_some()
        })
        .map(|(shape_id, _)| {
            shape_id
                .rsplit('#')
                .next()
                .unwrap_or(shape_id.as_str())
                .to_string()
        })
        .collect();
    assert!(
        !declared.is_empty(),
        "expected this model to declare error shapes, got none"
    );
    declared
}

/// A request that names a resource of THIS account BESIDE one of another is refused too: the
/// screen is about every reference the request makes, not only the one the decision's
/// resource is read from — so an operation whose model declares two ARN members cannot have
/// the foreign one resolved here by carrying a local one first.
///
/// The rows are the one operation of this model whose input declares two such members
/// (`ListExecutions`: `stateMachineArn` and `mapRunArn`), with the foreign ARN in each
/// position.
#[tokio::test]
async fn a_request_naming_this_account_beside_another_is_refused() {
    let emulator = Emulator::new();
    let caller = emulator
        .user("two-member-reader", &allowing(&["states:*"], &["*"]))
        .await;

    let foreign = "111122223333";
    let own_machine = format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:{MACHINE_NAME}");
    let own_map_run = format!(
        "arn:aws:states:{REGION}:{ACCOUNT}:mapRun:{MACHINE_NAME}/{MAP_RUN_LABEL}:{MAP_RUN_ID}"
    );
    let foreign_machine = format!("arn:aws:states:{REGION}:{foreign}:stateMachine:{MACHINE_NAME}");
    let foreign_map_run = format!(
        "arn:aws:states:{REGION}:{foreign}:mapRun:{MACHINE_NAME}/{MAP_RUN_LABEL}:{MAP_RUN_ID}"
    );

    let rows: Vec<(&str, Value)> = vec![
        (
            "this account's state machine beside another account's Map Run",
            json!({ "stateMachineArn": &own_machine, "mapRunArn": &foreign_map_run }),
        ),
        (
            "another account's state machine beside this account's Map Run",
            json!({ "stateMachineArn": &foreign_machine, "mapRunArn": &own_map_run }),
        ),
    ];

    for (case, body) in rows {
        let (status, answered) = emulator
            .call_as(&caller.access_key_id, "ListExecutions", &body)
            .await;
        assert_refused_as_inaccessible(case, status, &answered, &caller.arn);
    }
}

/// A refusal of a foreign-account ARN neither depends on nor changes what THIS account
/// holds: the same answer, member for member, for a foreign ARN naming a resource whose name
/// this account does hold and for one it does not; the local resource keeps its tags; and the
/// same caller is still served that resource by its own ARN.
#[tokio::test]
async fn a_foreign_account_refusal_reports_and_changes_nothing_of_this_account() {
    let emulator = Emulator::new();
    let caller = emulator
        .user("owner-screen-prober", &allowing(&["states:*"], &["*"]))
        .await;

    // One state machine really created in THIS account, as the account's own credential.
    let created = emulator
        .call_as(
            ACCOUNT_KEY,
            "CreateStateMachine",
            &json!({
                "name": MACHINE_NAME,
                "definition": HELLO_DEFINITION,
                "roleArn": ROLE_ARN,
            }),
        )
        .await
        .1;
    let held = string(&created, "stateMachineArn");

    let foreign = "111122223333";
    let present_elsewhere = format!("arn:aws:states:{REGION}:{foreign}:stateMachine:{MACHINE_NAME}");
    let absent_elsewhere = format!("arn:aws:states:{REGION}:{foreign}:stateMachine:never-created");

    let (present_status, present_answer) = emulator
        .call_as(
            &caller.access_key_id,
            "DescribeStateMachine",
            &json!({ "stateMachineArn": &present_elsewhere }),
        )
        .await;
    assert_refused_as_inaccessible(
        "a foreign ARN naming a name this account holds",
        present_status,
        &present_answer,
        &caller.arn,
    );
    let (absent_status, absent_answer) = emulator
        .call_as(
            &caller.access_key_id,
            "DescribeStateMachine",
            &json!({ "stateMachineArn": &absent_elsewhere }),
        )
        .await;
    assert_refused_as_inaccessible(
        "a foreign ARN naming a name nothing holds",
        absent_status,
        &absent_answer,
        &caller.arn,
    );
    assert_eq!(
        (present_status, &present_answer),
        (absent_status, &absent_answer),
        "expected one answer whether or not this account holds that name, got \
         {present_answer:?} and {absent_answer:?}"
    );

    // A WRITE through a foreign ARN naming that same name is refused too, and writes
    // nothing: the state machine of this account keeps the tags it had.
    let (tag_status, tag_answer) = emulator
        .call_as(
            &caller.access_key_id,
            "TagResource",
            &json!({
                "resourceArn": &present_elsewhere,
                "tags": [{ "key": "team", "value": "orders" }],
            }),
        )
        .await;
    assert_refused_as_inaccessible(
        "a foreign ARN tagged",
        tag_status,
        &tag_answer,
        &caller.arn,
    );

    // And the same caller reading the resource of THIS account by its own ARN is served:
    // the screen refused the account field, not the caller.
    let (listed_status, listed) = emulator
        .call_as(
            &caller.access_key_id,
            "ListTagsForResource",
            &json!({ "resourceArn": &held }),
        )
        .await;
    assert_eq!(
        (listed_status, listed.get("tags")),
        (200, Some(&json!([]))),
        "expected the untouched resource of this account to be served with no tags, got \
         {listed_status} with {listed:?}"
    );
}
