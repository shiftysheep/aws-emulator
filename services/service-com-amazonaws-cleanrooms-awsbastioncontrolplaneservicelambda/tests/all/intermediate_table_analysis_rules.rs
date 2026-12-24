// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the intermediate-table ANALYSIS RULE slice
//! (`CreateIntermediateTableAnalysisRule`, `GetIntermediateTableAnalysisRule`,
//! `UpdateIntermediateTableAnalysisRule` and `DeleteIntermediateTableAnalysisRule`), driven
//! through the same `MultiServiceRouter` the production router uses.
//!
//! The rules under test:
//!
//! * a create PERSISTS the rule and answers it from the store: the rule reports the table it was
//!   created for (its identifier and the ARN the stored table carries), carries the policy the
//!   request stated member for member, and both its instants are the creation instant, so the
//!   read after it reports exactly the record the create persisted;
//! * `IntermediateTable$analysisRuleTypes` is the set of analysis rule types the table holds a
//!   rule of, so a create adds the type to the table a read reports and a delete takes it away
//!   again;
//! * a rule is identified by the `(intermediate table, analysis rule type)` pair its path
//!   carries, so a second create under a type the table already holds a rule of is refused and
//!   leaves the stored rule as it was, while an update REPLACES that rule's policy, keeps its
//!   `createTime` and moves only its `updateTime`;
//! * an intermediate table is a sub-resource of ONE membership and a rule a sub-resource of ONE
//!   table, so an identifier no create minted — the membership or the table — a table of ANOTHER
//!   membership, and a pair the store holds no rule for are each the modelled 404
//!   `ResourceNotFoundException`.
//!
//! The tables vary what those rules generalise over: which optional members of the CUSTOM policy
//! the request carries, how many entries each list holds, which catalog value an enum member
//! takes, and which identifier of the path is the one that resolves to nothing.

use serde_json::{json, Value};

use super::cleanrooms_analysis_templates::membership_id;
use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, error_message, once_the_clock_has_left, Emulator, REGION,
};
use super::intermediate_table_lifecycle::create_body;

/// Every `AdditionalAnalyses` value the model declares (shape `AdditionalAnalyses`: ALLOWED |
/// NOT_ALLOWED | REQUIRED).
const ALL_ADDITIONAL_ANALYSES: [&str; 3] = ["ALLOWED", "NOT_ALLOWED", "REQUIRED"];

/// The only `IntermediateTableAnalysisRuleType` the model declares (shape
/// `IntermediateTableAnalysisRuleType`: CUSTOM) — "Only the CUSTOM analysis rule type is
/// supported".
const CUSTOM: &str = "CUSTOM";

/// An identifier in the form the model's `MembershipIdentifier` / `IntermediateTableIdentifier`
/// pattern declares that no create here mints.
const ABSENT_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// An account id that is not the caller's, twelve digits as `AccountId` declares.
const OTHER_ACCOUNT: &str = "210987654321";

/// An `AnalysisTemplateArnOrQueryWildcard` naming a template of `membership`, in the form the
/// model's pattern declares
/// (`^(ANY_QUERY|ANY_JOB|arn:aws:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:membership/[\d\w-]+/analysistemplate/[\d\w-]+)$`).
fn analysis_template_arn(membership: &str, template: &str) -> String {
    format!(
        "arn:aws:cleanrooms:{REGION}:{}:membership/{membership}/analysistemplate/{template}",
        account_id()
    )
}

