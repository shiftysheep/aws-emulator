// SPDX-License-Identifier: CC0-1.0

//! How Clean Rooms WORDS a refusal taken because the MEMBERSHIP holds no member ability,
//! over every operation of this service that is gated on one.
//!
//! The rule under test: two different decisions refuse a call with `AccessDeniedException`
//! and they have two different remedies, so they are worded differently. A refusal taken
//! because the caller's IAM policy does not allow the action names the principal, the IAM
//! action and the resource; a refusal taken because the MEMBERSHIP the call is made under was
//! not granted the `MemberAbility` the operation requires names the refused membership, the
//! collaboration that membership joined — where the grant lives — and the ability to add, and
//! never the IAM template, which would send the reader to edit a policy that decided nothing.
//!
//! The rows differ along what the rule generalises over: the operation refused, the ability it
//! requires (three of the four the `MemberAbility` catalog declares), the HTTP method, the kind
//! of resource addressed under the membership, and which OTHER abilities the caller does hold —
//! every one but the missing one, so the refusal is about that one and not about holding none.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production router
//! uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, error_message, Emulator, ALL_MEMBER_ABILITIES, REGION,
};

/// A well-formed `UUID` (36 characters, lowercase hex, the model's
/// `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`) that no call ever minted:
/// the rows that address a sub-resource name this, because the ability gate is decided before
/// any identifier in the path or the body is resolved.
const ABSENT_UUID: &str = "7f6e5d4c-3b2a-4190-8f7e-6d5c4b3a2910";

/// The account a row's collaboration declares beside the caller when the row needs the
/// collaboration itself to hold an ability the caller does not.
const PARTNER_ACCOUNT: &str = "210987654321";

/// What each `MemberAbility` lets its holder do, as a refusal about a membership that lacks it
/// names the action. One entry per member of the model's catalog
/// (`smithy_query(query="shape",shape="MemberAbility")`: CAN_QUERY | CAN_RECEIVE_RESULTS |
/// CAN_RUN_JOB | CAN_EXPORT_QUERY_ANALYSIS_LOG), so a row for an ability missing from this
/// table does not compile away silently.
fn action_of(ability: &str) -> &'static str {
    match ability {
        "CAN_QUERY" => "run queries",
        "CAN_RECEIVE_RESULTS" => "receive results",
        "CAN_RUN_JOB" => "run jobs",
        "CAN_EXPORT_QUERY_ANALYSIS_LOG" => "request query analysis logs",
        other => panic!("no action phrase for the ability {other:?}"),
    }
}

/// The message the rule prescribes for a membership that holds no `ability`.
fn member_ability_denial(membership_id: &str, collaboration_id: &str, ability: &str) -> String {
    format!(
        "Membership '{membership_id}' in collaboration '{collaboration_id}' does not have \
         permission to {}. Please add the {ability} member ability and try again.",
        action_of(ability)
    )
}

/// One operation this service gates on a member ability: how to call it and which ability it
/// requires.
struct AbilityGatedCall {
    operation: &'static str,
    ability: &'static str,
    method: &'static str,
    /// The path for a membership id.
    path: fn(&str) -> String,
    /// The body the operation takes, when it takes one.
    body: fn(&str) -> Option<Value>,
    /// Whether the collaboration has to declare a PARTNER holding the row's ability: an
    /// operation whose whole collaboration must hold the ability is refused about the
    /// collaboration before the caller's own grant is read.
    partner_holds_the_ability: bool,
}

fn ability_gated_calls() -> Vec<AbilityGatedCall> {
    vec![
        AbilityGatedCall {
            operation: "StartProtectedQuery",
            ability: "CAN_QUERY",
            method: "POST",
            path: |membership| format!("/memberships/{membership}/protectedQueries"),
            body: |_| {
                Some(json!({
                    "type": "SQL",
                    "sqlParameters": { "queryString": "SELECT COUNT(*) FROM orders" },
                }))
            },
            partner_holds_the_ability: false,
        },
        AbilityGatedCall {
            operation: "CreateIntermediateTable",
            ability: "CAN_QUERY",
            method: "POST",
            path: |membership| format!("/memberships/{membership}/intermediateTables"),
            body: |_| {
                Some(json!({
                    "name": "denied_table",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                }))
            },
            partner_holds_the_ability: false,
        },
        AbilityGatedCall {
            operation: "DeleteIntermediateTable",
            ability: "CAN_QUERY",
            method: "DELETE",
            path: |membership| {
                format!("/memberships/{membership}/intermediateTables/{ABSENT_UUID}")
            },
            body: |_| None,
            partner_holds_the_ability: false,
        },
        AbilityGatedCall {
            operation: "CreateIntermediateTableAnalysisRule",
            ability: "CAN_QUERY",
            method: "POST",
            path: |membership| {
                format!("/memberships/{membership}/intermediateTables/{ABSENT_UUID}/analysisRule")
            },
            body: |_| {
                Some(json!({
                    "analysisRuleType": "CUSTOM",
                    "analysisRulePolicy": { "v1": { "custom": {} } },
                }))
            },
            partner_holds_the_ability: false,
        },
        AbilityGatedCall {
            operation: "StartAnalysisLogExport",
            ability: "CAN_EXPORT_QUERY_ANALYSIS_LOG",
            method: "POST",
            path: |membership| format!("/memberships/{membership}/analysislogexports"),
            body: |_| {
                Some(json!({
                    "analysisId": ABSENT_UUID,
                    "analysisType": "PROTECTED_QUERY",
                    "resultConfiguration": {
                        "outputConfiguration": { "s3": { "bucket": "analysis-logs" } }
                    },
                }))
            },
            partner_holds_the_ability: false,
        },
        AbilityGatedCall {
            operation: "StartProtectedJob",
            ability: "CAN_RUN_JOB",
            method: "POST",
            path: |membership| format!("/memberships/{membership}/protectedJobs"),
            body: |membership| {
                Some(json!({
                    "type": "PYSPARK",
                    "jobParameters": {
                        "analysisTemplateArn": format!(
                            "arn:aws:cleanrooms:{REGION}:{}:membership/{membership}/analysistemplate/{ABSENT_UUID}",
                            account_id()
                        )
                    },
                }))
            },
            // "Jobs are an ability of the collaboration itself": one no member holds
            // CAN_RUN_JOB in is refused about the collaboration, before this caller's own
            // grant is read, so the partner carries that ability here.
            partner_holds_the_ability: true,
        },
    ]
}

