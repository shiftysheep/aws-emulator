// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the `CustomerPolicyStatus` of a stored policy lets
//! a caller DO with it, as opposed to what it reports.
//!
//! `Policy$PolicyStatus` states the rule for both of its values: `ACTIVE` is
//! "the administrator can manage and delete the policy", and
//! `OUT_OF_ADMIN_SCOPE` is "the administrator can view the policy, but they
//! can't edit or delete the policy. Existing policy protections stay in place".
//! So a stored policy the administrative scope governing it does not cover is
//! READ-ONLY: `PutPolicy` naming its `PolicyId` and `DeletePolicy` naming it are
//! both refused with the modelled `InvalidOperationException`, the stored
//! document, its `PolicyUpdateToken` and its tags are left as they were, and the
//! policy keeps being readable. A policy that scope DOES cover is editable and
//! deletable as before.
//!
//! A policy outside the scope in force is also not the caller's to MINT: an
//! `AdminScope` names the policy types its administrator "can create and manage"
//! and the Regions it "can perform actions in", so `PutPolicy` with no
//! `PolicyId` is refused with the same modelled `InvalidOperationException` and
//! stores nothing, rather than minting the policy the same response would report
//! `OUT_OF_ADMIN_SCOPE` and that its own creator could then neither edit nor
//! delete.
//!
//! That is weighed against the policy the call WOULD STORE, so it holds of an
//! edit as much as of a create: `PutPolicy` naming a `PolicyId` is refused the
//! same way when the document it carries would rewrite a covered policy into one
//! the scope does not cover, and the stored policy is left untouched and as
//! manageable as it was.
//!
//! The rules are asserted over a TABLE, not over one request: the administrative
//! scopes ([`crate::policy_status_derivation::scope_cases`] — all-enabled and
//! listed forms of the policy-type and Region scopes, and each of them absent),
//! every policy type of
//! [`crate::policy_status_derivation::POLICY_TYPES`] and both Regions the
//! suite uses, so each row's expected status is derived from the rule rather
//! than written down. A row whose policy the scope does not cover is stored the
//! only way the service allows — created while the organisation's default
//! administrator governs, then narrowed out of scope, the sequence
//! [`widening_the_administrative_scope_makes_the_policy_editable_again`] drives.
//!
//! Every test drives the service the way a client does — an awsJson1_1 `POST /`
//! through the router, reusing the request harness in
//! [`crate::policy_lifecycle`] — so the assertions are about the WIRE response.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::administrator_gated_operations::error_message;
use crate::policy_lifecycle::{
    call, call_in, emulator_with_administrator, error_code, ACCOUNT, REGION,
};
use crate::policy_status_derivation::{
    admin_scope, document, emulator_with_another_default_administrator, expected_status,
    get_policy_status, put_admin_scope, put_new, scope_cases, OTHER_REGION, POLICY_TYPES,
};

/// The `CustomerPolicyStatus` of a policy a governing administrative scope does
/// not cover.
const OUT_OF_ADMIN_SCOPE: &str = "OUT_OF_ADMIN_SCOPE";

/// The modelled error a refused edit or delete of a view-only policy answers.
const REFUSAL: &str = "InvalidOperationException";

/// One stored policy, as the test needs to address it: its id, the current
/// update token and the name the stored document carries.
struct Stored {
    policy_id: String,
    update_token: String,
    policy_name: String,
}

/// Create one policy of `security_service_type` in `region` and answer what the
/// test needs to address it afterwards.
async fn create(
    router: &MultiServiceRouter,
    case: &str,
    security_service_type: &str,
    resource_type: &str,
    region: &str,
) -> Stored {
    let document = document(security_service_type, resource_type, None);
    let stored = put_new(router, case, &document, region).await;
    Stored {
        policy_id: stored["PolicyId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no minted PolicyId in {stored}"))
            .to_string(),
        update_token: stored["PolicyUpdateToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no minted PolicyUpdateToken in {stored}"))
            .to_string(),
        policy_name: stored["PolicyName"].as_str().unwrap_or_default().to_string(),
    }
}

