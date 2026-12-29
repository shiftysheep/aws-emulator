// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the members a served `AccessDecision` carries beside the modelled
//! ones, and for the member it OMITS when nothing contributed.
//!
//! Every call goes over the wire the way an SDK client does — a `restJson1` `POST` of a JSON
//! body through the router that claims `lakeformation`, with Glue mounted beside it over the
//! same engine — so an answer can only be what the handler computed from the shared store and
//! what this service's codec wrote over it.
//!
//! Three rules are pinned here, each over a TABLE of inputs rather than one request:
//!
//! * the `SELECT` details carry one flag per DIMENSION the access is narrowed along —
//!   columns, cells, rows — and one for whether it is narrowed at all, each reporting whether
//!   the modelled member that reports that dimension is there;
//! * every contribution carries the metadata map the served wire carries — what the record
//!   hands over, the reason it contributes, the account that holds it and the kind of policy
//!   — beside `IssuingSource`, which carries the enumerated token for how the record applies;
//! * a decision no record contributed to OMITS `ContributingGrants` rather than answering an
//!   empty list.
//!
//! The rows span what those rules generalise over: which dimension narrows the access, which
//! kind of record narrows it, whether the record narrows anything at all, and whether anything
//! contributes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The one copy of the harness every Lake Formation suite shares.
use crate::glue_catalog::{
    account_catalog, create_table_with_input, emulator_with_catalog, lake_formation as call,
    revoke_default_database_grant, revoke_table_default_grants,
};

/// The enumerated token `AccessContribution$IssuingSource` carries for a permission a grant
/// record hands the principal.
const EXPLICITLY_GRANTED: &str = "EXPLICITLY_GRANTED";

/// The served map one contribution is reported with, and its four keys.
const METADATA_MAP: &str = "MetadataMap";
const CONTRIBUTION: &str = "contribution";
const ISSUING_REASON: &str = "issuingReason";
const ISSUER: &str = "issuer";
const POLICY_TYPE: &str = "policyType";

/// The four served flags of the `SELECT` details, in the order the rows below name them.
const FLAGS: [&str; 4] = [
    "IsColumnFiltering",
    "IsRowFiltering",
    "IsCellFiltering",
    "IsPartialAccess",
];

