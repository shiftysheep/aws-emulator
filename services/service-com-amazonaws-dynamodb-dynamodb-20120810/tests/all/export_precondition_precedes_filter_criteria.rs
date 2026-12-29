// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal an `ExportTableToPointInTime` earns when the table it addresses cannot be
//! exported AND the criteria it carries cannot be read.
//!
//! THE RULE: the SOURCE TABLE's point-in-time-recovery precondition is settled before anything
//! the `FilterSpecification` says. A table with no point in time to export from is refused with
//! the modelled `PointInTimeRecoveryUnavailableException` ("Point in time recovery is not
//! enabled for table '<name>'") whatever is wrong with the criteria beside it, because the
//! export has no point in time to read the table at and the criteria select nothing either way;
//! with that precondition met, the same criteria earn the `ValidationException` the criteria's
//! own rule states.
//!
//! The rows span what the rule generalises over: the FORM the malformed criteria take — an
//! expression-attribute-VALUE map key of no characters, a NAMES map key of no characters, a
//! filter expression that does not parse, a key condition written with an operator the member
//! has no form for, and a substitution token no expression references — crossed with the
//! recovery state of the addressed table. Each row is driven twice: once against a table whose
//! recovery is OFF, where the precondition answers, and once against a table whose recovery is
//! ON, where the criteria answer; a table whose recovery is on and whose criteria are well
//! formed is SERVED, so the rows are about the two refusals and not about the operation.
//!
//! The boundary of the rule is the SIZE of an entry of the substitution map, which is a fault of
//! the request alone and is settled ahead of the table it addresses
//! (`tests/all/request_facts_before_resource_lookup.rs` pins that one).
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, with Amazon S3 mounted beside this service on ONE engine so the export has a
//! destination that really exists, and each table is waited for by POLLING the reader for the
//! status the clock owes it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{
    call, create_bucket, describe_when_active, emulator_with_s3, error_code, error_type, message,
    ok, REGION,
};

/// The bucket every export of this suite writes to.
const BUCKET: &str = "export-precondition-precedes-filter";

/// The table whose point-in-time recovery stays OFF: it has no point in time to export from.
const WITHOUT_RECOVERY: &str = "ExportPreconditionOff";

/// The table whose recovery is ON, which the same criteria are driven against.
const WITH_RECOVERY: &str = "ExportPreconditionOn";

/// The `__type` of the modelled refusal of a table with no point in time to export from, as a
/// client reads it off the wire.
const RECOVERY_UNAVAILABLE_TYPE: &str =
    "com.amazonaws.dynamodb.v20120810#PointInTimeRecoveryUnavailableException";

/// One on-demand table with one item in it, ready to be exported.
async fn table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": name, "Item": {"Part": {"S": "only"}}}),
    )
    .await;
}

/// One token no other call of this suite uses, so no row is a replay of the row before it.
fn fresh_token() -> String {
    static NEXT: ::std::sync::atomic::AtomicUsize = ::std::sync::atomic::AtomicUsize::new(0);
    format!(
        "export-precondition-{}",
        NEXT.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed)
    )
}

/// The export request this suite sends `table`, carrying `filter` as its criteria.
fn request(name: &str, filter: Option<Value>) -> Value {
    let mut body = json!({
        "TableArn": state::table_arn(REGION, name),
        "S3Bucket": BUCKET,
        "ClientToken": fresh_token(),
    });
    if let Some(filter) = filter {
        body["FilterSpecification"] = filter;
    }
    body
}

