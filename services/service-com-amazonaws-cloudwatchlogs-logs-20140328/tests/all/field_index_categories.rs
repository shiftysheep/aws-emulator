// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CATEGORIES `DescribeFieldIndexes` reports a field index under.
//!
//! The rule under test: a read of a log group's field indexes reports one entry per field
//! index in each category the request asks for, and the categories a request naming none asks
//! for are "the DEFAULT, CUSTOM, and INACTIVE index categories" — the fields CloudWatch Logs
//! "indexes by default", the fields "you added manually to the field index policy", and the
//! fields it "indexed before but does not index now", which is what a field dropped from the
//! field index policy in effect becomes. The fields indexed BY DEFAULT are generated fields of
//! every log event rather than indexes of a log group, and RECORDED: the answer carries no
//! entry for one, so that category reports nothing however a request asks for it. An index in
//! no policy carries no `logGroupIdentifier`, because that member is where "if this field index
//! appears in an index policy that applies only to a single log group, the ARN of that log
//! group is displayed".
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response that is not computed from the shared store cannot pass.
//!
//! The tables span what the rule generalises over: which categories one request names, at
//! which level the policy that stopped naming a field was stored, and how it stopped naming it
//! (a put that drops the field, a delete of the whole policy, a put that names it again). The
//! entries a policy's own fields are reported as — their types, their identifiers and their
//! scan times — are `tests/all/field_indexes.rs`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::MAX_INACTIVE_FIELD_INDEXES;

use crate::account_policies::{delete_body, field_index_document, put_body};
use crate::harness::Logs;

/// How many fields each put of the ceiling case below names, which is what one document may
/// name at most (`PutIndexPolicy`: "As many as 20 fields can be included in the policy").
const FIELDS_PER_PUT: usize = 20;

/// The operation every case reads through.
const OP: &str = "DescribeFieldIndexes";

/// The account-level policy type that indexes fields, from the model's `PolicyType` enum.
/// Source: `smithy_query(query="shape", shape="PolicyType")`.
const FIELD_INDEX_POLICY: &str = "FIELD_INDEX_POLICY";

/// The four categories the model's `IndexCategory` enum declares. Source:
/// `smithy_query(query="shape", shape="IndexCategory")`.
const DEFAULT: &str = "DEFAULT";
const CUSTOM: &str = "CUSTOM";
const AUTO: &str = "AUTO";
const INACTIVE: &str = "INACTIVE";

/// Two of the fields CloudWatch Logs indexes by default, which no entry reports.
/// Source: `FieldIndex$indexCategory` — "DEFAULT: Fields that CloudWatch Logs indexes by
/// default. Examples include `@logStream` and `@data_format`"
/// (`smithy_query(query="shape", shape="FieldIndex")`).
const DEFAULT_EXAMPLES: [&str; 2] = ["@logStream", "@data_format"];

/// What one read reports: the category each reported field index is in, by field name.
async fn categories(logs: &Logs, group: &str, asked: Option<&[&str]>) -> BTreeMap<String, String> {
    let mut body = json!({"logGroupIdentifiers": [group]});
    if let Some(asked) = asked {
        body["indexCategories"] = json!(asked);
    }
    let page = logs.ok(OP, &body).await;
    let indexes = page["fieldIndexes"]
        .as_array()
        .unwrap_or_else(|| panic!("{OP} must return fieldIndexes, got {page}"))
        .clone();
    indexes
        .iter()
        .map(|index| {
            let name = index["fieldIndexName"]
                .as_str()
                .unwrap_or_else(|| panic!("a field index carries a fieldIndexName, got {index}"))
                .to_string();
            let category = index["indexCategory"]
                .as_str()
                .unwrap_or_else(|| panic!("a field index carries an indexCategory, got {index}"))
                .to_string();
            (name, category)
        })
        .collect()
}

/// The field names one read reports in `category`.
async fn named_in(
    logs: &Logs,
    group: &str,
    asked: Option<&[&str]>,
    category: &str,
) -> Vec<String> {
    let mut names: Vec<String> = categories(logs, group, asked)
        .await
        .into_iter()
        .filter(|(_, reported)| reported == category)
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names
}

/// One log group with a log-group level field index policy naming `fields`.
async fn group_indexing(logs: &Logs, group: &str, fields: &[&str]) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    put_group_policy(logs, group, fields).await;
}

/// Store a log-group level field index policy naming `fields`.
async fn put_group_policy(logs: &Logs, group: &str, fields: &[&str]) {
    logs.ok(
        "PutIndexPolicy",
        &json!({
            "logGroupIdentifier": group,
            "policyDocument": field_index_document(fields),
        }),
    )
    .await;
}