/// An `IntermediateTableAnalysisRulePolicy` carrying the CUSTOM policy: every member of
/// `IntermediateTableAnalysisRuleCustom` is optional, so each is present only when given.
fn custom_policy(
    allowed_analyses: Option<&[String]>,
    allowed_analysis_providers: Option<&[&str]>,
    allowed_result_receivers: Option<&[&str]>,
    additional_analyses: Option<&str>,
    disallowed_output_columns: Option<&[&str]>,
) -> Value {
    let mut custom = json!({});
    if let Some(analyses) = allowed_analyses {
        custom["allowedAnalyses"] = json!(analyses.to_vec());
    }
    if let Some(providers) = allowed_analysis_providers {
        custom["allowedAnalysisProviders"] = json!(providers.to_vec());
    }
    if let Some(receivers) = allowed_result_receivers {
        custom["allowedResultReceivers"] = json!(receivers.to_vec());
    }
    if let Some(additional) = additional_analyses {
        custom["additionalAnalyses"] = json!(additional);
    }
    if let Some(columns) = disallowed_output_columns {
        custom["disallowedOutputColumns"] = json!(columns.to_vec());
    }
    json!({ "v1": { "custom": custom } })
}

/// The simplest policy the boundary admits: the CUSTOM policy with none of its optional members.
fn empty_policy() -> Value {
    custom_policy(None, None, None, None, None)
}

impl Emulator {
    async fn create_rule(
        &self,
        membership: &str,
        table: &str,
        rule_type: &str,
        policy: Value,
    ) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/memberships/{membership}/intermediateTables/{table}/analysisRule"),
            Some(json!({ "analysisRuleType": rule_type, "analysisRulePolicy": policy })),
        )
        .await
    }

    async fn get_rule(&self, membership: &str, table: &str, rule_type: &str) -> (u16, Value) {
        self.call(
            "GET",
            &format!(
                "/memberships/{membership}/intermediateTables/{table}/analysisRule/{rule_type}"
            ),
            None,
        )
        .await
    }

    async fn update_rule(
        &self,
        membership: &str,
        table: &str,
        rule_type: &str,
        policy: Value,
    ) -> (u16, Value) {
        self.call(
            "PATCH",
            &format!(
                "/memberships/{membership}/intermediateTables/{table}/analysisRule/{rule_type}"
            ),
            Some(json!({ "analysisRulePolicy": policy })),
        )
        .await
    }

    /// A delete, with the `x-amzn-errortype` header the response carries.
    async fn delete_rule(
        &self,
        membership: &str,
        table: &str,
        rule_type: &str,
    ) -> (u16, String, Value) {
        self.call_with_error_type(
            "DELETE",
            &format!(
                "/memberships/{membership}/intermediateTables/{table}/analysisRule/{rule_type}"
            ),
            None,
        )
        .await
    }
}

/// Create an intermediate table under `membership`, answering its `(id, arn)`.
async fn intermediate_table(emulator: &Emulator, membership: &str, name: &str) -> (String, String) {
    let (status, created) = emulator
        .create_intermediate_table(membership, create_body(name, json!({})))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateIntermediateTable 200, got {status} with {created}"
    );
    let table = &created["intermediateTable"];
    (
        table["id"]
            .as_str()
            .unwrap_or_else(|| panic!("setup {name:?}: no intermediateTable.id in {created}"))
            .to_string(),
        table["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup {name:?}: no intermediateTable.arn in {created}"))
            .to_string(),
    )
}