/// The criteria rows: the case, and the `FilterSpecification` the request carries.
fn malformed_criteria() -> Vec<(&'static str, Value)> {
    vec![
        (
            "an expression-attribute-value map key of no characters",
            json!({
                "FilterExpression": "Part = :only",
                "ExpressionAttributeValues": {"": {"S": "only"}, ":only": {"S": "only"}},
            }),
        ),
        (
            "an expression-attribute-name map key of no characters",
            json!({
                "FilterExpression": "#n = :only",
                "ExpressionAttributeNames": {"": "Other"},
                "ExpressionAttributeValues": {":only": {"S": "only"}},
            }),
        ),
        (
            "a filter expression that does not parse",
            json!({"FilterExpression": "Part = = :only"}),
        ),
        (
            "a key condition written with an operator the member has no form for",
            json!({
                "KeyConditionExpression": "Part <> :only",
                "ExpressionAttributeValues": {":only": {"S": "only"}},
            }),
        ),
        (
            "a substitution token no expression references",
            json!({
                "FilterExpression": "Part = :only",
                "ExpressionAttributeValues": {":only": {"S": "only"}, ":spare": {"S": "x"}},
            }),
        ),
    ]
}

#[tokio::test]
async fn the_recovery_precondition_answers_before_the_criteria_are_read() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    table(&router, WITHOUT_RECOVERY).await;
    table(&router, WITH_RECOVERY).await;
    ok(
        &router,
        "UpdateContinuousBackups",
        json!({
            "TableName": WITH_RECOVERY,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;

    for (case, filter) in malformed_criteria() {
        // The table with no point in time to export from: the precondition answers, in the
        // modelled exception's own shape and with its own sentence, whatever the criteria say.
        let (status, answered) = call(
            &router,
            "ExportTableToPointInTime",
            request(WITHOUT_RECOVERY, Some(filter.clone())),
        )
        .await;
        let stated = message(&answered);
        assert_eq!(
            (
                status,
                error_type(&answered).as_str(),
                error_code(&answered).as_str(),
                stated.as_str(),
            ),
            (
                400,
                RECOVERY_UNAVAILABLE_TYPE,
                "PointInTimeRecoveryUnavailableException",
                format!("Point in time recovery is not enabled for table '{WITHOUT_RECOVERY}'")
                    .as_str(),
            ),
            "case {case:?}: a table with no point in time to export from is refused by that \
             precondition, got {status} with {answered}"
        );

        // The same criteria against a table that HAS a point in time to export from: now the
        // criteria answer, as the ValidationException they are.
        let (status, answered) = call(
            &router,
            "ExportTableToPointInTime",
            request(WITH_RECOVERY, Some(filter)),
        )
        .await;
        let stated = message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: with the precondition met the criteria are what refuse the call, \
             got {status} with {answered}"
        );
        assert!(
            !stated.contains("Point in time recovery"),
            "case {case:?}: the criteria's refusal says nothing about recovery, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn well_formed_criteria_against_an_exportable_table_are_served() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    table(&router, WITH_RECOVERY).await;
    ok(
        &router,
        "UpdateContinuousBackups",
        json!({
            "TableName": WITH_RECOVERY,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;

    // The control: criteria every rule above admits, against the exportable table. The export
    // is recorded, so the rows above are about the two refusals rather than about the surface
    // refusing everything that carries criteria.
    let answered = ok(
        &router,
        "ExportTableToPointInTime",
        request(
            WITH_RECOVERY,
            Some(json!({
                "FilterExpression": "Part = :only",
                "ExpressionAttributeValues": {":only": {"S": "only"}},
            })),
        ),
    )
    .await;
    assert_eq!(
        answered["ExportDescription"]["TableArn"],
        json!(state::table_arn(REGION, WITH_RECOVERY)),
        "the served export names the table it was taken from, got {answered}"
    );

    // And the same criteria stay refused against the table whose recovery was never turned on,
    // so the control is about the criteria and not about the bucket or the token.
    table(&router, WITHOUT_RECOVERY).await;
    let (status, answered) = call(
        &router,
        "ExportTableToPointInTime",
        request(
            WITHOUT_RECOVERY,
            Some(json!({
                "FilterExpression": "Part = :only",
                "ExpressionAttributeValues": {":only": {"S": "only"}},
            })),
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "PointInTimeRecoveryUnavailableException"),
        "a table with no point in time to export from is refused by that precondition, got \
         {status} with {answered}"
    );
}
