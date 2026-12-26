// SPDX-License-Identifier: CC0-1.0

//! The `code` a Clean Rooms partial-success batch read puts on a per-item error row.
//!
//! The rule under test: a batched read answers HTTP 200 and splits its answer into the
//! items that resolved and one error row per item that did not, and the row's free-form
//! `code` member carries the HTTP STATUS of the refusal the single read of that same item
//! would have answered, written in decimal — so an item that resolves to nothing carries
//! `404`, the status the model binds to `ResourceNotFoundException`, and never a symbolic
//! name of the emulator's internal condition. The row's `arn` and `message` are the
//! variable parts, taken from the request and from the store.
//!
//! The table's rows differ along what the rule generalises over: how many items one
//! request names (one, several, and the model's maximum of ten), their order, the mix of
//! items that resolve and items that do not, and the WAYS an item can resolve to nothing
//! (an id nothing ever minted, an id that was minted and then deleted, a template of
//! another collaboration, a held template addressed under another membership segment) —
//! so the recorded single-miss case is one row among many. Each row's expected code is read
//! off the single read of the same item rather than restated, so the two cannot drift.
//!
//! Requests go over the wire through the same `MultiServiceRouter` the production router
//! uses.

use serde_json::{json, Value};

use super::cleanrooms_analysis_templates::{create_analysis_template, membership_id};
use super::cleanrooms_collaboration_lifecycle::{account_id, Emulator, REGION};

/// Analysis template ARNs in the model's `AnalysisTemplateArn` form (pattern
/// `^arn:aws[-a-z]*:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:membership/[\d\w-]+/
/// analysistemplate/[\d\w-]+$`), for a membership segment and a template id.
fn template_arn(membership: &str, template: &str) -> String {
    format!(
        "arn:aws:cleanrooms:{REGION}:{}:membership/{membership}/analysistemplate/{template}",
        account_id()
    )
}

/// An ARN as ONE URI path segment, for the `@httpLabel`-bound `analysisTemplateArn`: only
/// `/` is escaped, since RFC 3986 lets a path segment carry `:` unescaped.
fn label(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// `GET /collaborations/{collaborationIdentifier}/analysistemplates/{analysisTemplateArn}`
/// — the SINGLE read of one batch item, whose refusal status the batch row reports.
async fn get_collaboration_analysis_template(
    emulator: &Emulator,
    collaboration: &str,
    template_arn: &str,
) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!(
                "/collaborations/{collaboration}/analysistemplates/{}",
                label(template_arn)
            ),
            None,
        )
        .await
}

/// `POST /collaborations/{collaborationIdentifier}/batch-analysistemplates`.
async fn batch_get_collaboration_analysis_templates(
    emulator: &Emulator,
    collaboration: &str,
    arns: &[String],
) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/collaborations/{collaboration}/batch-analysistemplates"),
            Some(json!({ "analysisTemplateArns": arns })),
        )
        .await
}

/// The collaboration a membership belongs to, as the membership itself reports it.
async fn collaboration_of(emulator: &Emulator, membership: &str) -> String {
    let (status, body) = emulator.get_membership(membership).await;
    assert_eq!(
        status, 200,
        "setup: expected GetMembership 200 for {membership}, got {status} with {body}"
    );
    body["membership"]["collaborationId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no membership.collaborationId in {body}"))
        .to_string()
}

