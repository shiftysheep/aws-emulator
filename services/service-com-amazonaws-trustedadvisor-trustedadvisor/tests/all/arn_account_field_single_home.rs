// SPDX-License-Identifier: CC0-1.0

//! WHICH colon-separated field of an ARN this service reads the owning account
//! from, driven over HTTP through the same `MultiServiceRouter` the emulator
//! serves with.
//!
//! The rule: **the account an ARN names is the field the workspace's shared ARN
//! reading declares as the account field (`service_common::arn::ARN_ACCOUNT_FIELD`),
//! and no other field of the ARN names it** — so every ownership decision of this
//! service (an account-level view, the per-resource refusal, the organization
//! filter) is taken from that one position, and a value of account form sitting
//! anywhere else in the ARN decides nothing.
//!
//! The crate's derivation (`state::arn_account` -> `arn_account_id` ->
//! `is_foreign_resource` -> `foreign_resource_refusal`) names that field from the
//! shared module rather than writing the index out again, so the format cannot be
//! stated two ways; the account FORM half of the same derivation
//! (`state::is_account_id`) already reads from there. The rows below build every
//! ARN by PLACING the account at that shared index, so the position the service
//! reads and the position the shared module declares are pinned to each other,
//! and they drive both operations that reach the derivation:
//!
//! * `BatchUpdateRecommendationResourceExclusion`, whose every entry carries its
//!   owning account in an ARN the caller writes;
//! * `ListRecommendationsForResource`, whose input is an arbitrary AWS resource
//!   ARN, the one input of this service that leaves the account position open
//!   (`AwsResourceArn`, pattern
//!   `^arn:aws(-\w+)*:[\w\d-]+:([\w\d-]*)?:[\w\d_-]*([:/].+)*$`,
//!   `smithy_query(query="shape",shape="AwsResourceArn",
//!   model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`),
//!   so a foreign-looking account id can be put in its other fields too.
//!
//! What each value in the account position MEANS is pinned in
//! `tests/all/arn_account_segment_form.rs`, and this operation's own refusal in
//! `tests/all/batch_exclusion_foreign_account.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_trustedadvisor_trustedadvisor::state::{
    arn_account, arn_account_id, is_foreign_resource, SupportPlan,
};
use service_common::arn::{ARN_ACCOUNT_FIELD, ARN_FIELDS};
use smithy_server_runtime::MultiServiceRouter;

use crate::recommendation_loop::{call, dispatch, emulator_on_plan, error_code, label};

/// The path `BatchUpdateRecommendationResourceExclusion` binds.
const BATCH_PATH: &str = "/v1/batch-update-recommendation-resource-exclusion";

/// An account id other than the caller's: twelve decimal digits, the only form
/// the modelled `AccountId` carries.
const OTHER_ACCOUNT: &str = "111122223333";

/// A seeded check whose recommendation is `standard` — the type whose resources
/// the batch operation applies to. Source: the `SEED` table in `src/state.rs`.
const STANDARD_CHECK: &str = "amazon-ebs-snapshots";

/// A recommendation-resource ARN of this service with `account` written at the
/// field the SHARED reading names as the account field, and every other field as
/// `RecommendationResourceArn` declares it.
///
/// The account is placed by index rather than spelled into a format string, so a
/// row says "the account field" and not "the fifth colon".
fn resource_arn_with_account_at_field(account: &str, resource_id: &str) -> String {
    let mut fields = [
        "arn".to_string(),
        "aws".to_string(),
        "trustedadvisor".to_string(),
        String::new(),
        String::new(),
        format!("recommendation-resource/{STANDARD_CHECK}-recommendation/{resource_id}"),
    ];
    assert_eq!(
        fields.len(),
        ARN_FIELDS,
        "case the recommendation-resource ARN: expected {ARN_FIELDS} ARN fields, got {}",
        fields.len()
    );
    fields[ARN_ACCOUNT_FIELD] = account.to_string();
    fields.join(":")
}

/// An EC2 instance ARN whose `account` sits at the shared account field, whose
/// REGION field holds `region` and whose resource id is `resource_id` — the three
/// places an account-shaped value can appear in an `AwsResourceArn`.
///
/// The instance id names no seeded resource, so a row that is not refused is
/// answered with the operation's own empty list.
fn aws_resource_arn(account: &str, region: &str, resource_id: &str) -> String {
    let mut fields = [
        "arn".to_string(),
        "aws".to_string(),
        "ec2".to_string(),
        region.to_string(),
        String::new(),
        format!("instance/{resource_id}"),
    ];
    fields[ARN_ACCOUNT_FIELD] = account.to_string();
    fields.join(":")
}

