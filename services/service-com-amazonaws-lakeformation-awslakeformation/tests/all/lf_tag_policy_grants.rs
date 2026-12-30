// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the two things Lake Formation resolves about the RESOURCE a
//! permission request names, both over the wire (`restJson1` `POST` through the router that
//! claims `lakeformation`), so every answer is what the handler computed from the shared store.
//!
//! RULES:
//!
//! * A resource sits in a Data Catalog, and a Data Catalog is identified by the ACCOUNT that
//!   holds it ("The identifier for the Data Catalog. By default, the account ID." —
//!   `smithy_query(query="shape",shape="CatalogIdString")`), so a `Resource` whose catalog
//!   identifier is not written as an account id names no catalog: it is invalid input
//!   ([`NOT_AN_ACCOUNT_ID`]), whatever `CatalogIdString`'s `@length`/`@pattern` admit — and the
//!   SIZE the service holds an identifier to is weighed first, so a value past that limit draws
//!   the sentence naming it instead.
//! * A permission on an LF-Tag policy is a permission on the LF-TAG EXPRESSION that policy
//!   carries ("A list of LF-tag conditions that apply to the resource's LF-tag policy" —
//!   `smithy_query(query="shape",shape="LFTagPolicyResource")`), so the grant has a resource
//!   only where the Data Catalog holds every LF-Tag the expression names — a key no tag is held
//!   under, and a value a tag does not take, each name one that is not there — and a grant
//!   naming one is refused with `AccessDeniedException` and the service's one sentence for a
//!   resource that is not there or not the caller's to grant on ([`NOT_GRANTABLE`]), recording
//!   nothing.
//!
//! Both paths are driven for every row: `GrantPermissions`, which answers the modelled error
//! itself, and one `BatchGrantPermissions` entry, which answers 200 and reports that entry in
//! `Failures` under the same error class and sentence.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::glue_catalog::{
    account_catalog, batch_failures, create_lf_tag, emulator_with_catalog, error_code,
    lake_formation_response, list_permissions,
};

/// The modelled error a refusal about what the request SAYS is answered with, and the one about
/// the resource and the caller's standing on it.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// What a resource whose Data Catalog identifier is not an account id is refused with: wholly
/// fixed text, spelled out here rather than read back out of the crate, as this crate's other
/// refusal suites spell theirs.
const NOT_AN_ACCOUNT_ID: &str = "CatalogId of the resource must a valid AWS account id.";

/// What a grant on an LF-Tag policy the Data Catalog cannot resolve is refused with: fixed text
/// too, naming neither the tag nor the policy.
const NOT_GRANTABLE: &str =
    "Resource does not exist or requester is not authorized to access requested permissions.";

/// The sentence a catalog identifier past the SIZE the service admits draws, which is the one a
/// value past that limit must keep drawing: the size is weighed before the account-id reading.
const OVER_THE_SIZE_LIMIT: &str = "CatalogId cannot exceed the size limit of 255 bytes";

/// The LF-tag this suite's Data Catalog holds, and the values it may take.
const HELD_TAG: &str = "env";
const HELD_VALUES: [&str; 2] = ["dev", "prod"];

/// An LF-tag key the Data Catalog is never seeded with.
const ABSENT_TAG: &str = "team";

/// An emulator whose Data Catalog holds the `sales` database and the one LF-tag above.
async fn seeded() -> MultiServiceRouter {
    let router = emulator_with_catalog(&[("sales", &["orders"])]).await;
    create_lf_tag(&router, HELD_TAG, &HELD_VALUES).await;
    router
}

/// The `Resource` of a grant on the LF-Tag policy of `catalog_id` whose expression names
/// `expression`, one condition per entry.
fn lf_tag_policy(catalog_id: Option<&str>, expression: &[Condition]) -> Value {
    let conditions: Vec<Value> = expression
        .iter()
        .map(|(key, values)| json!({ "TagKey": key, "TagValues": values }))
        .collect();
    let mut policy = json!({ "ResourceType": "DATABASE", "Expression": conditions });
    if let Some(catalog_id) = catalog_id {
        policy["CatalogId"] = json!(catalog_id);
    }
    json!({ "LFTagPolicy": policy })
}

