// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY of a privacy budget template's ARN: one value, minted once, reported by
//! every operation that carries it.
//!
//! The rule under test: a privacy budget template's ARN is minted ONCE, by the create that
//! mints the template, from the region the request is signed for, the emulator's account,
//! the membership the create addressed and the template's own identifier —
//! `arn:aws:cleanrooms:<region>:<account>:membership/<membershipId>/privacybudgettemplate/<templateId>`
//! — and every later operation that reports that template's ARN reports that same stored
//! value rather than composing one of its own. An update is no exception: the request
//! declares no member that moves the template's identity, so a template's ARN is the same
//! before and after any number of updates, and a client that cached the ARN from the create
//! or a read, or that parses the owning membership back out of it, finds it unchanged.
//!
//! Every modelled surface that carries the ARN of a privacy budget template is driven here,
//! so the rule is asserted across the whole set rather than on the one operation that
//! motivated it:
//!
//! * `PrivacyBudgetTemplate$arn` — `CreatePrivacyBudgetTemplate`,
//!   `GetPrivacyBudgetTemplate`, `UpdatePrivacyBudgetTemplate`;
//! * `PrivacyBudgetTemplateSummary$arn` — `ListPrivacyBudgetTemplates`;
//! * `CollaborationPrivacyBudgetTemplate$arn` — `GetCollaborationPrivacyBudgetTemplate`;
//! * `CollaborationPrivacyBudgetTemplateSummary$arn` —
//!   `ListCollaborationPrivacyBudgetTemplates`;
//! * `PrivacyBudgetSummary$privacyBudgetTemplateArn` — `ListPrivacyBudgets`;
//! * `CollaborationPrivacyBudgetSummary$privacyBudgetTemplateArn` —
//!   `ListCollaborationPrivacyBudgets`.
//!
//! The table varies what the rule generalises over — both `PrivacyBudgetType` values, the
//! `PrivacyBudgetTemplateAutoRefresh` catalog plus absent, how many updates the template
//! takes (none, one, two), and which parameters each of those updates states — rather than
//! re-running one request. Every request goes over the wire through the same
//! `MultiServiceRouter` the production router uses, with the harness the suites of this
//! crate share ([`crate::cleanrooms_collaboration_lifecycle::Emulator`]).

use serde_json::{json, Value};

use crate::cleanrooms_collaboration_lifecycle::{
    account_id, minimal_collaboration, Emulator, ALL_LOG_STATUSES, REGION,
};
use crate::cleanrooms_privacy_budget_template::{
    create_template, get_template, ALL_PRIVACY_BUDGET_TYPES,
};

/// Every `PrivacyBudgetTemplateAutoRefresh` the model declares (shape
/// `PrivacyBudgetTemplateAutoRefresh`).
const ALL_AUTO_REFRESH: [&str; 2] = ["CALENDAR_MONTH", "NONE"];

/// Every `AccessBudgetType` the model declares (shape `AccessBudgetType`).
const ALL_ACCESS_BUDGET_TYPES: [&str; 4] =
    ["CALENDAR_DAY", "CALENDAR_MONTH", "CALENDAR_WEEK", "LIFETIME"];

/// The ARN segment that names a privacy budget template inside its membership's resource
/// path, as the create path composes it.
const TEMPLATE_SEGMENT: &str = "privacybudgettemplate";

/// The ARN segment that names the owning membership.
const MEMBERSHIP_SEGMENT: &str = "membership";

/// Differential-privacy parameters, within the published bounds of `Epsilon` (1..20) and
/// `UsersNoisePerQuery` (10..100).
fn differential_privacy(epsilon: i64, users_noise_per_query: i64) -> Value {
    json!({
        "differentialPrivacy": {
            "epsilon": epsilon,
            "usersNoisePerQuery": users_noise_per_query,
        }
    })
}