/// An edit of `stored`: the same document, renamed, carrying the policy's id and
/// the token it was last reported with.
fn edit(
    stored: &Stored,
    security_service_type: &str,
    resource_type: &str,
    new_name: &str,
) -> Value {
    let mut policy = document(security_service_type, resource_type, None);
    policy["PolicyId"] = json!(stored.policy_id);
    policy["PolicyUpdateToken"] = json!(stored.update_token);
    policy["PolicyName"] = json!(new_name);
    json!({ "Policy": policy })
}

/// The whole stored `Policy` `GetPolicy` reports, which a refused mutation must
/// leave untouched.
async fn read(router: &MultiServiceRouter, case: &str, policy_id: &str) -> Value {
    let (status, body) = call(router, "GetPolicy", &json!({ "PolicyId": policy_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetPolicy to answer 200, got {status} with {body}"
    );
    body["Policy"].clone()
}

/// A view-only policy refuses the edit and the delete, keeps its document, its
/// token and its readability — and a policy the scope covers accepts both.
#[tokio::test]
async fn an_out_of_scope_policy_refuses_the_edit_and_the_delete() {
    for case in scope_cases() {
        let router = emulator_with_another_default_administrator().await;

        // Every row is created BEFORE the caller's own scope comes into force:
        // a policy that scope does not cover is not one it would let the caller
        // create (the suite's second rule), so the only way to a STORED
        // out-of-scope policy is the supported one — create it while the
        // organisation's default administrator governs, then narrow.
        let mut created: Vec<(String, Stored, &'static str, &'static str, &'static str)> =
            Vec::new();
        for (security_service_type, resource_type) in POLICY_TYPES {
            for region in [REGION, OTHER_REGION] {
                let row = format!("{}/{security_service_type}/{region}", case.name);
                let stored =
                    create(&router, &row, security_service_type, resource_type, region).await;
                created.push((row, stored, security_service_type, resource_type, region));
            }
        }

        put_admin_scope(&router, case.name, &case.scope).await;

        for (row, stored, security_service_type, resource_type, region) in &created {
            let row = row.as_str();
            let region = *region;
            let want = expected_status(&case, security_service_type, region);
            {
                let reported = get_policy_status(&router, row, &stored.policy_id, REGION).await;
                assert_eq!(
                    reported,
                    json!(want),
                    "case {row:?}: expected the stored policy to be reported {want}, got {reported}"
                );

                let request = edit(stored, security_service_type, resource_type, "renamed");
                let (status, body) = call_in(&router, "PutPolicy", &request, region).await;
                if want == OUT_OF_ADMIN_SCOPE {
                    assert_eq!(
                        status, 400,
                        "case {row:?}: expected the edit of a view-only policy to be refused \
                         with 400, got {status} with {body}"
                    );
                    assert_eq!(
                        error_code(&body),
                        REFUSAL,
                        "case {row:?}: expected the refusal {REFUSAL}, got {body}"
                    );
                    // Nothing was written: the document, the tags and the token
                    // the caller already held are all still current, so the
                    // policy's protections stay exactly as they were.
                    let after = read(&router, row, &stored.policy_id).await;
                    assert_eq!(
                        after["PolicyName"],
                        json!(stored.policy_name),
                        "case {row:?}: a refused edit must leave the stored document alone, got \
                         {after}"
                    );
                    assert_eq!(
                        after["PolicyUpdateToken"],
                        json!(stored.update_token),
                        "case {row:?}: a refused edit must not rotate the PolicyUpdateToken, got \
                         {after}"
                    );

                    // The cleanup selector is a dimension of the refusal: a
                    // delete that would ALSO take the policy's protections with
                    // it is refused exactly as the bare one is, because
                    // "existing policy protections stay in place".
                    for cleanup in [false, true] {
                        let (status, body) = call_in(
                            &router,
                            "DeletePolicy",
                            &json!({
                                "PolicyId": stored.policy_id,
                                "DeleteAllPolicyResources": cleanup
                            }),
                            region,
                        )
                        .await;
                        assert_eq!(
                            status, 400,
                            "case {row:?}: expected the delete of a view-only policy with \
                             DeleteAllPolicyResources {cleanup} to be refused with 400, got \
                             {status} with {body}"
                        );
                        assert_eq!(
                            error_code(&body),
                            REFUSAL,
                            "case {row:?}: expected the refusal {REFUSAL} with \
                             DeleteAllPolicyResources {cleanup}, got {body}"
                        );
                    }
                    let after = read(&router, row, &stored.policy_id).await;
                    assert_eq!(
                        after["PolicyId"],
                        json!(stored.policy_id),
                        "case {row:?}: a refused delete must leave the policy readable, got \
                         {after}"
                    );
                } else {
                    // "The administrator can manage and delete the policy":
                    // both mutations go through, exactly as before.
                    assert_eq!(
                        status, 200,
                        "case {row:?}: expected the edit of an in-scope policy to answer 200, \
                         got {status} with {body}"
                    );
                    assert_eq!(
                        body["Policy"]["PolicyName"],
                        json!("renamed"),
                        "case {row:?}: expected the edit to be reported, got {}",
                        body["Policy"]
                    );
                    assert_ne!(
                        body["Policy"]["PolicyUpdateToken"],
                        json!(stored.update_token),
                        "case {row:?}: expected a successful edit to rotate the \
                         PolicyUpdateToken, got {}",
                        body["Policy"]
                    );
                    let after = read(&router, row, &stored.policy_id).await;
                    assert_eq!(
                        after["PolicyName"],
                        json!("renamed"),
                        "case {row:?}: expected the edit to be persisted, got {after}"
                    );

                    let (status, body) = call_in(
                        &router,
                        "DeletePolicy",
                        &json!({ "PolicyId": stored.policy_id }),
                        region,
                    )
                    .await;
                    assert_eq!(
                        status, 200,
                        "case {row:?}: expected the delete of an in-scope policy to answer 200, \
                         got {status} with {body}"
                    );
                    let (status, body) = call(
                        &router,
                        "GetPolicy",
                        &json!({ "PolicyId": stored.policy_id }),
                    )
                    .await;
                    assert_eq!(
                        status, 400,
                        "case {row:?}: expected the deleted policy to be gone, got {status} with \
                         {body}"
                    );
                    assert_eq!(
                        error_code(&body),
                        "ResourceNotFoundException",
                        "case {row:?}: expected the deleted policy to be not found, got {body}"
                    );
                }
            }
        }
    }
}

/// Whether a policy may be edited is decided per CALL from the scope that
/// governs it, so narrowing the administrator's scope makes a policy view-only
/// and widening it makes the very same policy editable and deletable again —
/// with the token the refused edit was not allowed to rotate.
#[tokio::test]
async fn widening_the_administrative_scope_makes_the_policy_editable_again() {
    let router = emulator_with_another_default_administrator().await;
    let (security_service_type, resource_type) = POLICY_TYPES[0];
    let stored = create(
        &router,
        "initially-in-scope",
        security_service_type,
        resource_type,
        REGION,
    )
    .await;

    // Narrowed to another Region, so the policy is out of the caller's scope.
    put_admin_scope(
        &router,
        "narrowed",
        &admin_scope(
            json!({ "AllPolicyTypesEnabled": true }),
            json!({ "Regions": [OTHER_REGION] }),
        ),
    )
    .await;
    for (operation, request) in [
        (
            "PutPolicy",
            edit(&stored, security_service_type, resource_type, "renamed"),
        ),
        (
            "DeletePolicy",
            json!({ "PolicyId": stored.policy_id }),
        ),
    ] {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case narrowed/{operation}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            REFUSAL,
            "case narrowed/{operation}: expected the refusal {REFUSAL}, got {body}"
        );
    }

    // Widened again: the same policy, never touched in between, takes the edit
    // the narrowed scope refused — with the token it still carries.
    put_admin_scope(
        &router,
        "widened",
        &admin_scope(
            json!({ "AllPolicyTypesEnabled": true }),
            json!({ "AllRegionsEnabled": true }),
        ),
    )
    .await;
    let request = edit(&stored, security_service_type, resource_type, "renamed");
    let (status, body) = call(&router, "PutPolicy", &request).await;
    assert_eq!(
        status, 200,
        "case widened: expected the edit to answer 200, got {status} with {body}"
    );
    assert_eq!(
        body["Policy"]["PolicyName"],
        json!("renamed"),
        "case widened: expected the edit to be reported, got {}",
        body["Policy"]
    );
    let (status, body) = call(
        &router,
        "DeletePolicy",
        &json!({ "PolicyId": stored.policy_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case widened: expected the delete to answer 200, got {status} with {body}"
    );
}

/// Every `PolicyId` the store holds, paged through `ListPolicies` — so a refused
/// create can be shown to have added nothing.
async fn stored_policy_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(next) = &token {
            request["NextToken"] = json!(next);
        }
        let (status, body) = call(router, "ListPolicies", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListPolicies to answer 200, got {status} with {body}"
        );
        ids.extend(
            body["PolicyList"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no PolicyList in {body}"))
                .iter()
                .filter_map(|summary| summary["PolicyId"].as_str().map(str::to_string)),
        );
        match body["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    ids.sort();
    ids
}

/// A policy outside the administrative scope in force is not the caller's to
/// MINT: `PutPolicy` with no `PolicyId` is refused with the modelled
/// `InvalidOperationException` naming the administrator and each grant its scope
/// withholds, and stores nothing — while a policy that scope covers is created
/// and reported `ACTIVE`.
#[tokio::test]
async fn the_scope_in_force_refuses_to_create_a_policy_it_does_not_cover() {
    for case in scope_cases() {
        let router = emulator_with_another_default_administrator().await;
        put_admin_scope(&router, case.name, &case.scope).await;

        for (security_service_type, resource_type) in POLICY_TYPES {
            for region in [REGION, OTHER_REGION] {
                let row = format!("{}/{security_service_type}/{region}", case.name);
                let want = expected_status(&case, security_service_type, region);
                let before = stored_policy_ids(&router, &row).await;
                let request = json!({ "Policy": document(security_service_type, resource_type, None) });
                let (status, body) = call_in(&router, "PutPolicy", &request, region).await;

                if want != OUT_OF_ADMIN_SCOPE {
                    // "The administrator can manage and delete the policy": the
                    // create goes through and reports the derived status.
                    assert_eq!(
                        status, 200,
                        "case {row:?}: expected the create of a policy the scope covers to answer \
                         200, got {status} with {body}"
                    );
                    assert_eq!(
                        body["Policy"]["PolicyStatus"],
                        json!("ACTIVE"),
                        "case {row:?}: expected the created policy to be reported ACTIVE, got {}",
                        body["Policy"]
                    );
                    continue;
                }

                assert_eq!(
                    status, 400,
                    "case {row:?}: expected the create of a policy the scope does not cover to be \
                     refused with 400, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    REFUSAL,
                    "case {row:?}: expected the refusal {REFUSAL}, got {body}"
                );

                // The message is built from the request and the store: it names
                // the administrator whose scope decided, and each of the two
                // independent grants that scope withholds — and not the one it
                // grants.
                let message = error_message(&body);
                assert!(
                    message.contains(ACCOUNT),
                    "case {row:?}: expected the refusal to name the administrator {ACCOUNT}, got \
                     {message:?}"
                );
                for (granted, named) in [
                    (
                        (case.manages_policy_type)(security_service_type),
                        format!("the policy type {security_service_type}"),
                    ),
                    (
                        (case.manages_region)(region),
                        format!("the Region {region}"),
                    ),
                ] {
                    assert_eq!(
                        message.contains(&named),
                        !granted,
                        "case {row:?}: expected the refusal to name {named:?} exactly when the \
                         scope withholds it, got {message:?}"
                    );
                }

                // Nothing was written: a refused create leaves the store as it
                // was, so no policy the caller can neither edit nor delete is
                // left behind.
                let after = stored_policy_ids(&router, &row).await;
                assert_eq!(
                    after, before,
                    "case {row:?}: a refused create must store no policy"
                );
            }
        }
    }
}

/// One row of the edit table: a stored policy, the type and resource type it was
/// created with, and the ones the edit rewrites it to.
struct EditRow {
    row: String,
    stored: Stored,
    stored_type: &'static str,
    stored_resource_type: &'static str,
    target_type: &'static str,
    target_resource_type: &'static str,
}

/// An edit is weighed against the policy it WOULD STORE, not only against the
/// one the store already holds: `PutPolicy` naming a `PolicyId` is refused with
/// the modelled `InvalidOperationException` whenever the policy the call would
/// leave behind is one the scope in force does not cover, so an edit cannot mint
/// the very policy the create branch refuses — one its own administrator could
/// then neither edit nor delete.
///
/// The table is every (stored type → edited-to type) pair of [`POLICY_TYPES`]
/// under every scope row, so what each row expects is computed from the rule
/// rather than written down, and the pairs that change the type are rows the
/// suite never had.
#[tokio::test]
async fn an_edit_cannot_carry_a_policy_out_of_the_scope_in_force() {
    for case in scope_cases() {
        let router = emulator_with_another_default_administrator().await;

        // Every row's policy is created BEFORE the caller's own scope comes into
        // force, so the STORED type is a dimension of the table rather than only
        // the types that scope happens to cover.
        let mut rows: Vec<EditRow> = Vec::new();
        for &(stored_type, stored_resource_type) in POLICY_TYPES {
            for &(target_type, target_resource_type) in POLICY_TYPES {
                let row = format!("{}/{stored_type}-to-{target_type}", case.name);
                let stored =
                    create(&router, &row, stored_type, stored_resource_type, REGION).await;
                rows.push(EditRow {
                    row,
                    stored,
                    stored_type,
                    stored_resource_type,
                    target_type,
                    target_resource_type,
                });
            }
        }

        put_admin_scope(&router, case.name, &case.scope).await;

        for case_row in &rows {
            let row = case_row.row.as_str();
            let stored_in_scope =
                expected_status(&case, case_row.stored_type, REGION) != OUT_OF_ADMIN_SCOPE;
            let target_in_scope =
                expected_status(&case, case_row.target_type, REGION) != OUT_OF_ADMIN_SCOPE;
            let request = edit(
                &case_row.stored,
                case_row.target_type,
                case_row.target_resource_type,
                "renamed",
            );
            let (status, body) = call_in(&router, "PutPolicy", &request, REGION).await;

            if stored_in_scope && target_in_scope {
                // Both the policy the store holds and the one this call writes
                // are the administrator's to manage, so the edit goes through.
                assert_eq!(
                    status, 200,
                    "case {row:?}: expected an edit the scope covers to answer 200, got {status} \
                     with {body}"
                );
                assert_eq!(
                    body["Policy"]["SecurityServicePolicyData"]["Type"],
                    json!(case_row.target_type),
                    "case {row:?}: expected the edited type to be reported, got {}",
                    body["Policy"]
                );
                assert_eq!(
                    body["Policy"]["PolicyStatus"],
                    json!("ACTIVE"),
                    "case {row:?}: expected the edited policy to be reported ACTIVE, got {}",
                    body["Policy"]
                );
                continue;
            }

            assert_eq!(
                status, 400,
                "case {row:?}: expected the edit to be refused with 400 because the policy it \
                 would store is outside the scope in force, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                REFUSAL,
                "case {row:?}: expected the refusal {REFUSAL}, got {body}"
            );
            if stored_in_scope {
                // The stored policy is one the scope covers, so what was refused
                // is the policy this call WOULD have written: the message names
                // the administrator whose scope decided and the grant it
                // withholds from that policy.
                let message = error_message(&body);
                assert!(
                    message.contains(ACCOUNT),
                    "case {row:?}: expected the refusal to name the administrator {ACCOUNT}, got \
                     {message:?}"
                );
                let withheld = format!("the policy type {}", case_row.target_type);
                assert!(
                    message.contains(&withheld),
                    "case {row:?}: expected the refusal to name {withheld:?}, got {message:?}"
                );
            }

            // Nothing was written: the stored document, its type and its token
            // are all exactly as they were, so no policy the caller can neither
            // edit nor delete is left behind.
            let after = read(&router, row, &case_row.stored.policy_id).await;
            assert_eq!(
                after["SecurityServicePolicyData"]["Type"],
                json!(case_row.stored_type),
                "case {row:?}: a refused edit must leave the stored type alone, got {after}"
            );
            assert_eq!(
                after["PolicyName"],
                json!(case_row.stored.policy_name),
                "case {row:?}: a refused edit must leave the stored document alone, got {after}"
            );
            assert_eq!(
                after["PolicyUpdateToken"],
                json!(case_row.stored.update_token),
                "case {row:?}: a refused edit must not rotate the PolicyUpdateToken, got {after}"
            );

            if stored_in_scope {
                // And the policy is left exactly as manageable as it was: still
                // reported in scope, and still taking the edit that keeps it
                // there — the refusal is about the policy the call would have
                // written, not about the one the store holds.
                assert_eq!(
                    after["PolicyStatus"],
                    json!("ACTIVE"),
                    "case {row:?}: a refused edit must leave the policy ACTIVE, got {after}"
                );
                let request = edit(
                    &case_row.stored,
                    case_row.stored_type,
                    case_row.stored_resource_type,
                    "renamed-in-place",
                );
                let (status, body) = call_in(&router, "PutPolicy", &request, REGION).await;
                assert_eq!(
                    status, 200,
                    "case {row:?}: expected the policy to stay editable after the refused edit, \
                     got {status} with {body}"
                );
                assert_eq!(
                    body["Policy"]["PolicyName"],
                    json!("renamed-in-place"),
                    "case {row:?}: expected the in-scope edit to be reported, got {}",
                    body["Policy"]
                );
            }
        }
    }
}

/// The ordinary single-administrator organisation is untouched: with no
/// delegated administrator configured for the caller, every policy is in the
/// default administrator's full scope, so every policy type is editable and
/// deletable.
#[tokio::test]
async fn the_default_administrator_edits_and_deletes_every_policy() {
    let router = emulator_with_administrator().await;
    for (security_service_type, resource_type) in POLICY_TYPES {
        for region in [REGION, OTHER_REGION] {
            let row = format!("{security_service_type}/{region}");
            let stored =
                create(&router, &row, security_service_type, resource_type, region).await;
            let reported = get_policy_status(&router, &row, &stored.policy_id, region).await;
            assert_eq!(
                reported,
                json!("ACTIVE"),
                "case {row:?}: the default administrator's policies are ACTIVE, got {reported}"
            );

            let request = edit(&stored, security_service_type, resource_type, "renamed");
            let (status, body) = call_in(&router, "PutPolicy", &request, region).await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected the edit to answer 200, got {status} with {body}"
            );
            let (status, body) = call_in(
                &router,
                "DeletePolicy",
                &json!({ "PolicyId": stored.policy_id }),
                region,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected the delete to answer 200, got {status} with {body}"
            );
        }
    }
}