/// The `analysisRuleTypes` a read of the table reports.
async fn reported_rule_types(emulator: &Emulator, membership: &str, table: &str) -> Vec<String> {
    let (status, read) = emulator.get_intermediate_table(membership, table).await;
    assert_eq!(
        status, 200,
        "expected GetIntermediateTable 200 for {table}, got {status} with {read}"
    );
    read["intermediateTable"]["analysisRuleTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("no intermediateTable.analysisRuleTypes in {read}"))
        .iter()
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .collect()
}

/// A create persists the rule, answers the persisted record, and makes the table report the type
/// it now holds a rule of — whichever optional members of the CUSTOM policy the request carries.
#[tokio::test]
async fn a_created_rule_is_persisted_and_reflected_on_its_table() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-rule-create").await;
    let template_arn = analysis_template_arn(&membership, "template-1");

    let mut cases: Vec<(String, Value)> = vec![
        ("no optional member stated".to_string(), empty_policy()),
        (
            "one allowed analysis, by wildcard".to_string(),
            custom_policy(
                Some(&["ANY_QUERY".to_string()]),
                Some(&[account_id()]),
                None,
                None,
                None,
            ),
        ),
        (
            "two allowed analyses, one of them a template ARN".to_string(),
            custom_policy(
                Some(&["ANY_JOB".to_string(), template_arn.clone()]),
                Some(&[account_id(), OTHER_ACCOUNT]),
                Some(&[account_id()]),
                None,
                None,
            ),
        ),
        (
            "result receivers and disallowed output columns".to_string(),
            custom_policy(
                Some(std::slice::from_ref(&template_arn)),
                None,
                Some(&[account_id(), OTHER_ACCOUNT]),
                None,
                Some(&["income", "zip_code"]),
            ),
        ),
    ];
    // One row per value of the `AdditionalAnalyses` catalog, so the member is tested on every
    // value the model admits rather than on one.
    for additional in ALL_ADDITIONAL_ANALYSES {
        cases.push((
            format!("additionalAnalyses={additional}"),
            custom_policy(
                Some(&["ANY_QUERY".to_string()]),
                None,
                None,
                Some(additional),
                None,
            ),
        ));
    }

    for (row, (label, policy)) in cases.into_iter().enumerate() {
        let (table, table_arn) =
            intermediate_table(&emulator, &membership, &format!("rule table {row}")).await;
        assert!(
            reported_rule_types(&emulator, &membership, &table)
                .await
                .is_empty(),
            "case {label:?}: a table nothing has configured holds no analysis rule type"
        );

        let (status, created) = emulator
            .create_rule(&membership, &table, CUSTOM, policy.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status}: {created}"
        );
        let rule = created["analysisRule"].clone();
        assert_eq!(
            rule["intermediateTableIdentifier"].as_str(),
            Some(table.as_str()),
            "case {label:?}: the rule must name the table it was created for, got {rule}"
        );
        assert_eq!(
            rule["intermediateTableArn"].as_str(),
            Some(table_arn.as_str()),
            "case {label:?}: the rule must carry the stored table's ARN, got {rule}"
        );
        assert_eq!(
            rule["analysisRuleType"].as_str(),
            Some(CUSTOM),
            "case {label:?}: the rule must carry the type it was created under, got {rule}"
        );
        assert_eq!(
            rule["analysisRulePolicy"], policy,
            "case {label:?}: the rule must carry the policy the request stated, got {}",
            rule["analysisRulePolicy"]
        );
        assert!(
            rule["createTime"].is_number() && rule["createTime"] == rule["updateTime"],
            "case {label:?}: a created rule carries the creation instant for both instants, got \
             createTime {} and updateTime {}",
            rule["createTime"],
            rule["updateTime"]
        );

        // The response is the PERSISTED rule: a read of the same pair reports it.
        let (status, read) = emulator.get_rule(&membership, &table, CUSTOM).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the read to answer HTTP 200, got {status}: {read}"
        );
        assert_eq!(
            read["analysisRule"], rule,
            "case {label:?}: the read must report the created rule {rule}, got {}",
            read["analysisRule"]
        );

        // And the table now reports the type it holds a rule of.
        assert_eq!(
            reported_rule_types(&emulator, &membership, &table).await,
            vec![CUSTOM.to_string()],
            "case {label:?}: the table must report the type it holds a rule of"
        );
    }
}