/// The request body for one `(arn, isExcluded)` entry.
fn one_entry(arn: &str, is_excluded: bool) -> Value {
    json!({
        "recommendationResourceExclusions": [{"arn": arn, "isExcluded": is_excluded}],
    })
}

/// The modelled URI of `ListRecommendationsForResource` for one AWS resource ARN.
fn resource_read_path(arn: &str) -> String {
    format!("/v1/recommendations-for-resource/{}", label(arn))
}

/// A mounted emulator whose account's support plan includes the Trusted Advisor
/// API, so a row that is not refused for its resource reaches the handler.
fn emulator() -> MultiServiceRouter {
    emulator_on_plan(SupportPlan::Business).0
}

#[test]
fn the_account_an_arn_names_is_the_field_the_shared_reading_declares() {
    // Rows differ along WHICH field of one ARN carries an account-shaped value:
    // only the shared account field names the account, so a twelve-digit value in
    // the Region or in the resource id names none.
    let caller = engine::EMULATOR_ACCOUNT_ID;
    let rows: Vec<(String, String, Option<&str>)> = vec![
        (
            "the caller's account in the account field".to_string(),
            aws_resource_arn(caller, "us-east-1", "i-0fffffffffffffff0"),
            Some(caller),
        ),
        (
            "another account in the account field".to_string(),
            aws_resource_arn(OTHER_ACCOUNT, "us-east-1", "i-0fffffffffffffff0"),
            Some(OTHER_ACCOUNT),
        ),
        (
            "another account in the Region field, the caller's in the account field".to_string(),
            aws_resource_arn(caller, OTHER_ACCOUNT, "i-0fffffffffffffff0"),
            Some(caller),
        ),
        (
            "another account in the resource id, the caller's in the account field".to_string(),
            aws_resource_arn(caller, "us-east-1", OTHER_ACCOUNT),
            Some(caller),
        ),
        (
            "another account in the Region field and none in the account field".to_string(),
            aws_resource_arn("", OTHER_ACCOUNT, "i-0fffffffffffffff0"),
            None,
        ),
        (
            "another account in the resource id and none in the account field".to_string(),
            aws_resource_arn("", "us-east-1", OTHER_ACCOUNT),
            None,
        ),
        (
            "a recommendation-resource ARN of another account".to_string(),
            resource_arn_with_account_at_field(OTHER_ACCOUNT, "res-ebs-0001"),
            Some(OTHER_ACCOUNT),
        ),
        (
            "a recommendation-resource ARN of the caller".to_string(),
            resource_arn_with_account_at_field(caller, "res-ebs-0001"),
            Some(caller),
        ),
    ];

    for (case, arn, expected) in rows {
        // The field read is the field the shared module declares: the segment at
        // that index, as the value was written.
        let segment = arn
            .split(':')
            .nth(ARN_ACCOUNT_FIELD)
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case:?}: {arn} has no account field"));
        let read = arn_account(&arn);
        assert_eq!(
            read,
            Some(segment.as_str()),
            "case {case:?}: expected the account field {segment:?} of {arn}, got {read:?}"
        );

        let owner = arn_account_id(&arn);
        assert_eq!(
            owner.as_deref(),
            expected,
            "case {case:?}: expected {arn} to name the owning account {expected:?}, got {owner:?}"
        );

        let expected_foreign = expected.is_some_and(|account| account != caller);
        let foreign = is_foreign_resource(&arn);
        assert_eq!(
            foreign, expected_foreign,
            "case {case:?}: expected {arn} to be another account's resource: {expected_foreign}, \
             got {foreign}"
        );
    }

    // The two cases the derivation's own doc rests on, unchanged by naming the
    // index: a string with fewer fields than an ARN has no account field at all,
    // and a present but empty field is read as the empty segment, which is no
    // account.
    let short: String = ["arn", "aws", "ec2", "us-east-1", "", "instance/i-0fffffffffffffff0"]
        .iter()
        .take(ARN_ACCOUNT_FIELD)
        .copied()
        .collect::<Vec<&str>>()
        .join(":");
    assert_eq!(
        arn_account(&short),
        None,
        "case {short:?}: expected a string with fewer fields than an ARN to name no account \
         field, got {:?}",
        arn_account(&short)
    );
    let empty = aws_resource_arn("", "us-east-1", "i-0fffffffffffffff0");
    assert_eq!(
        arn_account(&empty),
        Some(""),
        "case {empty:?}: expected an empty account field to read as the empty segment, got {:?}",
        arn_account(&empty)
    );
    assert_eq!(
        arn_account_id(&empty),
        None,
        "case {empty:?}: expected an empty account field to name no account, got {:?}",
        arn_account_id(&empty)
    );
}