/// A template under `membership`, answering its ARN.
async fn template_of(emulator: &Emulator, membership: &str, name: &str) -> String {
    let (status, created) = create_analysis_template(
        emulator,
        membership,
        json!({
            "name": name,
            "format": "SQL",
            "source": { "text": format!("SELECT id FROM {name}") },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateAnalysisTemplate 200, got {status} with {created}"
    );
    created["analysisTemplate"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no analysisTemplate.arn in {created}"))
        .to_string()
}

/// One row of the table: what one request names, and which of those items the answer must
/// report as templates and which as error rows, each in the order the request names them.
struct BatchCase {
    case: String,
    requested: Vec<String>,
    found: Vec<String>,
    missing: Vec<String>,
}

/// The `arn` of every row of one of the answer's two lists, in the order it carries them.
fn arns_of(rows: &Value) -> Vec<String> {
    rows.as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["arn"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_batch_error_row_reports_the_http_status_of_the_items_own_refusal() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "batch-item-codes-collab").await;
    let other_membership = membership_id(&emulator, "batch-item-codes-collab-other").await;
    let collaboration = collaboration_of(&emulator, &membership).await;

    let first = template_of(&emulator, &membership, "batch_codes_first").await;
    let second = template_of(&emulator, &membership, "batch_codes_second").await;
    let third = template_of(&emulator, &membership, "batch_codes_third").await;
    let elsewhere = template_of(&emulator, &other_membership, "batch_codes_elsewhere").await;

    // An ARN that WAS minted here and whose template is then deleted, so the ARN is of the
    // exact form this service hands out and still addresses nothing.
    let removed = template_of(&emulator, &membership, "batch_codes_removed").await;
    let removed_id = removed.rsplit('/').next().unwrap_or_default().to_string();
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/memberships/{membership}/analysistemplates/{removed_id}"),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "setup: expected DeleteAnalysisTemplate 204, got {status} with {body}"
    );

    // Ids in the model's `AnalysisTemplateIdentifier` form that no create minted, and the
    // first held template's id under ANOTHER membership segment.
    let unminted = |suffix: &str| {
        template_arn(
            &membership,
            &format!("11111111-1111-4111-8111-1111111111{suffix}"),
        )
    };
    let wrong_membership = template_arn(
        &other_membership,
        first.rsplit('/').next().unwrap_or_default(),
    );

    let held = vec![first.clone(), second.clone(), third.clone()];
    let every_miss = vec![
        unminted("00"),
        removed.clone(),
        elsewhere.clone(),
        wrong_membership.clone(),
    ];
    // Ten items, the maximum `analysisTemplateArns` accepts (len 1..10): the three held
    // templates, every way of missing, and three further unminted ids.
    let mut ten = held.clone();
    ten.extend(every_miss.iter().cloned());
    for suffix in ["01", "02", "03"] {
        ten.push(unminted(suffix));
    }

    let mut rows = vec![
        BatchCase {
            case: "one item that resolves".to_string(),
            requested: vec![second.clone()],
            found: vec![second.clone()],
            missing: vec![],
        },
        BatchCase {
            case: "every held item".to_string(),
            requested: held.clone(),
            found: held.clone(),
            missing: vec![],
        },
        BatchCase {
            case: "a held item after a missing one".to_string(),
            requested: vec![unminted("00"), first.clone()],
            found: vec![first.clone()],
            missing: vec![unminted("00")],
        },
        BatchCase {
            case: "every way an item resolves to nothing".to_string(),
            requested: every_miss.clone(),
            found: vec![],
            missing: every_miss.clone(),
        },
        BatchCase {
            case: "the maximum of ten items".to_string(),
            requested: ten.clone(),
            found: held.clone(),
            missing: ten[3..].to_vec(),
        },
    ];
    // Each way of missing on its own, so no row's code depends on the company it keeps.
    for miss in &every_miss {
        rows.push(BatchCase {
            case: format!("the single missing item {miss}"),
            requested: vec![miss.clone()],
            found: vec![],
            missing: vec![miss.clone()],
        });
    }

    for BatchCase {
        case,
        requested,
        found,
        missing,
    } in &rows
    {
        let (status, answer) =
            batch_get_collaboration_analysis_templates(&emulator, &collaboration, requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {answer}"
        );
        assert_eq!(
            &arns_of(&answer["collaborationAnalysisTemplates"]),
            found,
            "case {case:?}: expected the templates {found:?}, got {answer}"
        );
        assert_eq!(
            &arns_of(&answer["errors"]),
            missing,
            "case {case:?}: expected error rows for {missing:?}, got {answer}"
        );
        // Every requested item is answered exactly once, as one row or the other.
        assert_eq!(
            found.len() + missing.len(),
            requested.len(),
            "case {case:?}: expected every requested item answered once, got {answer}"
        );

        for (index, arn) in missing.iter().enumerate() {
            let row = &answer["errors"][index];
            let code = row["code"].as_str().unwrap_or_default();

            // The status the single read of the same item answers — the one the row's code
            // reports, read off that read rather than restated here.
            let (refused_status, refused) =
                get_collaboration_analysis_template(&emulator, &collaboration, arn).await;
            assert_eq!(
                refused_status, 404,
                "case {case:?}: the single read of {arn} answered {refused_status} with {refused}"
            );
            assert_eq!(
                code,
                refused_status.to_string(),
                "case {case:?}: expected the code {refused_status} for {arn}, got {code:?} in {row}"
            );
            assert!(
                !code.is_empty() && code.chars().all(|c| c.is_ascii_digit()),
                "case {case:?}: expected the status digits for {arn}, got {code:?} in {row}"
            );

            // The variable parts are the request's item and the store's scope, in the
            // sentence the single read states the same lookup failure in.
            assert_eq!(
                row["arn"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: expected the requested arn {arn}, got {row}"
            );
            let expected_message = format!(
                "No analysis template found with ARN {arn} for collaboration {collaboration}"
            );
            assert_eq!(
                row["message"].as_str(),
                Some(expected_message.as_str()),
                "case {case:?}: expected {expected_message:?} for {arn}, got {row}"
            );
        }
    }

    // The batched reads changed nothing: every held template still reads back, and the one
    // this test deleted is still gone.
    for arn in &held {
        let (status, single) =
            get_collaboration_analysis_template(&emulator, &collaboration, arn).await;
        assert_eq!(
            status, 200,
            "the template {arn} must survive every batched read, got {status} with {single}"
        );
    }
    let (status, single) =
        get_collaboration_analysis_template(&emulator, &collaboration, &removed).await;
    assert_eq!(
        status, 404,
        "the deleted template {removed} must stay deleted, got {status} with {single}"
    );
}