/// A second create under a type the table already holds a rule of is refused with the modelled
/// 400 `ValidationException`, and the stored rule stands.
#[tokio::test]
async fn a_second_create_under_a_held_type_is_refused_and_keeps_the_stored_rule() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-rule-second").await;

    for (row, second) in [
        ("the same policy again", empty_policy()),
        (
            "a different policy",
            custom_policy(
                Some(&["ANY_QUERY".to_string()]),
                None,
                Some(&[OTHER_ACCOUNT]),
                None,
                None,
            ),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (label, policy) = second;
        let (table, _) =
            intermediate_table(&emulator, &membership, &format!("second rule {row}")).await;
        let (status, created) = emulator
            .create_rule(&membership, &table, CUSTOM, empty_policy())
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: setup expected HTTP 200, got {status}: {created}"
        );
        let first = created["analysisRule"].clone();

        let (status, refused) = emulator.create_rule(&membership, &table, CUSTOM, policy).await;
        assert_eq!(
            status, 400,
            "case {label:?}: expected HTTP 400, got {status}: {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {label:?}: expected a validation error, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "For the membership: {membership}, the intermediate table: {table} already has a \
                 Custom analysis rule."
            ),
            "case {label:?}: the refusal must name the membership, the table and the rule class, \
             got {refused}"
        );
        assert_eq!(
            refused["reason"].as_str(),
            Some("INVALID_CONFIGURATION"),
            "case {label:?}: expected the configuration reason, got {refused}"
        );
        assert!(
            refused.get("analysisRule").is_none(),
            "case {label:?}: a refused create reports no analysis rule, got {refused}"
        );

        // The refused create left the stored rule as the first one persisted it.
        let (status, read) = emulator.get_rule(&membership, &table, CUSTOM).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the read to answer HTTP 200, got {status}: {read}"
        );
        assert_eq!(
            read["analysisRule"], first,
            "case {label:?}: a refused create must leave the stored rule {first}, got {}",
            read["analysisRule"]
        );
    }
}

/// An update replaces the policy of the rule its pair addresses, keeps that rule's `createTime`,
/// moves its `updateTime`, and is reported by a later read. The rows are applied one after
/// another to a single rule and differ along which optional members the new policy states.
#[tokio::test]
async fn an_update_replaces_the_policy_and_a_later_read_reports_it() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-rule-update").await;
    let (table, _) = intermediate_table(&emulator, &membership, "updated rule table").await;
    let template_arn = analysis_template_arn(&membership, "template-2");

    let (status, created) = emulator
        .create_rule(
            &membership,
            &table,
            CUSTOM,
            custom_policy(Some(&["ANY_QUERY".to_string()]), None, None, None, None),
        )
        .await;
    assert_eq!(status, 200, "setup: the create answered {status}: {created}");
    let created_rule = created["analysisRule"].clone();
    let created_time = created_rule["createTime"]
        .as_f64()
        .expect("the creation instant");
    let mut stamped = created_rule["updateTime"]
        .as_f64()
        .expect("the update instant");

    for (label, policy) in [
        (
            "a wider list of allowed analyses",
            custom_policy(
                Some(&["ANY_QUERY".to_string(), template_arn.clone()]),
                Some(&[account_id()]),
                None,
                None,
                None,
            ),
        ),
        (
            "result receivers and an enum member added",
            custom_policy(
                Some(std::slice::from_ref(&template_arn)),
                None,
                Some(&[account_id(), OTHER_ACCOUNT]),
                Some("NOT_ALLOWED"),
                None,
            ),
        ),
        (
            "every optional member dropped again",
            empty_policy(),
        ),
    ] {
        // The instants this service reports are stated to the millisecond, so the clock has to
        // have left the last stamp for a restamp to be observable at all.
        once_the_clock_has_left(stamped).await;

        let (status, updated) = emulator
            .update_rule(&membership, &table, CUSTOM, policy.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status}: {updated}"
        );
        let rule = updated["analysisRule"].clone();
        assert_eq!(
            rule["analysisRulePolicy"], policy,
            "case {label:?}: the update must replace the policy, got {}",
            rule["analysisRulePolicy"]
        );
        assert_eq!(
            rule["createTime"].as_f64(),
            Some(created_time),
            "case {label:?}: the creation instant must not move, got {rule}"
        );
        let restamped = rule["updateTime"].as_f64().unwrap_or_default();
        assert!(
            restamped > stamped,
            "case {label:?}: expected an update instant past {stamped}, got {restamped}"
        );
        stamped = restamped;
        assert_eq!(
            rule["intermediateTableIdentifier"],
            created_rule["intermediateTableIdentifier"],
            "case {label:?}: an update keeps the table the rule belongs to, got {rule}"
        );

        // The response is the PERSISTED rule: a read of the same pair reports it.
        let (status, read) = emulator.get_rule(&membership, &table, CUSTOM).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the read to answer HTTP 200, got {status}: {read}"
        );
        assert_eq!(
            read["analysisRule"], rule,
            "case {label:?}: the read must report what the update wrote, got {read}"
        );

        // An update changes no member of the table it is addressed under.
        assert_eq!(
            reported_rule_types(&emulator, &membership, &table).await,
            vec![CUSTOM.to_string()],
            "case {label:?}: the table still holds a rule of the type it was created with"
        );
    }
}

