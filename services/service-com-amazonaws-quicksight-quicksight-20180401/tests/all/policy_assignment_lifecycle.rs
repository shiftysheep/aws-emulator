// SPDX-License-Identifier: CC0-1.0

//! Governance policy assignments: the writes that assign and remove a policy, the read
//! that reports one, and the batch forms of both — end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a QuickSight SDK client would see: the
//! route, the status, and a body the handler computed from the shared store.
//!
//! The rule under test: a principal holds ONE governance policy of each policy type, and
//! the policy's own ARN says which type an assignment is about, since no write carries a
//! `PolicyType`. `PutPolicyAssignment` persists that assignment, REPLACING whatever policy
//! of the same type the principal held and reporting the replaced one; the assignment's
//! revision starts at 1 and goes up by one on every change, so `ExistingPolicyArn` and
//! `Revision` can condition a write on what the caller last read — a condition that does
//! not hold is a `ConflictException` that changes nothing. `GetPolicyAssignment` answers
//! from that record, and reports no policy details at all for a principal holding no
//! policy of the type. `DeletePolicyAssignment` removes the assignment only when the
//! principal holds the very policy named: holding none is already what the request asks
//! for and succeeds, holding a DIFFERENT policy of that type is a conflict. The batch
//! forms apply each entry by that same rule, independently.
//!
//! So the rows below vary what the rule generalises over — the policy type, the form of
//! the policy's ARN, the kind of principal, the account, and whether the policy is one
//! this store holds a record of — rather than re-running one recorded call.

use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use serde_json::{json, Value};

use super::data_source_data_set_lifecycle::Harness;

/// The account most rows use.
const ACCOUNT: &str = "000000000000";
/// A second, unrelated 12-digit account id, for the rows about account keying.
const OTHER_ACCOUNT: &str = "210987654321";
/// The region the harness signs for.
const REGION: &str = "us-west-2";

/// The `PolicyType` of a custom permissions profile.
/// Source: smithy_query(query="shape", shape="PolicyType") — `CUSTOM_PERMISSIONS`,
/// `LIMITS_PROFILE`.
const CUSTOM_PERMISSIONS: &str = "CUSTOM_PERMISSIONS";
/// The `PolicyType` of a limits profile, the other member of that enum.
const LIMITS_PROFILE: &str = "LIMITS_PROFILE";

/// The message every refused policy-assignment write carries, whichever condition refused
/// it and whether it was the single write or one entry of a batch.
const CONFLICT_MESSAGE: &str = "The request conflicts with the current state.";

/// The bytes a value carried in the query string is percent-encoded over: an ARN carries
/// `:` and `/`, which an AWS SDK client escapes in a query parameter.
const QUERY_VALUE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'%')
    .add(b'/')
    .add(b':')
    .add(b'?')
    .add(b'#')
    .add(b'&')
    .add(b'=')
    .add(b'+');

/// One value, escaped for the query string.
fn query(value: &str) -> String {
    utf8_percent_encode(value, QUERY_VALUE).to_string()
}

/// The ARN of a custom permissions profile: `.../custompermissions/<CustomPermissionsName>`.
fn custom_permissions_arn(account: &str, name: &str) -> String {
    format!("arn:aws:quicksight:{REGION}:{account}:custompermissions/{name}")
}

/// The ARN of a limits profile, whose `ProfileId` is what names it.
/// Source: smithy_query(query="shape", shape="LimitsProfile") — `profileId` matches
/// `^lp-[a-f0-9-]+$`.
fn limits_profile_arn(account: &str, profile_id: &str) -> String {
    format!("arn:aws:quicksight:{REGION}:{account}:limits-profile/{profile_id}")
}

/// `PutPolicyAssignment`:
/// `PUT /governance-policy-mgmt/accounts/{AccountId}/policy-assignments`.
/// Source: smithy_query(query="operation", operation="PutPolicyAssignment").
async fn put_assignment(harness: &Harness, account: &str, body: Value) -> (u16, Value) {
    harness
        .call(
            "PUT",
            &format!("/governance-policy-mgmt/accounts/{account}/policy-assignments"),
            Some(body),
        )
        .await
}