/// Access-budget parameters naming a configured table association of `membership_arn`, in
/// the form the model's `BudgetedResourceArn` pattern declares.
fn access_budget(membership_arn: &str, budget_parameters: Value) -> Value {
    json!({
        "accessBudget": {
            "budgetParameters": budget_parameters,
            "resourceArn": format!("{membership_arn}/configuredtableassociation/0a1b2c3d"),
        }
    })
}

/// A collaboration plus the caller's membership in it: `(collaboration id, membership)`.
async fn collaboration_with_membership(emulator: &Emulator, name: &str) -> (String, Value) {
    let (status, created) = emulator.create_collaboration(minimal_collaboration(name)).await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateCollaboration 200, got {status} with {created}"
    );
    let collaboration_id = created["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no collaboration.id in {created}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": ALL_LOG_STATUSES[0],
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateMembership 200, got {status} with {joined}"
    );
    (collaboration_id, joined["membership"].clone())
}

/// `UpdatePrivacyBudgetTemplate` over the wire, as the model binds it
/// (`PATCH /memberships/{membershipIdentifier}/privacybudgettemplates/{privacyBudgetTemplateIdentifier}`).
async fn update_template(
    emulator: &Emulator,
    membership_id: &str,
    template_id: &str,
    body: Value,
) -> (u16, Value) {
    emulator
        .call(
            "PATCH",
            &format!("/memberships/{membership_id}/privacybudgettemplates/{template_id}"),
            Some(body),
        )
        .await
}

/// The ARN the create minted for a template of `membership_id`: the resource path names the
/// owning membership before the template, in the region the request was signed for and under
/// the emulator's own account.
fn expected_arn(membership_id: &str, template_id: &str) -> String {
    format!(
        "arn:aws:cleanrooms:{REGION}:{}:{MEMBERSHIP_SEGMENT}/{membership_id}/{TEMPLATE_SEGMENT}/{template_id}",
        account_id()
    )
}