/// A delete removes the rule: it answers 204 with no body, the table stops reporting the type, a
/// later read of the pair is a 404 naming the pair that resolved to nothing, a repeat delete is
/// the same 404, and the pair is free for a new rule.
#[tokio::test]
async fn a_delete_removes_the_rule_and_the_table_stops_reporting_its_type() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-rule-delete").await;
    let (table, _) = intermediate_table(&emulator, &membership, "deleted rule table").await;

    let (status, created) = emulator
        .create_rule(&membership, &table, CUSTOM, empty_policy())
        .await;
    assert_eq!(status, 200, "setup: the create answered {status}: {created}");

    let absent_message = format!("No such analysis rule with intermediateTableId: {table} and type Custom");

    let (status, error_type, body) = emulator.delete_rule(&membership, &table, CUSTOM).await;
    assert_eq!(status, 204, "expected HTTP 204, got {status}: {body}");
    assert!(
        body.as_object().is_none_or(|members| members.is_empty()),
        "a delete answers no member, got {body}"
    );
    assert_eq!(
        error_type, "",
        "a success names no error shape, got {error_type:?}"
    );
    assert!(
        reported_rule_types(&emulator, &membership, &table)
            .await
            .is_empty(),
        "the table must stop reporting the type whose rule was deleted"
    );

    // The read of the deleted pair misses, in the body AND in the header restJson1 names the
    // error shape in; the delete of it misses the same way, so a repeat is no second success.
    for (label, (status, error_type, missed)) in [
        (
            "the read after the delete",
            emulator
                .call_with_error_type(
                    "GET",
                    &format!("/memberships/{membership}/intermediateTables/{table}/analysisRule/{CUSTOM}"),
                    None,
                )
                .await,
        ),
        (
            "a repeat of the delete",
            emulator.delete_rule(&membership, &table, CUSTOM).await,
        ),
    ] {
        assert_eq!(
            status, 404,
            "case {label:?}: expected HTTP 404, got {status}: {missed}"
        );
        assert_eq!(
            error_code(&missed),
            "ResourceNotFoundException",
            "case {label:?}: expected a not-found error, got {missed}"
        );
        assert!(
            error_type.ends_with("ResourceNotFoundException"),
            "case {label:?}: expected the x-amzn-errortype header to name \
             ResourceNotFoundException, got {error_type:?}"
        );
        assert_eq!(
            error_message(&missed),
            absent_message,
            "case {label:?}: the refusal must name the pair that resolved to nothing, got {missed}"
        );
        assert_eq!(
            missed["resourceId"].as_str(),
            Some(table.as_str()),
            "case {label:?}: the refusal must name the table that would own the rule, got {missed}"
        );
        assert_eq!(
            missed["resourceType"].as_str(),
            Some("INTERMEDIATE_TABLE"),
            "case {label:?}: the refusal must name the resource type, got {missed}"
        );
    }

    // The pair the delete freed takes a new rule, which is a new record rather than the deleted
    // one coming back.
    let (status, recreated) = emulator
        .create_rule(
            &membership,
            &table,
            CUSTOM,
            custom_policy(Some(&["ANY_JOB".to_string()]), None, None, None, None),
        )
        .await;
    assert_eq!(
        status, 200,
        "the freed pair must take a new rule, got {status}: {recreated}"
    );
    assert_eq!(
        recreated["analysisRule"]["analysisRulePolicy"],
        custom_policy(Some(&["ANY_JOB".to_string()]), None, None, None, None),
        "the new rule carries the policy its own create stated, got {recreated}"
    );
    assert_eq!(
        reported_rule_types(&emulator, &membership, &table).await,
        vec![CUSTOM.to_string()],
        "the table reports the type again once a new rule is created"
    );
}