/// `GetPolicyAssignment`:
/// `GET /governance-policy-mgmt/accounts/{AccountId}/policy-assignments`, with the policy
/// type and the principal in the query.
/// Source: smithy_query(query="operation", operation="GetPolicyAssignment").
async fn get_assignment(
    harness: &Harness,
    account: &str,
    policy_type: &str,
    principal_arn: &str,
) -> (u16, Value) {
    harness
        .call(
            "GET",
            &format!(
                "/governance-policy-mgmt/accounts/{account}/policy-assignments\
                 ?PolicyType={}&PrincipalArn={}",
                query(policy_type),
                query(principal_arn)
            ),
            None,
        )
        .await
}

/// `DeletePolicyAssignment`:
/// `DELETE /governance-policy-mgmt/accounts/{AccountId}/policy-assignments`, with the
/// policy, the principal and an optional revision in the query.
/// Source: smithy_query(query="operation", operation="DeletePolicyAssignment").
async fn delete_assignment(
    harness: &Harness,
    account: &str,
    policy_arn: &str,
    principal_arn: &str,
    revision: Option<i64>,
) -> (u16, Value) {
    let mut path = format!(
        "/governance-policy-mgmt/accounts/{account}/policy-assignments\
         ?PolicyArn={}&PrincipalArn={}",
        query(policy_arn),
        query(principal_arn)
    );
    if let Some(revision) = revision {
        path.push_str(&format!("&Revision={revision}"));
    }
    harness.call("DELETE", &path, None).await
}

/// `BatchPutPolicyAssignmentByPolicy`:
/// `POST /governance-policy-mgmt/accounts/{AccountId}/policy-assignments/batch-put`.
/// Source: smithy_query(query="operation", operation="BatchPutPolicyAssignmentByPolicy").
async fn batch_put(harness: &Harness, account: &str, body: Value) -> (u16, Value) {
    harness
        .call(
            "POST",
            &format!("/governance-policy-mgmt/accounts/{account}/policy-assignments/batch-put"),
            Some(body),
        )
        .await
}

/// `BatchDeletePolicyAssignmentByPolicy`:
/// `POST /governance-policy-mgmt/accounts/{AccountId}/policy-assignments/batch-delete`.
/// Source: smithy_query(query="operation", operation="BatchDeletePolicyAssignmentByPolicy").
async fn batch_delete(harness: &Harness, account: &str, body: Value) -> (u16, Value) {
    harness
        .call(
            "POST",
            &format!("/governance-policy-mgmt/accounts/{account}/policy-assignments/batch-delete"),
            Some(body),
        )
        .await
}

/// Create the custom permissions profile `name` through the service's own
/// `CreateCustomPermissions`, so a row can assign a policy this store holds a record of.
async fn create_custom_permissions(harness: &Harness, account: &str, name: &str) {
    let (status, body) = harness
        .call(
            "POST",
            &format!("/accounts/{account}/custom-permissions"),
            Some(json!({ "CustomPermissionsName": name })),
        )
        .await;
    assert_eq!(
        status, 200,
        "fixture {name:?}: CreateCustomPermissions returned {status}: {body}"
    );
}

/// One row of the assign-then-read table: which principal, which two policies of one type,
/// and whether the first of them is a policy this store holds a record of.
struct Row {
    /// The case label every assertion names.
    case: &'static str,
    account: &'static str,
    principal_arn: String,
    policy_type: &'static str,
    /// The policy assigned first.
    policy_arn: String,
    /// The display name the read reports for that policy, absent when this store holds no
    /// record of it ("the name can't be retrieved").
    policy_name: Option<&'static str>,
    /// Another policy of the SAME type, which replaces the first.
    replacement_arn: String,
}