/// The grantee a row names: an IAM role of this account, named after the row so each row's
/// listing reads back only its own record.
fn grantee(row: &str) -> String {
    format!("arn:aws:iam::{}:role/{row}", account_catalog())
}

/// One batch entry as a request writes it.
fn entry(id: &str, principal: &str, resource: &Value) -> Value {
    json!({
        "Id": id,
        "Principal": { "DataLakePrincipalIdentifier": principal },
        "Resource": resource,
        "Permissions": ["DESCRIBE"],
    })
}

/// What a row expects: the error class and sentence the refusal carries, or `None` for a row
/// the service records.
type Expected = Option<(&'static str, String)>;

/// One LF-Tag condition of a policy's expression: the tag key, and the values it names.
type Condition = (&'static str, &'static [&'static str]);

/// One row of the expression table: the case, the conditions the policy's expression names, and
/// what the row expects.
type ExpressionCase = (&'static str, Vec<Condition>, Expected);

/// One row of the catalog-identifier table: the case, the identifier the resource states (`None`
/// for a resource that states none), and what the row expects.
type CatalogIdCase = (&'static str, Option<String>, Expected);

/// Drives one row through BOTH grant paths and asserts each answered what the row expects:
/// `GrantPermissions` with the modelled error (or 200), and a one-entry
/// `BatchGrantPermissions` with the same class and sentence inside `Failures` (or none).
///
/// Answers how many records the grantee holds afterwards, so the caller can assert that a
/// refused row recorded nothing and an accepted one was really written.
async fn both_paths(
    router: &MultiServiceRouter,
    case: &str,
    principal: &str,
    resource: &Value,
    expected: &Expected,
) -> usize {
    let body = json!({
        "Principal": { "DataLakePrincipalIdentifier": principal },
        "Resource": resource,
        "Permissions": ["DESCRIBE"],
    });
    let (status, error_type, payload) =
        lake_formation_response(router, "GrantPermissions", &body).await;
    match expected {
        None => assert_eq!(
            status, 200,
            "case {case:?}: expected GrantPermissions to record the grant, got {status} \
             {payload:?}"
        ),
        Some((class, message)) => {
            let expected_status = if *class == ACCESS_DENIED_EXCEPTION {
                403
            } else {
                400
            };
            assert_eq!(
                (status, error_type.as_str(), error_code(&payload).as_str()),
                (expected_status, *class, *class),
                "case {case:?}: expected GrantPermissions to answer {expected_status} {class}, \
                 got {status} {payload:?}"
            );
            assert_eq!(
                payload.get("Message").and_then(Value::as_str),
                Some(message.as_str()),
                "case {case:?}: expected the service's own wording, got {payload:?}"
            );
        }
    }

    let reported = batch_failures(
        router,
        case,
        "BatchGrantPermissions",
        &[entry(case, principal, resource)],
    )
    .await;
    let expected_failures: Vec<(String, String, String)> = expected
        .iter()
        .map(|(class, message)| (case.to_string(), (*class).to_string(), message.clone()))
        .collect();
    assert_eq!(
        reported, expected_failures,
        "case {case:?}: expected the batch entry to be reported exactly as the single call \
         answered it"
    );

    list_permissions(
        router,
        case,
        &json!({ "Principal": { "DataLakePrincipalIdentifier": principal } }),
    )
    .await
    .len()
}

#[tokio::test]
async fn a_grant_on_an_lf_tag_policy_needs_the_data_catalog_to_hold_its_lf_tags() {
    // The rows differ along how the expression stands to the LF-Tags the catalog holds: a key
    // and a value it holds, every value the tag takes, a key it holds no tag under, a value the
    // tag does not take, and one condition of two that names a tag that is not there.
    let denied = Some((ACCESS_DENIED_EXCEPTION, NOT_GRANTABLE.to_string()));
    let cases: Vec<ExpressionCase> = vec![
        ("a-key-and-value-held", vec![(HELD_TAG, &["prod"] as &[&str])], None),
        (
            "every-value-the-tag-takes",
            vec![(HELD_TAG, &HELD_VALUES as &[&str])],
            None,
        ),
        (
            "a-key-no-tag-is-held-under",
            vec![(ABSENT_TAG, &["eng"])],
            denied.clone(),
        ),
        (
            "a-value-the-tag-does-not-take",
            vec![(HELD_TAG, &["staging"])],
            denied.clone(),
        ),
        (
            "one-condition-of-two-not-held",
            vec![(HELD_TAG, &["prod"]), (ABSENT_TAG, &["eng"])],
            denied.clone(),
        ),
    ];

    let router = seeded().await;
    for (case, expression, expected) in &cases {
        let principal = grantee(case);
        let resource = lf_tag_policy(None, expression);
        let held = both_paths(&router, case, &principal, &resource, expected).await;
        // A row the service records holds exactly the one record both paths wrote (the second
        // grant is the same grant, so it updates that record rather than adding another); a
        // refused row holds none.
        let expected_records = usize::from(expected.is_none());
        assert_eq!(
            held, expected_records,
            "case {case:?}: expected {expected_records} record(s) held after both paths, got \
             {held}"
        );
    }
}

#[tokio::test]
async fn a_resource_catalog_identifier_has_to_name_an_account() {
    // The rows differ along what the identifier is: the caller's own account, another account's
    // twelve digits, a catalog name, a name written under an account that fills the size limit
    // exactly, counts of digits either side of twelve, twelve characters that are not all
    // digits, and a value past the size limit — which keeps drawing the size sentence, because
    // the size is weighed first.
    let account = account_catalog();
    // The room a request-supplied identifier has beside the account that holds the catalog and
    // the separator it is written under, so the "at the limit" row is exactly 255 bytes.
    let room = 255 - (account.len() + 1);
    let refused = Some((INVALID_INPUT_EXCEPTION, NOT_AN_ACCOUNT_ID.to_string()));
    let cases: Vec<CatalogIdCase> = vec![
        ("the-callers-own-account", Some(account.clone()), None),
        (
            "another-accounts-twelve-digits",
            Some("210987654321".to_string()),
            None,
        ),
        ("no-identifier-at-all", None, None),
        (
            "a-catalog-name",
            Some("analytics".to_string()),
            refused.clone(),
        ),
        (
            "a-catalog-name-under-an-account-at-the-limit",
            Some(format!("{account}:{}", "c".repeat(room))),
            refused.clone(),
        ),
        (
            "eleven-digits",
            Some("12345678901".to_string()),
            refused.clone(),
        ),
        (
            "thirteen-digits",
            Some("1234567890123".to_string()),
            refused.clone(),
        ),
        (
            "twelve-characters-not-all-digits",
            Some("12345678901a".to_string()),
            refused.clone(),
        ),
        (
            "one-byte-past-the-size-limit",
            Some("c".repeat(room + 1)),
            Some((INVALID_INPUT_EXCEPTION, OVER_THE_SIZE_LIMIT.to_string())),
        ),
    ];

    let router = seeded().await;
    for (case, catalog_id, expected) in &cases {
        let principal = grantee(case);
        // An LF-Tag policy on an expression the account's catalog DOES hold, so the only thing
        // a row can be refused for is the identifier it names. A row naming another account's
        // catalog is served because nothing is known about the LF-Tags that catalog holds.
        let resource = lf_tag_policy(catalog_id.as_deref(), &[(HELD_TAG, &["prod"])]);
        let held = both_paths(&router, case, &principal, &resource, expected).await;
        let expected_records = usize::from(expected.is_none());
        assert_eq!(
            held, expected_records,
            "case {case:?}: expected {expected_records} record(s) held after both paths, got \
             {held}"
        );
    }
}

#[tokio::test]
async fn every_member_of_a_resource_that_names_a_catalog_is_held_to_the_account_rule() {
    // One row per member of `Resource` that targets `CatalogIdString`
    // (`smithy_query(query="shape",shape="Resource")` and the shapes it targets): each kind's
    // own `CatalogId`, a data cells filter's `TableCatalogId` and a catalog resource's `Id`.
    // Every row names the same value that is no account id, so every row draws the same
    // sentence whichever member carried it.
    let named = "analytics";
    let cases: Vec<(&str, Value)> = vec![
        (
            "a-database",
            json!({ "Database": { "CatalogId": named, "Name": "sales" } }),
        ),
        (
            "a-table",
            json!({
                "Table": { "CatalogId": named, "DatabaseName": "sales", "Name": "orders" }
            }),
        ),
        (
            "a-table-with-columns",
            json!({
                "TableWithColumns": {
                    "CatalogId": named,
                    "DatabaseName": "sales",
                    "Name": "orders",
                    "ColumnNames": ["amount"],
                }
            }),
        ),
        (
            "a-data-location",
            json!({
                "DataLocation": { "CatalogId": named, "ResourceArn": "arn:aws:s3:::lake/raw" }
            }),
        ),
        (
            "a-data-cells-filter",
            json!({
                "DataCellsFilter": {
                    "TableCatalogId": named,
                    "DatabaseName": "sales",
                    "TableName": "orders",
                    "Name": "eu-rows",
                }
            }),
        ),
        ("the-catalog-itself", json!({ "Catalog": { "Id": named } })),
        (
            "an-lf-tag",
            json!({ "LFTag": { "CatalogId": named, "TagKey": HELD_TAG, "TagValues": ["prod"] } }),
        ),
        (
            "an-lf-tag-policy",
            lf_tag_policy(Some(named), &[(HELD_TAG, &["prod"])]),
        ),
    ];

    let router = seeded().await;
    let expected: Expected = Some((INVALID_INPUT_EXCEPTION, NOT_AN_ACCOUNT_ID.to_string()));
    for (case, resource) in &cases {
        let principal = grantee(case);
        let held = both_paths(&router, case, &principal, resource, &expected).await;
        assert_eq!(
            held, 0,
            "case {case:?}: a refused grant records nothing, got {held} record(s)"
        );
    }
}

#[tokio::test]
async fn a_batch_reports_each_entry_it_could_not_grant_and_applies_the_rest() {
    // The shape a client sends: one batch whose entries differ along what each is refused for —
    // nothing, an identifier past the size limit, an identifier at that limit that is no account
    // id, and an LF-Tag policy of the caller's own catalog naming a tag the catalog does not
    // hold. The failures are reported in request-entry order and the entry that carries none is
    // applied.
    let router = seeded().await;
    let account = account_catalog();
    let room = 255 - (account.len() + 1);
    let principal = grantee("batch");
    let rows: Vec<(&str, Value, Expected)> = vec![
        (
            "applied",
            lf_tag_policy(Some(&account), &[(HELD_TAG, &["prod"])]),
            None,
        ),
        (
            "past-the-size-limit",
            lf_tag_policy(Some(&"c".repeat(room + 1)), &[(HELD_TAG, &["prod"])]),
            Some((INVALID_INPUT_EXCEPTION, OVER_THE_SIZE_LIMIT.to_string())),
        ),
        (
            "at-the-size-limit",
            lf_tag_policy(
                Some(&format!("{account}:{}", "c".repeat(room))),
                &[(HELD_TAG, &["prod"])],
            ),
            Some((INVALID_INPUT_EXCEPTION, NOT_AN_ACCOUNT_ID.to_string())),
        ),
        (
            "own-catalog-tag-not-held",
            lf_tag_policy(Some(&account), &[(ABSENT_TAG, &["eng"])]),
            Some((ACCESS_DENIED_EXCEPTION, NOT_GRANTABLE.to_string())),
        ),
    ];

    let entries: Vec<Value> = rows
        .iter()
        .map(|(id, resource, _)| entry(id, &principal, resource))
        .collect();
    let reported = batch_failures(
        &router,
        "one batch of four entries",
        "BatchGrantPermissions",
        &entries,
    )
    .await;
    let expected: Vec<(String, String, String)> = rows
        .iter()
        .filter_map(|(id, _, expected)| {
            expected
                .as_ref()
                .map(|(class, message)| ((*id).to_string(), (*class).to_string(), message.clone()))
        })
        .collect();
    assert_eq!(
        reported, expected,
        "expected one failure per entry the batch could not grant, in request-entry order"
    );

    // The entry that carried nothing wrong is the only one the batch acted on, and the record
    // it wrote is the policy it named.
    let listed = list_permissions(
        &router,
        "the batch's own records",
        &json!({ "Principal": { "DataLakePrincipalIdentifier": principal } }),
    )
    .await;
    let policies: Vec<Value> = listed
        .iter()
        .filter_map(|record| record.get("Resource").cloned())
        .collect();
    assert_eq!(
        policies,
        vec![lf_tag_policy(Some(&account), &[(HELD_TAG, &["prod"])])],
        "expected only the applied entry's LF-Tag policy to be held, got {listed:?}"
    );
}