/// Every operation of the slice refuses an identifier no create minted, a table of another
/// membership, and a pair the store holds no rule for, with the modelled 404 and the sentence of
/// the resource that resolved to nothing.
#[tokio::test]
async fn an_identifier_that_resolves_to_nothing_is_not_found() {
    let emulator = Emulator::new();
    let mine = membership_id(&emulator, "intermediate-table-rule-missing-mine").await;
    let other = membership_id(&emulator, "intermediate-table-rule-missing-other").await;
    let (my_table, _) = intermediate_table(&emulator, &mine, "my rule table").await;
    let (other_table, _) = intermediate_table(&emulator, &other, "another membership's table").await;

    let cases: [(&str, &str, &str, String); 4] = [
        (
            "a membership no create minted",
            ABSENT_UUID,
            my_table.as_str(),
            format!("No such membership: {ABSENT_UUID} for account {}", account_id()),
        ),
        (
            "a table no create minted",
            mine.as_str(),
            ABSENT_UUID,
            format!(
                "The intermediate table: {ABSENT_UUID} does not exist for membership: {mine}. \
                 Confirm the intermediate table exists and try again."
            ),
        ),
        (
            "a table of another membership",
            mine.as_str(),
            other_table.as_str(),
            format!(
                "The intermediate table: {other_table} does not exist for membership: {mine}. \
                 Confirm the intermediate table exists and try again."
            ),
        ),
        (
            "a table that holds no rule",
            mine.as_str(),
            my_table.as_str(),
            format!("No such analysis rule with intermediateTableId: {my_table} and type Custom"),
        ),
    ];

    for (label, membership, table, message) in cases {
        // The create reaches the same two resources; for the row whose table holds no rule it is
        // the one call that is MEANT to succeed, so it is asserted apart from the readers.
        let holds_no_rule = label == "a table that holds no rule";
        if !holds_no_rule {
            let (status, refused) = emulator
                .create_rule(membership, table, CUSTOM, empty_policy())
                .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected the create to answer HTTP 404, got {status}: {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {label:?}: expected a not-found error from the create, got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                message,
                "case {label:?}: the create must state the sentence of the resource that \
                 resolved to nothing, got {refused}"
            );
        }

        for (operation, (status, refused)) in [
            ("the read", emulator.get_rule(membership, table, CUSTOM).await),
            (
                "the update",
                emulator
                    .update_rule(membership, table, CUSTOM, empty_policy())
                    .await,
            ),
            ("the delete", {
                let (status, _, body) = emulator.delete_rule(membership, table, CUSTOM).await;
                (status, body)
            }),
        ] {
            assert_eq!(
                status, 404,
                "case {label:?}: expected {operation} to answer HTTP 404, got {status}: {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {label:?}: expected a not-found error from {operation}, got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                message,
                "case {label:?}: {operation} must state the sentence of the resource that \
                 resolved to nothing, got {refused}"
            );
        }
    }
}