/// The rows: the policy type, the form of the policy's ARN, the kind of principal, the
/// account, and whether the policy is one this store holds a record of.
///
/// Principal ARNs are the three kinds the model names — a user, a group and an account.
/// Source: smithy_query(query="shape", shape="PrincipalType") — `USER`, `GROUP`,
/// `ACCOUNT`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a user assigned a custom permissions profile this store holds",
            account: ACCOUNT,
            principal_arn: format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:user/default/analyst"),
            policy_type: CUSTOM_PERMISSIONS,
            policy_arn: custom_permissions_arn(ACCOUNT, "analyst-profile"),
            policy_name: Some("analyst-profile"),
            replacement_arn: custom_permissions_arn(ACCOUNT, "auditor-profile"),
        },
        Row {
            case: "a group assigned a limits profile",
            account: ACCOUNT,
            principal_arn: format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:group/default/ops"),
            policy_type: LIMITS_PROFILE,
            policy_arn: limits_profile_arn(ACCOUNT, "lp-0a1b2c3d"),
            policy_name: None,
            replacement_arn: limits_profile_arn(ACCOUNT, "lp-f00dcafe-9"),
        },
        Row {
            case: "an account assigned a custom permissions profile nothing created",
            account: ACCOUNT,
            principal_arn: format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:account/default"),
            policy_type: CUSTOM_PERMISSIONS,
            policy_arn: custom_permissions_arn(ACCOUNT, "unrecorded-profile"),
            policy_name: None,
            replacement_arn: custom_permissions_arn(ACCOUNT, "second-unrecorded-profile"),
        },
        Row {
            case: "another account's principal of the name the first account also uses",
            account: OTHER_ACCOUNT,
            principal_arn: format!(
                "arn:aws:quicksight:{REGION}:{OTHER_ACCOUNT}:user/default/analyst"
            ),
            policy_type: CUSTOM_PERMISSIONS,
            policy_arn: custom_permissions_arn(OTHER_ACCOUNT, "analyst-profile"),
            policy_name: None,
            replacement_arn: custom_permissions_arn(OTHER_ACCOUNT, "auditor-profile"),
        },
    ]
}