/// Create a collaboration whose creator (this account) holds every declared ability but
/// `without`, join it, and answer `(collaboration id, membership id)`.
async fn join_without(
    emulator: &Emulator,
    name: &str,
    without: &str,
    partner_abilities: &[&str],
) -> (String, String) {
    let granted: Vec<&str> = ALL_MEMBER_ABILITIES
        .iter()
        .copied()
        .filter(|ability| *ability != without)
        .collect();
    let members = if partner_abilities.is_empty() {
        json!([])
    } else {
        json!([{
            "accountId": PARTNER_ACCOUNT,
            "memberAbilities": partner_abilities,
            "displayName": "partner",
        }])
    };
    let (status, created) = emulator
        .create_collaboration(json!({
            "name": name,
            "creatorDisplayName": "creator",
            "creatorMemberAbilities": granted,
            "members": members,
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateCollaboration must succeed, got {status} with {created}"
    );
    let collaboration_id = created["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no collaboration.id in {created}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateMembership must succeed, got {status} with {joined}"
    );
    let membership_id = joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no membership.id in {joined}"))
        .to_string();

    (collaboration_id, membership_id)
}

#[tokio::test]
async fn every_member_ability_denial_names_the_membership_the_collaboration_and_the_ability() {
    for (row, call) in ability_gated_calls().into_iter().enumerate() {
        let label = format!("{} without {}", call.operation, call.ability);
        let emulator = Emulator::new();
        let partner: &[&str] = if call.partner_holds_the_ability {
            &[call.ability]
        } else {
            &[]
        };
        let (collaboration_id, membership_id) =
            join_without(&emulator, &format!("ability-gate-{row}"), call.ability, partner).await;

        let (status, body) = emulator
            .call(
                call.method,
                &(call.path)(&membership_id),
                (call.body)(&membership_id),
            )
            .await;
        assert_eq!(
            status, 403,
            "case {label:?}: expected 403, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "AccessDeniedException",
            "case {label:?}: expected AccessDeniedException, got {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            member_ability_denial(&membership_id, &collaboration_id, call.ability),
            "case {label:?}: expected the member-ability wording, got {message:?}"
        );
        assert!(
            !message.contains("is not authorized to perform"),
            "case {label:?}: a member-ability denial must not carry the IAM-policy wording, \
             got {message:?}"
        );
        assert_eq!(
            body["reason"].as_str(),
            Some("INSUFFICIENT_PERMISSIONS"),
            "case {label:?}: expected the modelled reason, got {:?}",
            body["reason"]
        );
    }
}

#[tokio::test]
async fn the_granted_ability_is_not_refused() {
    // The control: the same calls, from a membership the collaboration DID grant the ability
    // to, are not refused on the ability at all — so the wording above is about the grant and
    // not about the operation.
    for (row, call) in ability_gated_calls().into_iter().enumerate() {
        let label = format!("{} holding {}", call.operation, call.ability);
        let emulator = Emulator::new();
        let partner: &[&str] = if call.partner_holds_the_ability {
            &[call.ability]
        } else {
            &[]
        };
        // Withhold an ability no row is gated on, so every row's own ability is granted.
        let (collaboration_id, membership_id) = join_without(
            &emulator,
            &format!("ability-held-{row}"),
            "CAN_RECEIVE_RESULTS",
            partner,
        )
        .await;

        let (status, body) = emulator
            .call(
                call.method,
                &(call.path)(&membership_id),
                (call.body)(&membership_id),
            )
            .await;
        let message = error_message(&body);
        assert_ne!(
            message,
            member_ability_denial(&membership_id, &collaboration_id, call.ability),
            "case {label:?}: a granted ability must not be refused, got {status} with {body}"
        );
    }
}