#[tokio::test]
async fn both_operations_scope_on_the_shared_account_field() {
    let router = emulator();

    // The WRITE path: an entry whose account field holds another account is
    // refused for that resource, and one whose account field holds the caller's
    // reaches the operation's own per-entry answer — here a resource id the store
    // holds nothing for, so no write is needed to tell the two apart.
    let foreign_entry = resource_arn_with_account_at_field(OTHER_ACCOUNT, "res-ebs-9999");
    let (status, errortype, response) = dispatch(
        &router,
        "PUT",
        BATCH_PATH,
        Some(one_entry(&foreign_entry, true)),
    )
    .await;
    assert_eq!(
        status, 403,
        "case the batch entry of another account: expected 403, got {status} with {response}"
    );
    assert_eq!(
        errortype.as_deref(),
        Some("AccessDeniedException"),
        "case the batch entry of another account: expected x-amzn-errortype \
         AccessDeniedException, got {errortype:?} with {response}"
    );
    assert_eq!(
        error_code(&response),
        "AccessDeniedException",
        "case the batch entry of another account: expected __type AccessDeniedException, got \
         {response}"
    );
    assert_eq!(
        response["message"].as_str(),
        Some(format!("Access denied to resource: {foreign_entry}").as_str()),
        "case the batch entry of another account: expected the refusal to name {foreign_entry}, \
         got {response}"
    );

    let own_entry = resource_arn_with_account_at_field(engine::EMULATOR_ACCOUNT_ID, "res-ebs-9999");
    let (status, response) = call(
        &router,
        "PUT",
        BATCH_PATH,
        Some(one_entry(&own_entry, true)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the batch entry of the caller: expected the operation's own answer, got {status} \
         with {response}"
    );
    assert_eq!(
        response["batchUpdateRecommendationResourceExclusionErrors"][0]["errorCode"].as_str(),
        Some("ResourceNotFoundException"),
        "case the batch entry of the caller: expected a per-entry ResourceNotFoundException, got \
         {response}"
    );

    // The READ path, over the ARN forms only the account field decides: a
    // foreign account in the Region field or in the resource id is served, and
    // only the account field refuses.
    let caller = engine::EMULATOR_ACCOUNT_ID;
    let served = [
        (
            "another account in the Region field",
            aws_resource_arn(caller, OTHER_ACCOUNT, "i-0fffffffffffffff0"),
        ),
        (
            "another account in the resource id",
            aws_resource_arn(caller, "us-east-1", OTHER_ACCOUNT),
        ),
        (
            "no account in the account field",
            aws_resource_arn("", OTHER_ACCOUNT, "i-0fffffffffffffff0"),
        ),
    ];
    for (case, arn) in served {
        let (status, response) = call(&router, "GET", &resource_read_path(&arn), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {arn} to be served, got {status} with {response}"
        );
        assert_eq!(
            response["recommendationForResourceSummaries"],
            json!([]),
            "case {case:?}: expected an empty list for an ARN no recommendation flagged, got \
             {response}"
        );
    }

    let refused = aws_resource_arn(OTHER_ACCOUNT, "us-east-1", "i-0fffffffffffffff0");
    let (status, response) = call(&router, "GET", &resource_read_path(&refused), None).await;
    assert_eq!(
        status, 403,
        "case another account in the account field: expected 403 for {refused}, got {status} with \
         {response}"
    );
    assert_eq!(
        response["message"].as_str(),
        Some(format!("Access denied to resource: {refused}").as_str()),
        "case another account in the account field: expected the refusal to name {refused}, got \
         {response}"
    );
}