/// One row of the category table: the case, the `indexCategories` the request names, and the
/// categories its answer may carry.
type CategoryRow = (&'static str, Option<Vec<&'static str>>, Vec<&'static str>);

/// How the field index policy in effect stops naming a field.
#[derive(Debug)]
enum Change {
    /// A put that names these fields instead.
    PutNaming(&'static [&'static str]),
    /// A delete of the group's own policy.
    Delete,
}

/// One row of the retirement table: the case, the fields the first policy names, the change
/// made to it, the fields reported `INACTIVE` afterwards and the ones reported `CUSTOM`.
type DropRow = (
    &'static str,
    Vec<&'static str>,
    Change,
    Vec<&'static str>,
    Vec<&'static str>,
);

/// A request naming no `indexCategories` reports the union of the three default categories,
/// and a request naming categories reports exactly those — while the `AUTO` category this store
/// observes no index in and the `DEFAULT` one, whose fields are generated rather than indexed
/// for a group, carry no entry at all.
#[tokio::test]
async fn the_categories_reported_are_the_ones_the_request_asks_for() {
    const GROUP: &str = "/aws/field-index-categories/asked";

    let logs = Logs::new();
    group_indexing(&logs, GROUP, &["keptField", "droppedField"]).await;
    // A field the policy stops naming is one the group "indexed before but does not index
    // now".
    put_group_policy(&logs, GROUP, &["keptField"]).await;

    // Each row: the case, the `indexCategories` the request names, and the categories its
    // answer carries an entry in. The default — "By default, the response includes the DEFAULT,
    // CUSTOM, and INACTIVE index categories" — is the three, and so is an empty list, which
    // narrows to nothing; of those three only two ever carry an entry.
    let rows: Vec<CategoryRow> = vec![
        ("no-categories", None, vec![CUSTOM, INACTIVE]),
        ("empty-list", Some(vec![]), vec![CUSTOM, INACTIVE]),
        ("custom-alone", Some(vec![CUSTOM]), vec![CUSTOM]),
        ("default-alone", Some(vec![DEFAULT]), vec![]),
        ("inactive-alone", Some(vec![INACTIVE]), vec![INACTIVE]),
        ("auto-alone", Some(vec![AUTO]), vec![]),
        (
            "default-and-inactive",
            Some(vec![DEFAULT, INACTIVE]),
            vec![INACTIVE],
        ),
        (
            "every-category",
            Some(vec![DEFAULT, CUSTOM, AUTO, INACTIVE]),
            vec![CUSTOM, INACTIVE],
        ),
    ];

    for (case, asked, admitted) in rows {
        let reported = categories(&logs, GROUP, asked.as_deref()).await;
        for (name, category) in &reported {
            assert!(
                admitted.contains(&category.as_str()),
                "case {case}: expected only {admitted:?}, got {name} as {category}"
            );
        }
        for category in &admitted {
            assert!(
                reported.values().any(|reported| reported == category),
                "case {case}: expected an entry in {category}, got {reported:?}"
            );
        }
        // Every category these rows ask for names the field the rule puts in it.
        if admitted.contains(&CUSTOM) {
            assert_eq!(
                reported.get("keptField").map(String::as_str),
                Some(CUSTOM),
                "case {case}: a field the policy names is a {CUSTOM} index, got {reported:?}"
            );
        }
        if admitted.contains(&INACTIVE) {
            assert_eq!(
                reported.get("droppedField").map(String::as_str),
                Some(INACTIVE),
                "case {case}: a field the policy dropped is an {INACTIVE} index, got {reported:?}"
            );
        }
        // A field indexed by default is reported by no entry, whichever categories are asked
        // for — it is a generated field of every log event and not an index of this group.
        for name in DEFAULT_EXAMPLES {
            assert!(
                !reported.contains_key(name),
                "case {case}: {name} is indexed by default and is reported by no entry, \
                 got {reported:?}"
            );
        }
    }
}