/// Assign `policy_arn` to `principal_arn` and return the revision the response reports,
/// asserting the call succeeded.
async fn assign(harness: &Harness, account: &str, principal_arn: &str, policy_arn: &str) -> i64 {
    let (status, body) = put_assignment(
        harness,
        account,
        json!({ "PolicyArn": policy_arn, "PrincipalArn": principal_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "fixture: assigning {policy_arn} to {principal_arn} expected 200, got {status} with {body}"
    );
    body["Revision"]
        .as_i64()
        .unwrap_or_else(|| panic!("fixture: the put reported no Revision: {body}"))
}

#[tokio::test]
async fn an_assignment_is_persisted_replaced_and_reported_by_the_read() {
    let harness = Harness::new();
    // One row assigns a policy this store holds a record of, so the read can report its
    // display name; the others assign policies nothing created.
    create_custom_permissions(&harness, ACCOUNT, "analyst-profile").await;

    for row in rows() {
        let case = row.case;

        // Before any write, the principal holds no policy of the type: the read succeeds
        // and reports no policy details.
        let (status, body) =
            get_assignment(&harness, row.account, row.policy_type, &row.principal_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read before any write expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["PolicyArn"],
            Value::Null,
            "case {case:?}: a principal holding no policy of the type reports no policy \
             details, got {body}"
        );
        assert_eq!(
            body["Revision"],
            Value::Null,
            "case {case:?}: a principal holding no policy of the type reports no revision, \
             got {body}"
        );

        // The first assignment of this type: nothing was replaced, and the revision starts
        // at 1.
        let (status, body) = put_assignment(
            &harness,
            row.account,
            json!({ "PolicyArn": row.policy_arn, "PrincipalArn": row.principal_arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first put expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["PolicyArn"],
            json!(row.policy_arn),
            "case {case:?}: expected the policy now assigned, got {body}"
        );
        assert_eq!(
            body["ReplacedPolicyArn"],
            Value::Null,
            "case {case:?}: the principal had no policy of this type, so none was replaced, \
             got {body}"
        );
        assert_eq!(
            body["Revision"],
            json!(1),
            "case {case:?}: a first assignment is at revision 1, got {body}"
        );

        // The read answers from that record.
        let (status, body) =
            get_assignment(&harness, row.account, row.policy_type, &row.principal_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["PolicyArn"],
            json!(row.policy_arn),
            "case {case:?}: expected the read to report the assigned policy, got {body}"
        );
        assert_eq!(
            body["Revision"],
            json!(1),
            "case {case:?}: expected the read to report revision 1, got {body}"
        );
        assert!(
            body["UpdatedAt"].is_number(),
            "case {case:?}: expected the read to report when the assignment changed, got {body}"
        );
        assert_eq!(
            body["PolicyName"],
            row.policy_name.map_or(Value::Null, |name| json!(name)),
            "case {case:?}: expected the display name of the assigned policy, got {body}"
        );

        // The read changes nothing a later caller sees.
        let (repeat_status, repeat_body) =
            get_assignment(&harness, row.account, row.policy_type, &row.principal_arn).await;
        assert_eq!(
            (repeat_status, &repeat_body),
            (status, &body),
            "case {case:?}: a second read must report the same assignment, got \
             {repeat_status} with {repeat_body}"
        );

        // Assigning another policy of the same type REPLACES the one held and raises the
        // revision by one.
        let (status, body) = put_assignment(
            &harness,
            row.account,
            json!({ "PolicyArn": row.replacement_arn, "PrincipalArn": row.principal_arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the replacing put expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["ReplacedPolicyArn"],
            json!(row.policy_arn),
            "case {case:?}: expected the replaced policy to be reported, got {body}"
        );
        assert_eq!(
            body["Revision"],
            json!(2),
            "case {case:?}: a replacement raises the revision by one, got {body}"
        );

        // Assigning the policy the principal already holds succeeds and makes no change,
        // so the revision stays where it was.
        let (status, body) = put_assignment(
            &harness,
            row.account,
            json!({ "PolicyArn": row.replacement_arn, "PrincipalArn": row.principal_arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: re-assigning the held policy expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["Revision"],
            json!(2),
            "case {case:?}: re-assigning the held policy changes nothing, got {body}"
        );

        let (_, body) =
            get_assignment(&harness, row.account, row.policy_type, &row.principal_arn).await;
        assert_eq!(
            (&body["PolicyArn"], &body["Revision"]),
            (&json!(row.replacement_arn), &json!(2)),
            "case {case:?}: expected the read to report the replacing policy at revision 2, \
             got {body}"
        );
    }
}

#[tokio::test]
async fn one_policy_of_each_type_is_held_at_once() {
    let harness = Harness::new();
    let principal = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:user/default/analyst");
    let custom = custom_permissions_arn(ACCOUNT, "analyst-profile");
    let limits = limits_profile_arn(ACCOUNT, "lp-0a1b2c3d");

    assign(&harness, ACCOUNT, &principal, &custom).await;
    assign(&harness, ACCOUNT, &principal, &limits).await;

    // Each type's assignment is its own: assigning one did not disturb the other, and each
    // is at the revision of its own first assignment.
    for (case, policy_type, expected) in [
        ("the custom permissions policy", CUSTOM_PERMISSIONS, &custom),
        ("the limits profile policy", LIMITS_PROFILE, &limits),
    ] {
        let (status, body) = get_assignment(&harness, ACCOUNT, policy_type, &principal).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read expected 200, got {status} with {body}"
        );
        assert_eq!(
            (&body["PolicyArn"], &body["Revision"]),
            (&json!(expected), &json!(1)),
            "case {case:?}: expected {expected} at revision 1, got {body}"
        );
    }
}

#[tokio::test]
async fn a_condition_that_does_not_hold_refuses_the_put_and_changes_nothing() {
    let harness = Harness::new();

    for row in rows() {
        let case = row.case;
        let revision = assign(
            &harness,
            row.account,
            &row.principal_arn,
            &row.policy_arn,
        )
        .await;

        // Rows: a revision the assignment is no longer at (one below and one above the
        // current one), an `ExistingPolicyArn` naming another policy of the type, and a
        // condition about a principal that holds no policy of the type at all.
        let unheld_principal = format!("{}-nobody", row.principal_arn);
        let conditions: Vec<(&str, Value)> = vec![
            (
                "a revision below the current one",
                json!({
                    "PolicyArn": row.replacement_arn,
                    "PrincipalArn": row.principal_arn,
                    "Revision": revision + 1,
                }),
            ),
            (
                "a revision above the current one",
                json!({
                    "PolicyArn": row.replacement_arn,
                    "PrincipalArn": row.principal_arn,
                    "Revision": revision + 7,
                }),
            ),
            (
                "an existing policy the principal does not have",
                json!({
                    "PolicyArn": row.replacement_arn,
                    "PrincipalArn": row.principal_arn,
                    "ExistingPolicyArn": row.replacement_arn,
                }),
            ),
            (
                "a condition on a principal holding no policy of the type",
                json!({
                    "PolicyArn": row.replacement_arn,
                    "PrincipalArn": unheld_principal,
                    "ExistingPolicyArn": row.policy_arn,
                }),
            ),
        ];

        for (condition, body) in conditions {
            let (status, response) = put_assignment(&harness, row.account, body).await;
            assert_eq!(
                status, 409,
                "case {case:?}/{condition:?}: the refused put expected 409, got {status} \
                 with {response}"
            );
            assert_eq!(
                response["__type"],
                json!("ConflictException"),
                "case {case:?}/{condition:?}: expected ConflictException, got {response}"
            );
            assert_eq!(
                response["Message"],
                json!(CONFLICT_MESSAGE),
                "case {case:?}/{condition:?}: expected the service's conflict message, got \
                 {response}"
            );

            // The refused write changed nothing: the principal still holds the policy it
            // held, at the revision it was at.
            let (_, held) =
                get_assignment(&harness, row.account, row.policy_type, &row.principal_arn).await;
            assert_eq!(
                (&held["PolicyArn"], &held["Revision"]),
                (&json!(row.policy_arn), &json!(revision)),
                "case {case:?}/{condition:?}: the refused put must leave the assignment \
                 untouched, got {held}"
            );
        }
    }
}

#[tokio::test]
async fn a_delete_removes_only_the_policy_the_principal_holds() {
    let harness = Harness::new();

    for row in rows() {
        let case = row.case;
        let revision = assign(
            &harness,
            row.account,
            &row.principal_arn,
            &row.policy_arn,
        )
        .await;

        // Naming another policy of the same type is a conflict, and the principal keeps
        // the policy it holds.
        let (status, body) = delete_assignment(
            &harness,
            row.account,
            &row.replacement_arn,
            &row.principal_arn,
            None,
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: deleting a policy the principal does not have expected 409, got \
             {status} with {body}"
        );
        assert_eq!(
            body["__type"],
            json!("ConflictException"),
            "case {case:?}: expected ConflictException, got {body}"
        );
        assert_eq!(
            body["Message"],
            json!(CONFLICT_MESSAGE),
            "case {case:?}: expected the service's conflict message, got {body}"
        );

        // A revision the assignment is no longer at is a conflict too.
        let (status, body) = delete_assignment(
            &harness,
            row.account,
            &row.policy_arn,
            &row.principal_arn,
            Some(revision + 1),
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: deleting at a stale revision expected 409, got {status} with {body}"
        );
        assert_eq!(
            body["__type"],
            json!("ConflictException"),
            "case {case:?}: expected ConflictException, got {body}"
        );
        assert_eq!(
            body["Message"],
            json!(CONFLICT_MESSAGE),
            "case {case:?}: expected the service's conflict message, got {body}"
        );

        let (_, held) =
            get_assignment(&harness, row.account, row.policy_type, &row.principal_arn).await;
        assert_eq!(
            (&held["PolicyArn"], &held["Revision"]),
            (&json!(row.policy_arn), &json!(revision)),
            "case {case:?}: a refused delete must leave the assignment untouched, got {held}"
        );

        // Naming the policy the principal holds, at the revision it is at, removes it.
        let (status, body) = delete_assignment(
            &harness,
            row.account,
            &row.policy_arn,
            &row.principal_arn,
            Some(revision),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the delete expected 200, got {status} with {body}"
        );

        let (status, held) =
            get_assignment(&harness, row.account, row.policy_type, &row.principal_arn).await;
        assert_eq!(
            (status, &held["PolicyArn"]),
            (200, &Value::Null),
            "case {case:?}: after the delete the principal holds no policy of the type, got \
             {held}"
        );

        // Deleting again is what the request already asks for, so it succeeds and changes
        // nothing.
        let (status, body) = delete_assignment(
            &harness,
            row.account,
            &row.policy_arn,
            &row.principal_arn,
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: deleting a policy the principal does not have expected 200, got \
             {status} with {body}"
        );
    }
}

#[tokio::test]
async fn a_batch_write_applies_each_entry_independently() {
    let harness = Harness::new();
    let policy = custom_permissions_arn(ACCOUNT, "analyst-profile");
    let other_policy = custom_permissions_arn(ACCOUNT, "auditor-profile");
    let principals: Vec<String> = ["first", "second", "third"]
        .iter()
        .map(|name| format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:user/default/{name}"))
        .collect();

    // The third principal already holds ANOTHER policy of the type, and its entry
    // conditions the write on holding the policy being assigned — a condition that does
    // not hold.
    assign(&harness, ACCOUNT, &principals[2], &other_policy).await;

    let (status, body) = batch_put(
        &harness,
        ACCOUNT,
        json!({
            "PolicyArn": policy,
            "Assignments": [
                { "PrincipalArn": principals[0] },
                { "PrincipalArn": principals[1] },
                { "PrincipalArn": principals[2], "ExistingPolicyArn": policy },
            ],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the batch put expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["PolicyArn"],
        json!(policy),
        "the batch put reports the policy it was called for, got {body}"
    );
    let success: Vec<&str> = body["Success"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["PrincipalArn"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        success,
        vec![principals[0].as_str(), principals[1].as_str()],
        "the entries whose conditions held are the successes, got {body}"
    );
    assert_eq!(
        body["Errors"][0]["PrincipalArn"],
        json!(principals[2]),
        "the entry whose condition did not hold is reported as an error, got {body}"
    );
    assert_eq!(
        body["Errors"][0]["ErrorCode"],
        json!("ConflictException"),
        "a condition that does not hold is a ConflictException entry, got {body}"
    );
    assert_eq!(
        body["Errors"][0]["ErrorMessage"],
        json!(CONFLICT_MESSAGE),
        "a refused entry carries the service's conflict message, got {body}"
    );

    // The failed entry changed nothing, and the successful ones are readable one by one.
    for (case, principal, expected) in [
        ("the first entry", &principals[0], &policy),
        ("the second entry", &principals[1], &policy),
        ("the failed entry", &principals[2], &other_policy),
    ] {
        let (_, held) = get_assignment(&harness, ACCOUNT, CUSTOM_PERMISSIONS, principal).await;
        assert_eq!(
            held["PolicyArn"],
            json!(expected),
            "case {case:?}: expected {expected} to be held, got {held}"
        );
    }

    // The batch delete removes the policy from the principals that hold it, reports a
    // principal that does not have it as a success, and refuses the one holding another
    // policy of the type.
    let (status, body) = batch_delete(
        &harness,
        ACCOUNT,
        json!({
            "PolicyArn": policy,
            "PrincipalArns": [principals[0], principals[1], principals[2]],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the batch delete expected 200, got {status} with {body}"
    );
    let success: Vec<&str> = body["Success"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["PrincipalArn"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        success,
        vec![principals[0].as_str(), principals[1].as_str()],
        "the principals that held the policy are the successes, got {body}"
    );
    assert_eq!(
        (
            &body["Errors"][0]["PrincipalArn"],
            &body["Errors"][0]["ErrorCode"]
        ),
        (&json!(principals[2]), &json!("ConflictException")),
        "the principal holding another policy of the type is refused, got {body}"
    );
    assert_eq!(
        body["Errors"][0]["ErrorMessage"],
        json!(CONFLICT_MESSAGE),
        "a refused entry carries the service's conflict message, got {body}"
    );

    // The other policy holder kept its policy, and the two removals landed.
    for (case, principal, expected) in [
        ("the first entry", &principals[0], Value::Null),
        ("the second entry", &principals[1], Value::Null),
        ("the other policy holder", &principals[2], json!(other_policy)),
    ] {
        let (_, held) = get_assignment(&harness, ACCOUNT, CUSTOM_PERMISSIONS, principal).await;
        assert_eq!(
            held["PolicyArn"], expected,
            "case {case:?}: expected {expected} to be held, got {held}"
        );
    }
}

/// `ListPrincipalsForPolicy`:
/// `GET /governance-policy-mgmt/accounts/{AccountId}/policy-assignments/by-policy`.
/// Source: smithy_query(query="operation", operation="ListPrincipalsForPolicy").
async fn list_principals(
    harness: &Harness,
    account: &str,
    policy_arn: &str,
    principal_type: Option<&str>,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut path = format!(
        "/governance-policy-mgmt/accounts/{account}/policy-assignments/by-policy?PolicyArn={}",
        query(policy_arn)
    );
    if let Some(principal_type) = principal_type {
        path.push_str(&format!("&PrincipalType={}", query(principal_type)));
    }
    if let Some(max_results) = max_results {
        path.push_str(&format!("&MaxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        path.push_str(&format!("&NextToken={}", query(next_token)));
    }
    harness.call("GET", &path, None).await
}

/// The principal ARNs one page reported, in the order it reported them.
fn listed(body: &Value) -> Vec<&str> {
    body["Principals"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["PrincipalArn"].as_str())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn the_principals_holding_a_policy_are_listed_in_pages() {
    let harness = Harness::new();
    create_custom_permissions(&harness, ACCOUNT, "analyst-profile").await;
    create_custom_permissions(&harness, ACCOUNT, "auditor-profile").await;
    let policy = custom_permissions_arn(ACCOUNT, "analyst-profile");
    let other_policy = custom_permissions_arn(ACCOUNT, "auditor-profile");

    // Three kinds of principal hold the policy, and a fourth holds another policy of the
    // same type, so the listing is of the policy rather than of every assignment.
    let account_principal = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:account/default");
    let group_principal = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:group/default/ops");
    let user_principal = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:user/default/analyst");
    let bystander = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:user/default/bystander");
    for principal in [&account_principal, &group_principal, &user_principal] {
        assign(&harness, ACCOUNT, principal, &policy).await;
    }
    assign(&harness, ACCOUNT, &bystander, &other_policy).await;

    // The whole listing, ordered by the principals' own ARNs.
    let (status, body) = list_principals(&harness, ACCOUNT, &policy, None, None, None).await;
    assert_eq!(
        status, 200,
        "the listing expected 200, got {status} with {body}"
    );
    let mut expected = vec![
        account_principal.as_str(),
        group_principal.as_str(),
        user_principal.as_str(),
    ];
    expected.sort_unstable();
    assert_eq!(
        listed(&body),
        expected,
        "expected the principals holding the policy in ARN order, got {body}"
    );
    assert_eq!(
        body["NextToken"],
        Value::Null,
        "a listing that reported every principal has no next page, got {body}"
    );
    assert_eq!(
        body["Principals"][0]["Revision"],
        json!(1),
        "each principal is reported with the revision of its assignment, got {body}"
    );

    // The optional filter limits the listing to principals of one kind.
    for (case, principal_type, expected) in [
        ("users", "USER", vec![user_principal.as_str()]),
        ("groups", "GROUP", vec![group_principal.as_str()]),
        ("the account", "ACCOUNT", vec![account_principal.as_str()]),
    ] {
        let (status, body) =
            list_principals(&harness, ACCOUNT, &policy, Some(principal_type), None, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the filtered listing expected 200, got {status} with {body}"
        );
        assert_eq!(
            listed(&body),
            expected,
            "case {case:?}: expected only principals of that type, got {body}"
        );
        assert_eq!(
            body["Principals"][0]["PrincipalType"],
            json!(principal_type),
            "case {case:?}: each principal reports its own type, got {body}"
        );
    }

    // One principal per page: following the token reports each of them once, in order.
    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let (status, body) =
            list_principals(&harness, ACCOUNT, &policy, None, Some(1), token.as_deref()).await;
        assert_eq!(
            status, 200,
            "the paged listing expected 200, got {status} with {body}"
        );
        let page = listed(&body);
        assert!(
            page.len() <= 1,
            "a page of one holds at most one principal, got {body}"
        );
        paged.extend(page.iter().map(|arn| (*arn).to_string()));
        match body["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    assert_eq!(
        paged.iter().map(String::as_str).collect::<Vec<&str>>(),
        expected,
        "paging one principal at a time reports the same principals in the same order"
    );

    // A policy this store holds no record of is a miss, and a token this service did not
    // issue names no position.
    let unknown_policy = custom_permissions_arn(ACCOUNT, "nothing-created-this");
    let (status, body) = list_principals(&harness, ACCOUNT, &unknown_policy, None, None, None).await;
    assert_eq!(
        status, 404,
        "a policy nothing created expected 404, got {status} with {body}"
    );
    assert_eq!(
        body["Message"],
        json!(format!("Policy {unknown_policy} is not found")),
        "expected the miss to name the policy, got {body}"
    );

    let (status, body) =
        list_principals(&harness, ACCOUNT, &policy, None, None, Some("not-a-token")).await;
    assert_eq!(
        status, 400,
        "a foreign NextToken expected 400, got {status} with {body}"
    );
    assert_eq!(
        body["__type"],
        json!("ValidationException"),
        "expected ValidationException, got {body}"
    );
}

#[tokio::test]
async fn a_batch_naming_one_principal_twice_is_refused() {
    let harness = Harness::new();
    let policy = custom_permissions_arn(ACCOUNT, "analyst-profile");
    let principal = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:user/default/analyst");
    let other = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:group/default/ops");

    // Each list documents its principal ARNs as unique within the request, so a repeated
    // one is refused before anything is written.
    let (status, body) = batch_put(
        &harness,
        ACCOUNT,
        json!({
            "PolicyArn": policy,
            "Assignments": [
                { "PrincipalArn": principal },
                { "PrincipalArn": other },
                { "PrincipalArn": principal },
            ],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a batch put naming a principal twice expected 400, got {status} with {body}"
    );
    assert_eq!(
        body["__type"],
        json!("ValidationException"),
        "expected ValidationException, got {body}"
    );
    assert!(
        body["Message"]
            .as_str()
            .is_some_and(|message| message.contains(&principal)),
        "the refusal must name the principal that repeats, got {body}"
    );

    // Nothing was written: neither principal of the refused batch holds the policy.
    for (case, held_by) in [("the repeated principal", &principal), ("the other entry", &other)] {
        let (_, held) = get_assignment(&harness, ACCOUNT, CUSTOM_PERMISSIONS, held_by).await;
        assert_eq!(
            held["PolicyArn"],
            Value::Null,
            "case {case:?}: the refused batch wrote nothing, got {held}"
        );
    }

    let (status, body) = batch_delete(
        &harness,
        ACCOUNT,
        json!({ "PolicyArn": policy, "PrincipalArns": [principal, other, principal] }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a batch delete naming a principal twice expected 400, got {status} with {body}"
    );
    assert_eq!(
        body["__type"],
        json!("ValidationException"),
        "expected ValidationException, got {body}"
    );
}

#[tokio::test]
async fn a_policy_its_holders_evidence_is_listed_whatever_its_type() {
    let harness = Harness::new();
    // A limits profile is a policy no create of this crate stores a record of, so what
    // says it is there is the assignment itself.
    let policy = limits_profile_arn(ACCOUNT, "lp-0a1b2c3d");
    let holder = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:group/default/ops");
    assign(&harness, ACCOUNT, &holder, &policy).await;

    let (status, body) = list_principals(&harness, ACCOUNT, &policy, None, None, None).await;
    assert_eq!(
        status, 200,
        "a policy its assignments evidence expected 200, got {status} with {body}"
    );
    assert_eq!(
        listed(&body),
        vec![holder.as_str()],
        "expected the principal holding it, got {body}"
    );

    // Another limits profile, which nothing holds and nothing created, is a miss — so the
    // listing does not answer for a policy it knows nothing about.
    let unheld = limits_profile_arn(ACCOUNT, "lp-deadbeef");
    let (status, body) = list_principals(&harness, ACCOUNT, &unheld, None, None, None).await;
    assert_eq!(
        status, 404,
        "a policy nothing holds and nothing created expected 404, got {status} with {body}"
    );

    // Removing the only assignment takes the policy with it: nothing evidences it any
    // more.
    let (status, body) = delete_assignment(&harness, ACCOUNT, &policy, &holder, None).await;
    assert_eq!(
        status, 200,
        "the delete expected 200, got {status} with {body}"
    );
    let (status, body) = list_principals(&harness, ACCOUNT, &policy, None, None, None).await;
    assert_eq!(
        status, 404,
        "after the last assignment went the policy is a miss, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_policy_arn_naming_no_governance_policy_is_refused() {
    let harness = Harness::new();
    let principal = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:user/default/analyst");

    // Rows: an ARN of another vendor, an ARN of this service whose resource portion names
    // another kind of resource, and one whose resource id is not a limits profile's.
    let rows = [
        (
            "another vendor's ARN",
            format!("arn:aws:iam::{ACCOUNT}:policy/ReadOnlyAccess"),
        ),
        (
            "a dashboard of this service",
            format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:dashboard/sales"),
        ),
        (
            "a profile id that is not a limits profile's",
            format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:limits-profile/profile-1"),
        ),
    ];

    for (case, policy_arn) in rows {
        let (status, body) = put_assignment(
            &harness,
            ACCOUNT,
            json!({ "PolicyArn": policy_arn, "PrincipalArn": principal }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            body["__type"],
            json!("ValidationException"),
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert!(
            body["Message"]
                .as_str()
                .is_some_and(|message| message.contains(&policy_arn)),
            "case {case:?}: the refusal must name the value it refused, got {body}"
        );
    }
}