/// One row's data cells filter: its name, the member naming the columns it admits, and its row
/// filter.
type Filter = (&'static str, Value, Value);

/// One row's expectation: the four flags the `SELECT` details carry (`None` where the decision
/// details nothing), and how many contributions the decision reports with the contribution and
/// reason each of their metadata maps names (`None` where nothing contributed at all).
type Expected = (Option<[bool; 4]>, Option<(usize, &'static str, &'static str)>);

/// One row's grants: the `Resource` each is held on and the permissions it hands over.
type Grants = Vec<(Value, Vec<&'static str>)>;

/// One row of the table below: the case, the filters created on the table, the grants made to
/// the analysed principal, and what the decision must report.
type Row = (&'static str, Vec<Filter>, Grants, Expected);

/// An IAM role ARN in the emulator's account.
fn role(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account_catalog())
}

/// A `DataLakePrincipal` naming `identifier`.
fn principal(identifier: &str) -> Value {
    json!({ "DataLakePrincipalIdentifier": identifier })
}

/// `GrantPermissions`, asserting it was accepted.
async fn grant(
    router: &MultiServiceRouter,
    case: &str,
    grantee: &str,
    resource: &Value,
    permissions: &[&str],
) {
    let body = json!({
        "Principal": principal(grantee),
        "Resource": resource,
        "Permissions": permissions,
    });
    let (status, payload) = call(router, "GrantPermissions", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GrantPermissions 200 for {body:?}, got {status} {payload:?}"
    );
}

/// `AnalyzeAccess`' `AccessDecision`, asserting it answered 200.
async fn analyze(router: &MultiServiceRouter, case: &str, analyzed: &str, resource: &Value) -> Value {
    let body = json!({ "Principal": principal(analyzed), "Resource": resource });
    let (status, payload) = call(router, "AnalyzeAccess", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AnalyzeAccess 200, got {status} {payload:?}"
    );
    payload
        .get("AccessDecision")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an AccessDecision, got {payload:?}"))
}

/// The emulator for one row: the `sales` database with an `orders` table carrying three
/// columns, every grant its creation made revoked, and `filters` created on it.
async fn seeded(case: &str, filters: &[Filter]) -> MultiServiceRouter {
    let router = emulator_with_catalog(&[("sales", &[])]).await;
    let table_input = json!({
        "Name": "orders",
        "StorageDescriptor": { "Columns": [
            { "Name": "order_id", "Type": "string" },
            { "Name": "customer", "Type": "string" },
            { "Name": "ssn", "Type": "string" },
        ] },
    });
    create_table_with_input(&router, "sales", &table_input).await;
    revoke_table_default_grants(&router, "sales", "orders").await;
    revoke_default_database_grant(&router, "sales").await;

    for (name, columns, row_filter) in filters {
        let mut table_data = json!({
            "TableCatalogId": account_catalog(),
            "DatabaseName": "sales",
            "TableName": "orders",
            "Name": name,
            "RowFilter": row_filter,
        });
        if let Some(members) = columns.as_object() {
            for (member, value) in members {
                table_data[member] = value.clone();
            }
        }
        let (status, payload) = call(
            &router,
            "CreateDataCellsFilter",
            &json!({ "TableData": table_data }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateDataCellsFilter 200 for {table_data:?}, got {status} \
             {payload:?}"
        );
    }
    router
}

/// A grant on one of this table's data cells filters, by the filter's name.
fn on_filter(name: &str) -> Value {
    json!({
        "DataCellsFilter": {
            "TableCatalogId": account_catalog(),
            "DatabaseName": "sales",
            "TableName": "orders",
            "Name": name,
        },
    })
}

/// The rows of the table below: the case, the filters created on the table, the grants made to
/// the analysed principal, and what the decision must report.
fn rows() -> Vec<Row> {
    let on_orders = json!({ "Table": { "DatabaseName": "sales", "Name": "orders" } });
    vec![
        (
            "a column list narrows the columns and nothing else",
            Vec::new(),
            vec![(
                json!({
                    "TableWithColumns": {
                        "DatabaseName": "sales",
                        "Name": "orders",
                        "ColumnNames": ["order_id", "customer"],
                    },
                }),
                vec!["SELECT"],
            )],
            (
                Some([true, false, false, true]),
                Some((
                    1,
                    "ALLOW_PARTIALLY",
                    "Explicitly Granted : Partial column grant on a table",
                )),
            ),
        ),
        (
            "an exclusion narrows the columns too",
            Vec::new(),
            vec![(
                json!({
                    "TableWithColumns": {
                        "DatabaseName": "sales",
                        "Name": "orders",
                        "ColumnWildcard": { "ExcludedColumnNames": ["ssn"] },
                    },
                }),
                vec!["SELECT"],
            )],
            (
                Some([true, false, false, true]),
                Some((
                    1,
                    "ALLOW_PARTIALLY",
                    "Explicitly Granted : Partial column grant on a table",
                )),
            ),
        ),
        (
            "a data cells filter narrows the rows as well as the columns",
            vec![(
                "east",
                json!({ "ColumnNames": ["order_id"] }),
                json!({ "FilterExpression": "customer = 'east'" }),
            )],
            vec![(on_filter("east"), vec!["SELECT"])],
            (
                Some([true, true, false, true]),
                Some((
                    1,
                    "ALLOW_PARTIALLY",
                    "Explicitly Granted : Partial cell grant on a table",
                )),
            ),
        ),
        (
            "two filters whose predicates differ narrow the cells",
            vec![
                (
                    "east",
                    json!({ "ColumnNames": ["order_id"] }),
                    json!({ "FilterExpression": "customer = 'east'" }),
                ),
                (
                    "west",
                    json!({ "ColumnNames": ["customer"] }),
                    json!({ "FilterExpression": "customer = 'west'" }),
                ),
            ],
            vec![
                (on_filter("east"), vec!["SELECT"]),
                (on_filter("west"), vec!["SELECT"]),
            ],
            (
                Some([true, false, true, true]),
                Some((
                    2,
                    "ALLOW_PARTIALLY",
                    "Explicitly Granted : Partial cell grant on a table",
                )),
            ),
        ),
        (
            // A grant on the table itself narrows nothing, so the decision details no
            // `SELECT` access at all and the record hands over the whole table.
            "a grant on the table itself narrows nothing",
            Vec::new(),
            vec![(on_orders.clone(), vec!["SELECT"])],
            (
                None,
                Some((1, "ALLOW", "Explicitly Granted : Full grant on a table")),
            ),
        ),
        (
            // A grant that carries no SELECT still contributes what it hands over.
            "a grant that carries no SELECT",
            Vec::new(),
            vec![(on_orders, vec!["DESCRIBE"])],
            (
                None,
                Some((1, "ALLOW", "Explicitly Granted : Full grant on a table")),
            ),
        ),
        (
            "nothing contributes at all",
            Vec::new(),
            Vec::new(),
            (None, None),
        ),
    ]
}

#[tokio::test]
async fn a_decision_carries_the_members_the_served_wire_carries() {
    let analyst = role("analyst");
    let on_orders = json!({ "Table": { "DatabaseName": "sales", "Name": "orders" } });

    for (case, filters, grants, (flags, metadata)) in rows() {
        let router = seeded(case, &filters).await;
        for (resource, permissions) in &grants {
            grant(&router, case, &analyst, resource, permissions).await;
        }

        let decision = analyze(&router, case, &analyst, &on_orders).await;

        // The `SELECT` details: present with every flag where a record narrows the access,
        // absent where none does.
        match flags {
            Some(expected) => {
                let details = decision.get("SelectActionDetails").unwrap_or_else(|| {
                    panic!("case {case:?}: expected SelectActionDetails, got {decision}")
                });
                for (flag, expected) in FLAGS.iter().zip(expected) {
                    assert_eq!(
                        details.get(*flag).and_then(Value::as_bool),
                        Some(expected),
                        "case {case:?}: expected {flag} {expected}, got {details}"
                    );
                }
            }
            None => assert!(
                decision.get("SelectActionDetails").is_none(),
                "case {case:?}: expected no SelectActionDetails, got {decision}"
            ),
        }

        // The contributions: one metadata map per contribution where something contributed,
        // and NO member at all where nothing did.
        match metadata {
            Some((contributions_expected, contribution, reason)) => {
                let contributions = decision
                    .get("ContributingGrants")
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected ContributingGrants, got {decision}")
                    });
                assert_eq!(
                    contributions.len(),
                    contributions_expected,
                    "case {case:?}: expected {contributions_expected} contribution(s), got \
                     {decision}"
                );
                for entry in contributions {
                    assert_eq!(
                        entry.get("IssuingSource").and_then(Value::as_str),
                        Some(EXPLICITLY_GRANTED),
                        "case {case:?}: expected the issuing-source token, got {entry}"
                    );
                    let map = entry.get(METADATA_MAP).unwrap_or_else(|| {
                        panic!("case {case:?}: expected a MetadataMap, got {entry}")
                    });
                    for (key, expected) in [
                        (CONTRIBUTION, contribution),
                        (ISSUING_REASON, reason),
                        (ISSUER, account_catalog().as_str()),
                        (POLICY_TYPE, "Allow"),
                    ] {
                        assert_eq!(
                            map.get(key).and_then(Value::as_str),
                            Some(expected),
                            "case {case:?}: expected {key} {expected:?}, got {map}"
                        );
                    }
                }
            }
            None => {
                assert!(
                    decision.get("ContributingGrants").is_none(),
                    "case {case:?}: expected ContributingGrants to be omitted, got {decision}"
                );
                // The member a decision with no contribution DOES carry, so the omission
                // above is this one member's and not the whole decision's.
                assert_eq!(
                    decision.get("ContributingRLSPolicies"),
                    Some(&json!([])),
                    "case {case:?}: expected the RLS policies reported, got {decision}"
                );
            }
        }
    }
}