/// However the field index policy in effect stops naming a field, that field is reported
/// `INACTIVE` afterwards — and a policy that names it again makes it a `CUSTOM` index once
/// more.
#[tokio::test]
async fn a_field_the_policy_stops_naming_is_reported_inactive() {
    // Each row: the case, the fields the first policy names, the change made to it, the
    // fields that must be reported `INACTIVE` afterwards, and the ones that must be `CUSTOM`.
    let rows: Vec<DropRow> = vec![
        (
            "one-of-two-dropped",
            vec!["alpha", "beta"],
            Change::PutNaming(&["alpha"]),
            vec!["beta"],
            vec!["alpha"],
        ),
        (
            "every-field-replaced",
            vec!["alpha", "beta"],
            Change::PutNaming(&["gamma"]),
            vec!["alpha", "beta"],
            vec!["gamma"],
        ),
        (
            "dropped-then-named-again",
            vec!["alpha", "beta"],
            Change::PutNaming(&["alpha", "beta"]),
            vec![],
            vec!["alpha", "beta"],
        ),
        (
            "the-whole-policy-deleted",
            vec!["alpha", "beta", "gamma"],
            Change::Delete,
            vec!["alpha", "beta", "gamma"],
            vec![],
        ),
    ];

    for (case, first, change, inactive, custom) in rows {
        // One group per row, so what it reports is attributable to that row alone.
        let group = format!("/aws/field-index-categories/{case}");
        let logs = Logs::new();
        group_indexing(&logs, &group, &first).await;
        match change {
            Change::PutNaming(fields) => put_group_policy(&logs, &group, fields).await,
            Change::Delete => {
                logs.ok("DeleteIndexPolicy", &json!({"logGroupIdentifier": group}))
                    .await;
            }
        }

        let reported_inactive = named_in(&logs, &group, Some(&[INACTIVE]), INACTIVE).await;
        assert_eq!(
            reported_inactive, inactive,
            "case {case}: expected {inactive:?} reported as {INACTIVE}, got {reported_inactive:?}"
        );
        let reported_custom = named_in(&logs, &group, Some(&[CUSTOM]), CUSTOM).await;
        assert_eq!(
            reported_custom, custom,
            "case {case}: expected {custom:?} reported as {CUSTOM}, got {reported_custom:?}"
        );

        // The same entries are in the answer a request naming no category gets, which reports
        // the union of the three.
        let union = categories(&logs, &group, None).await;
        for field in &inactive {
            assert_eq!(
                union.get(*field).map(String::as_str),
                Some(INACTIVE),
                "case {case}: the default categories include {INACTIVE}, got {union:?}"
            );
        }
        for field in &custom {
            assert_eq!(
                union.get(*field).map(String::as_str),
                Some(CUSTOM),
                "case {case}: the default categories include {CUSTOM}, got {union:?}"
            );
        }
    }
}

/// An ACCOUNT-level field index policy is a field index policy too: a field it stops naming is
/// reported `INACTIVE` for the log groups it applied to, and a group it never selected reports
/// nothing of it.
#[tokio::test]
async fn a_field_an_account_level_policy_stops_naming_is_reported_inactive() {
    const SELECTED: &str = "/aws/field-index-categories/selected";
    const OTHER: &str = "/other/field-index-categories/unselected";
    const POLICY: &str = "account-field-indexes";

    let logs = Logs::new();
    for group in [SELECTED, OTHER] {
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
    }
    let criteria = "LogGroupNamePrefix IN [\"/aws/field-index-categories/\"]";
    let put = async |fields: &[&str]| {
        logs.ok(
            "PutAccountPolicy",
            &put_body(
                POLICY,
                FIELD_INDEX_POLICY,
                &field_index_document(fields),
                Some(criteria),
            ),
        )
        .await
    };
    put(&["accountKept", "accountDropped"]).await;
    put(&["accountKept"]).await;

    let selected = categories(&logs, SELECTED, None).await;
    assert_eq!(
        selected.get("accountDropped").map(String::as_str),
        Some(INACTIVE),
        "case dropped-from-account-policy: expected {INACTIVE}, got {selected:?}"
    );
    assert_eq!(
        selected.get("accountKept").map(String::as_str),
        Some(CUSTOM),
        "case kept-by-account-policy: expected {CUSTOM}, got {selected:?}"
    );
    let other = categories(&logs, OTHER, None).await;
    assert!(
        !other.contains_key("accountDropped") && !other.contains_key("accountKept"),
        "case unselected-group: the criteria never selected it, got {other:?}"
    );

    // Deleting the policy retires every field it still named, for the groups it applied to.
    logs.ok(
        "DeleteAccountPolicy",
        &delete_body(POLICY, FIELD_INDEX_POLICY),
    )
    .await;
    let after_delete = named_in(&logs, SELECTED, Some(&[INACTIVE]), INACTIVE).await;
    assert_eq!(
        after_delete,
        vec!["accountDropped".to_string(), "accountKept".to_string()],
        "case account-policy-deleted: every field it named is {INACTIVE}, got {after_delete:?}"
    );
}