/// The string at `member` of `record`, or a panic naming the surface it came from.
fn string_member(record: &Value, member: &str, case: &str, surface: &str) -> String {
    record[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {surface} reported no {member} in {record}"))
        .to_string()
}

/// The `arn_member` of the one row of `list` whose `id_member` is `id`.
fn arn_in_list(
    list: &Value,
    id_member: &str,
    id: &str,
    arn_member: &str,
    case: &str,
    surface: &str,
) -> String {
    let rows = list
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: {surface} reported no list of rows, got {list}"));
    let row = rows
        .iter()
        .find(|row| row[id_member].as_str() == Some(id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {surface} reported no row with {id_member} {id:?}, got {list}")
        });
    string_member(row, arn_member, case, surface)
}

/// Every surface that reports the ARN of the template `template_id`, as
/// `(operation, reported ARN)`.
async fn reported_arns(
    emulator: &Emulator,
    case: &str,
    collaboration_id: &str,
    membership_id: &str,
    template_id: &str,
    privacy_budget_type: &str,
) -> Vec<(&'static str, String)> {
    let mut reported: Vec<(&'static str, String)> = Vec::new();

    let (status, body) = get_template(emulator, membership_id, template_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetPrivacyBudgetTemplate 200, got {status} with {body}"
    );
    reported.push((
        "GetPrivacyBudgetTemplate",
        string_member(
            &body["privacyBudgetTemplate"],
            "arn",
            case,
            "GetPrivacyBudgetTemplate",
        ),
    ));

    let (status, body) = emulator
        .call(
            "GET",
            &format!("/memberships/{membership_id}/privacybudgettemplates"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListPrivacyBudgetTemplates 200, got {status} with {body}"
    );
    reported.push((
        "ListPrivacyBudgetTemplates",
        arn_in_list(
            &body["privacyBudgetTemplateSummaries"],
            "id",
            template_id,
            "arn",
            case,
            "ListPrivacyBudgetTemplates",
        ),
    ));

    let (status, body) = emulator
        .call(
            "GET",
            &format!("/collaborations/{collaboration_id}/privacybudgettemplates/{template_id}"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetCollaborationPrivacyBudgetTemplate 200, got {status} with \
         {body}"
    );
    reported.push((
        "GetCollaborationPrivacyBudgetTemplate",
        string_member(
            &body["collaborationPrivacyBudgetTemplate"],
            "arn",
            case,
            "GetCollaborationPrivacyBudgetTemplate",
        ),
    ));

    let (status, body) = emulator
        .call(
            "GET",
            &format!("/collaborations/{collaboration_id}/privacybudgettemplates"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListCollaborationPrivacyBudgetTemplates 200, got {status} with \
         {body}"
    );
    reported.push((
        "ListCollaborationPrivacyBudgetTemplates",
        arn_in_list(
            &body["collaborationPrivacyBudgetTemplateSummaries"],
            "id",
            template_id,
            "arn",
            case,
            "ListCollaborationPrivacyBudgetTemplates",
        ),
    ));

    let (status, body) = emulator
        .call(
            "GET",
            &format!(
                "/memberships/{membership_id}/privacybudgets?privacyBudgetType={privacy_budget_type}"
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListPrivacyBudgets 200, got {status} with {body}"
    );
    reported.push((
        "ListPrivacyBudgets",
        arn_in_list(
            &body["privacyBudgetSummaries"],
            "privacyBudgetTemplateId",
            template_id,
            "privacyBudgetTemplateArn",
            case,
            "ListPrivacyBudgets",
        ),
    ));

    let (status, body) = emulator
        .call(
            "GET",
            &format!(
                "/collaborations/{collaboration_id}/privacybudgets?privacyBudgetType={privacy_budget_type}"
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListCollaborationPrivacyBudgets 200, got {status} with {body}"
    );
    reported.push((
        "ListCollaborationPrivacyBudgets",
        arn_in_list(
            &body["collaborationPrivacyBudgetSummaries"],
            "privacyBudgetTemplateId",
            template_id,
            "privacyBudgetTemplateArn",
            case,
            "ListCollaborationPrivacyBudgets",
        ),
    ));

    reported
}

/// One row of the table: the template a row creates, and the updates it then takes.
struct ArnCase {
    label: &'static str,
    privacy_budget_type: &'static str,
    /// The create's `autoRefresh`, if the request states one.
    auto_refresh: Option<&'static str>,
    /// The create's `parameters`, built from the membership ARN (an access-budget row names
    /// a resource of that membership).
    created: fn(&str) -> Value,
    /// The updates the template then takes, in order; each is that update's `parameters`,
    /// or `None` for an update that carries none at all.
    updates: fn(&str) -> Vec<Option<Value>>,
}

fn arn_cases() -> Vec<ArnCase> {
    vec![
        ArnCase {
            label: "differential privacy, no autoRefresh, never updated",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            auto_refresh: None,
            created: |_| differential_privacy(5, 30),
            updates: |_| vec![],
        },
        ArnCase {
            label: "differential privacy, CALENDAR_MONTH, one update stating epsilon alone",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            auto_refresh: Some(ALL_AUTO_REFRESH[0]),
            created: |_| differential_privacy(1, 10),
            updates: |_| vec![Some(json!({ "differentialPrivacy": { "epsilon": 20 } }))],
        },
        ArnCase {
            label: "differential privacy, NONE, updated twice: both members, then no parameters",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            auto_refresh: Some(ALL_AUTO_REFRESH[1]),
            created: |_| differential_privacy(7, 42),
            updates: |_| vec![Some(differential_privacy(12, 100)), None],
        },
        ArnCase {
            label: "access budget, no autoRefresh, one update replacing one parameter with two",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            auto_refresh: None,
            created: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": 0 }]),
                )
            },
            updates: |_| {
                vec![Some(json!({
                    "accessBudget": {
                        "budgetParameters": [
                            { "type": ALL_ACCESS_BUDGET_TYPES[0], "budget": 1_000_000 },
                            { "type": ALL_ACCESS_BUDGET_TYPES[2], "budget": 7 },
                        ]
                    }
                }))]
            },
        },
        ArnCase {
            label: "access budget, CALENDAR_MONTH, updated twice",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            auto_refresh: Some(ALL_AUTO_REFRESH[0]),
            created: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([
                        { "type": ALL_ACCESS_BUDGET_TYPES[1], "budget": 10 },
                        { "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": 20 },
                    ]),
                )
            },
            updates: |_| {
                vec![
                    Some(json!({
                        "accessBudget": {
                            "budgetParameters": [
                                { "type": ALL_ACCESS_BUDGET_TYPES[2], "budget": 500 },
                            ]
                        }
                    })),
                    None,
                ]
            },
        },
    ]
}

#[tokio::test]
async fn every_operation_reports_the_membership_scoped_arn_the_create_minted() {
    let emulator = Emulator::new();

    for (row, case) in arn_cases().into_iter().enumerate() {
        let label = case.label;
        // Each row needs its own collaboration: a collaboration holds one template per
        // budget type. That also makes every row's membership a different one, so a
        // membership segment taken from the addressed membership cannot pass by accident.
        let (collaboration_id, membership) =
            collaboration_with_membership(&emulator, &format!("pbt-arn-{row}")).await;
        let membership_id = membership["id"].as_str().expect("membership.id").to_string();
        let membership_arn = membership["arn"].as_str().expect("membership.arn").to_string();

        let mut body = json!({
            "privacyBudgetType": case.privacy_budget_type,
            "parameters": (case.created)(&membership_arn),
        });
        if let Some(auto_refresh) = case.auto_refresh {
            body["autoRefresh"] = json!(auto_refresh);
        }
        let (status, created) = create_template(&emulator, &membership_id, body).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected CreatePrivacyBudgetTemplate 200, got {status} with {created}"
        );
        let template_id = string_member(
            &created["privacyBudgetTemplate"],
            "id",
            label,
            "CreatePrivacyBudgetTemplate",
        );
        let minted = expected_arn(&membership_id, &template_id);
        assert_eq!(
            string_member(
                &created["privacyBudgetTemplate"],
                "arn",
                label,
                "CreatePrivacyBudgetTemplate"
            ),
            minted,
            "case {label:?}: expected CreatePrivacyBudgetTemplate to mint {minted}, got {}",
            created["privacyBudgetTemplate"]["arn"]
        );

        // The ARN's resource path parses back to the owning membership and to the
        // template: that is what a holder of the ARN resolves the membership from.
        let resource_path = minted
            .rsplit(':')
            .next()
            .unwrap_or_else(|| panic!("case {label:?}: {minted} carries no resource path"));
        assert_eq!(
            resource_path.split('/').collect::<Vec<_>>(),
            vec![
                MEMBERSHIP_SEGMENT,
                membership_id.as_str(),
                TEMPLATE_SEGMENT,
                template_id.as_str(),
            ],
            "case {label:?}: unexpected resource path in {minted}"
        );

        // Every reporting surface serves that one value, before any update...
        for (surface, arn) in reported_arns(
            &emulator,
            label,
            &collaboration_id,
            &membership_id,
            &template_id,
            case.privacy_budget_type,
        )
        .await
        {
            assert_eq!(
                arn, minted,
                "case {label:?}: {surface} must report the ARN the create minted ({minted}), got \
                 {arn}"
            );
        }

        // ...and after each update, however many the template takes: no member of the
        // request moves a template's identity, so the ARN is the one the create minted.
        for (attempt, parameters) in (case.updates)(&membership_arn).into_iter().enumerate() {
            let mut body = json!({ "privacyBudgetType": case.privacy_budget_type });
            if let Some(parameters) = parameters {
                body["parameters"] = parameters;
            }
            let (status, answer) =
                update_template(&emulator, &membership_id, &template_id, body).await;
            assert_eq!(
                status, 200,
                "case {label:?}: update {attempt}: expected UpdatePrivacyBudgetTemplate 200, got \
                 {status} with {answer}"
            );
            assert_eq!(
                string_member(
                    &answer["privacyBudgetTemplate"],
                    "arn",
                    label,
                    "UpdatePrivacyBudgetTemplate"
                ),
                minted,
                "case {label:?}: update {attempt}: UpdatePrivacyBudgetTemplate must report the \
                 ARN the create minted ({minted}), got {}",
                answer["privacyBudgetTemplate"]["arn"]
            );

            for (surface, arn) in reported_arns(
                &emulator,
                label,
                &collaboration_id,
                &membership_id,
                &template_id,
                case.privacy_budget_type,
            )
            .await
            {
                assert_eq!(
                    arn, minted,
                    "case {label:?}: update {attempt}: {surface} must report the ARN the create \
                     minted ({minted}), got {arn}"
                );
            }
        }
    }
}

#[tokio::test]
async fn two_templates_of_one_membership_differ_only_in_the_template_segment() {
    let emulator = Emulator::new();

    let (collaboration_id, membership) =
        collaboration_with_membership(&emulator, "pbt-arn-siblings").await;
    let membership_id = membership["id"].as_str().expect("membership.id").to_string();
    let membership_arn = membership["arn"].as_str().expect("membership.arn").to_string();

    // One collaboration holds one template PER budget type, so both of the model's
    // `PrivacyBudgetType` values can be held by the same membership at once.
    let mut minted: Vec<(&str, String, String)> = Vec::new();
    for privacy_budget_type in ALL_PRIVACY_BUDGET_TYPES {
        let parameters = if privacy_budget_type == ALL_PRIVACY_BUDGET_TYPES[0] {
            differential_privacy(5, 30)
        } else {
            access_budget(
                &membership_arn,
                json!([{ "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": 11 }]),
            )
        };
        let (status, created) = create_template(
            &emulator,
            &membership_id,
            json!({ "privacyBudgetType": privacy_budget_type, "parameters": parameters }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup {privacy_budget_type}: expected CreatePrivacyBudgetTemplate 200, got {status} \
             with {created}"
        );
        let template_id = string_member(
            &created["privacyBudgetTemplate"],
            "id",
            privacy_budget_type,
            "CreatePrivacyBudgetTemplate",
        );
        let arn = string_member(
            &created["privacyBudgetTemplate"],
            "arn",
            privacy_budget_type,
            "CreatePrivacyBudgetTemplate",
        );
        minted.push((privacy_budget_type, template_id, arn));
    }

    // Each ARN names the ONE membership that holds both templates, and its own template.
    for (privacy_budget_type, template_id, arn) in &minted {
        assert_eq!(
            *arn,
            expected_arn(&membership_id, template_id),
            "case {privacy_budget_type}: expected {}, got {arn}",
            expected_arn(&membership_id, template_id)
        );
    }
    assert_ne!(
        minted[0].2, minted[1].2,
        "the two templates of one membership must carry different ARNs, got {} twice",
        minted[0].2
    );

    // Updating one template leaves both ARNs where they were: an update neither re-mints
    // the ARN of the template it moves nor touches the sibling's.
    let (status, answer) = update_template(
        &emulator,
        &membership_id,
        &minted[0].1,
        json!({
            "privacyBudgetType": minted[0].0,
            "parameters": differential_privacy(9, 40),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected UpdatePrivacyBudgetTemplate 200, got {status} with {answer}"
    );
    for (privacy_budget_type, template_id, arn) in &minted {
        for (surface, reported) in reported_arns(
            &emulator,
            privacy_budget_type,
            &collaboration_id,
            &membership_id,
            template_id,
            privacy_budget_type,
        )
        .await
        {
            assert_eq!(
                reported, *arn,
                "case {privacy_budget_type}: {surface} must still report {arn}, got {reported}"
            );
        }
    }
}