/// An index in no index policy — a field a policy stopped naming — carries no
/// `logGroupIdentifier`, while a field indexed BY DEFAULT is reported by no entry at all,
/// whether or not the group holds a policy.
#[tokio::test]
async fn an_index_in_no_policy_names_no_log_group() {
    const PLAIN: &str = "/aws/field-index-categories/plain";
    const WITH_POLICY: &str = "/aws/field-index-categories/with-policy";

    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": PLAIN}))
        .await;
    group_indexing(&logs, WITH_POLICY, &["onlyField"]).await;
    put_group_policy(&logs, WITH_POLICY, &["otherField"]).await;
    let (_, with_policy_arn) = logs.group_arns(WITH_POLICY).await;

    // Each row: the group read, the field, the category it is in, and the identifier its entry
    // carries.
    let rows: Vec<(&str, &str, &str, Option<String>)> = vec![
        (WITH_POLICY, "onlyField", INACTIVE, None),
        (
            WITH_POLICY,
            "otherField",
            CUSTOM,
            Some(with_policy_arn.clone()),
        ),
    ];

    for (group, field, category, identifier) in rows {
        let page = logs
            .ok(OP, &json!({"logGroupIdentifiers": [group]}))
            .await;
        let entry = page["fieldIndexes"]
            .as_array()
            .unwrap_or_else(|| panic!("{OP} must return fieldIndexes, got {page}"))
            .iter()
            .find(|index| index["fieldIndexName"].as_str() == Some(field))
            .cloned()
            .unwrap_or_else(|| panic!("case {group}/{field}: expected an entry, got {page}"));
        assert_eq!(
            entry["indexCategory"].as_str(),
            Some(category),
            "case {group}/{field}: expected {category}, got {entry}"
        );
        assert_eq!(
            entry.get("logGroupIdentifier").and_then(Value::as_str),
            identifier.as_deref(),
            "case {group}/{field}: expected the identifier {identifier:?}, got {entry}"
        );
    }

    // And the fields indexed by default are reported by no entry, for a group with a policy
    // and for one without: a group that holds no policy at all reports nothing.
    for group in [PLAIN, WITH_POLICY] {
        let reported = categories(&logs, group, None).await;
        for field in DEFAULT_EXAMPLES {
            assert!(
                !reported.contains_key(field),
                "case {group}/{field}: a field indexed by default is reported by no entry, \
                 got {reported:?}"
            );
        }
    }
    let plain = categories(&logs, PLAIN, None).await;
    assert!(
        plain.is_empty(),
        "case {PLAIN}: a group with no index policy reports no field index, got {plain:?}"
    );
}

/// What ONE log group keeps a record of no longer indexing is bounded: a run of puts that
/// names fresh fields and drops them again leaves at most the emulator's ceiling on them, and
/// the ones it keeps are the most recently retired.
#[tokio::test]
async fn the_fields_a_group_no_longer_indexes_are_bounded() {
    const GROUP: &str = "/aws/field-index-categories/bounded";

    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    // Each put names fields nothing has named before and the next put drops every one of them,
    // which is what grows the record. Enough puts to pass the ceiling comfortably.
    let batches = MAX_INACTIVE_FIELD_INDEXES / FIELDS_PER_PUT + 2;
    let mut retired: Vec<String> = Vec::new();
    for batch in 0..batches {
        let fields: Vec<String> = (0..FIELDS_PER_PUT)
            .map(|index| format!("field{batch}x{index}"))
            .collect();
        let named: Vec<&str> = fields.iter().map(String::as_str).collect();
        put_group_policy(&logs, GROUP, &named).await;
        retired.extend(fields);
    }
    // The last put's fields are the ones still indexed, so they are not retired.
    let still_indexed = retired.split_off(retired.len() - FIELDS_PER_PUT);

    let reported = named_in(&logs, GROUP, Some(&[INACTIVE]), INACTIVE).await;
    assert!(
        reported.len() <= MAX_INACTIVE_FIELD_INDEXES,
        "case bounded: expected at most {MAX_INACTIVE_FIELD_INDEXES} inactive indexes, got {}",
        reported.len()
    );
    // The ones kept are the most recently retired, and the oldest retirements are gone.
    let newest: Vec<String> = retired
        .iter()
        .rev()
        .take(MAX_INACTIVE_FIELD_INDEXES)
        .cloned()
        .collect();
    for field in &newest {
        assert!(
            reported.contains(field),
            "case bounded: expected the most recently retired {field} to be kept, got {reported:?}"
        );
    }
    for field in retired.iter().take(retired.len() - newest.len()) {
        assert!(
            !reported.contains(field),
            "case bounded: expected the oldest retirement {field} to be dropped, got {reported:?}"
        );
    }
    // The fields the policy in effect names are indexed now, so none of them is inactive.
    let custom = named_in(&logs, GROUP, Some(&[CUSTOM]), CUSTOM).await;
    for field in &still_indexed {
        assert!(
            custom.contains(field) && !reported.contains(field),
            "case bounded: the policy names {field} now, so it is {CUSTOM}, got {custom:?}"
        );
    }
}
