// SPDX-License-Identifier: CC0-1.0

//! What a refusal of this service carries AROUND its sentence: nothing at all.
//!
//! THE RULE UNDER TEST: the JSON body of a refused call carries, in `message`, the sentence the
//! service itself words for the condition and nothing after it. The parenthetical a Java client
//! prints when it renders its exception — the service it called, the status of the answer, the
//! id the answer named its request by, and how many attempts the call took — is assembled by
//! that CLIENT from the response's status line and its `x-amzn-requestid` header, so it is no
//! part of what this service serializes: a body carrying it would make the client print it
//! twice, would break any client matching the sentence, and would give one condition a
//! different body on every call. The id of the request is reported in the header this protocol
//! names a request in, fresh per call, and nowhere else.
//!
//! The rows span what the rule generalises over: the error class and its modelled status (400,
//! 402, 403, 404, 409 — `smithy_query(query="shape",shape="ValidationException,
//! ServiceQuotaExceededException,AccessDeniedException,ResourceNotFoundException,
//! ConflictException")`), the operation that answers it (every operation that resolves a
//! monitor, both creates that take a scope reference, all three scope-resource operations, the
//! listings and the query plane), the HTTP method, whether the condition is decided by a
//! handler of this service or at the request boundary, whether the sentence carries anything
//! built from the request, and the Region the request is signed for.
//!
//! The second suite pins the half one refusal cannot show: two refusals of ONE condition carry
//! the same body byte for byte, which is only true because nothing per-call is written into the
//! words.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{
    assert_no_client_envelope, client_token, extra_region, targets, Answer, Emulator, ACCOUNT_ID,
    REGION, SIGNING_NAME,
};

/// The ARN resource type of a monitor, and of a PERFORMANCE monitor
/// (`state::MONITOR_RESOURCE`, `state::PERFORMANCE_MONITOR_RESOURCE`).
const MONITOR_RESOURCE: &str = "monitor";
const PERFORMANCE_MONITOR_RESOURCE: &str = "performancemonitor";

/// How a monitor is reported missing by the operations that READ or REMOVE one they resolve by
/// name, and by the one that resolves it by ARN: the fixed prefix, the ARN the monitor would
/// carry, and the fixed close.
fn monitor_absent(region: &str, resource_type: &str, name: &str) -> String {
    format!("Monitor [arn:aws:{SIGNING_NAME}:{region}:{ACCOUNT_ID}:{resource_type}/{name}] doesn't exist")
}

/// How the UPDATE of a monitor reports the same absence: a wholly fixed sentence, naming no
/// ARN, no name and no Region (`state::updated_monitor_not_found`).
const UPDATED_MONITOR_ABSENT: &str = "monitor doesn't exist";

/// How a PERFORMANCE monitor is reported missing: this family's own sentence, over the ARN the
/// monitor would carry.
fn performance_monitor_absent(region: &str, name: &str) -> String {
    format!(
        "Monitor [arn:aws:{SIGNING_NAME}:{region}:{ACCOUNT_ID}:{PERFORMANCE_MONITOR_RESOURCE}/\
         {name}] does not exist"
    )
}

/// The sentence a create is refused with when the scope its body refers to resolves to
/// nothing.
const SCOPE_REFERENCE_DENIED: &str = "scope supplied doesn't exist";

/// The sentence a scope-resource request is refused with when the identifier it addresses the
/// scope by could be no ARN this service ever minted.
const SCOPE_ARN_NOT_VALID: &str = "The provided Scope ARN is not valid";

/// A `PerformanceMonitorTarget` for the `index`-th VPC: the one target type the model
/// declares, and an `identifier` inside its 20..128 length
/// (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
fn vpc_target(index: usize) -> Value {
    json!({
        "type": "AWS::EC2::VPC",
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// A `scopeArn` of the form this service mints, naming a scope no store of this suite holds.
fn absent_scope_arn(scope_id: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:scope/{scope_id}")
}

/// Assert `answer` is the refusal the rule prescribes — the status and class the model declares
/// for the condition, the sentence as its WHOLE message, and no client rendering anywhere in
/// the body — and report the id it names its request by so a caller can compare two refusals.
fn assert_sentence_alone(case: &str, answer: &Answer, status: u16, class: &str, sentence: &str) -> String {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        class,
        "case {case:?}: expected the class {class:?}, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert!(
        ::service_common::query_error_envelope::is_request_id(&answer.request_id),
        "case {case:?}: the answer must name its request in the header AWS reports it in, got \
         {:?}",
        answer.request_id
    );
    assert_eq!(
        answer.text("message"),
        sentence,
        "case {case:?}: expected {sentence:?}, got {:?}",
        answer.text("message")
    );
    // Not only the message: nothing anywhere in the body renders the call, and the id this
    // answer names its request by is in the header alone.
    let rendered = answer.body.to_string();
    assert_no_client_envelope(case, &rendered);
    assert!(
        !rendered.contains(&answer.request_id),
        "case {case:?}: the id of the call belongs to the header alone, got {rendered}"
    );
    answer.request_id.clone()
}

/// One row of the table: the call that is refused, and the answer the rule requires of it.
struct RefusalRow {
    /// What this row varies, named in every assertion.
    case: String,
    status: u16,
    /// The error class the model declares for this condition, as the protocol renders it.
    class: &'static str,
    sentence: String,
    answer: Answer,
}

/// THE RULE: every refusal of this service answers its sentence and nothing after it.
#[tokio::test]
async fn no_refusal_carries_the_clients_own_exception_rendering() {
    let emulator = Emulator::new();
    // A live scope and a live monitor, so a refusal below is about the identifier the row
    // names rather than about an empty store.
    let live_scope = emulator.scope_for_monitors().await;
    let held = emulator
        .create_monitor(json!({
            "monitorName": "surfaced-probe-held",
            "scopeArn": live_scope,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-held" }],
            "clientToken": client_token(51),
        }))
        .await;
    assert_eq!(
        held.status, 200,
        "the held monitor must be created: got {} with body {}",
        held.status, held.body
    );

    // Identifiers of the modelled form that no store of this suite holds.
    let absent = "surfaced-probe-absent";
    let absent_scope = absent_scope_arn("00000000-0000-4000-8000-0000000000ff");
    let unheld_scope = "00000000-0000-4000-8000-0000000000fd";
    let unheld_performance_monitor = "surfaced-probe-absent-perf";
    let monitor_body = |name: &str, scope: &str| {
        json!({
            "monitorName": name,
            "scopeArn": scope,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-row" }],
        })
    };

    let mut rows: Vec<RefusalRow> = vec![
        RefusalRow {
            case: "GetMonitor on a name the store holds nothing under".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, MONITOR_RESOURCE, absent),
            answer: emulator.get_monitor(absent).await,
        },
        RefusalRow {
            case: "DeleteMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, MONITOR_RESOURCE, absent),
            answer: emulator.delete_monitor(absent).await,
        },
        RefusalRow {
            case: "UpdateMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: UPDATED_MONITOR_ABSENT.to_string(),
            answer: emulator
                .update_monitor(absent, json!({ "clientToken": client_token(52) }))
                .await,
        },
        RefusalRow {
            case: "GetMonitorScopeSuggestions on an ARN naming that same monitor".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, MONITOR_RESOURCE, absent),
            answer: emulator
                .monitor_scope_suggestions(&format!(
                    "?monitorArn={}",
                    crate::scope_monitor_lifecycle::query_encoded(&format!(
                        "arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:{MONITOR_RESOURCE}/{absent}"
                    ))
                ))
                .await,
        },
        RefusalRow {
            case: "CreateMonitor naming a scope nothing resolves".to_string(),
            status: 403,
            class: "AccessDeniedException",
            sentence: SCOPE_REFERENCE_DENIED.to_string(),
            answer: emulator
                .create_monitor(monitor_body("surfaced-unparented", &absent_scope))
                .await,
        },
        RefusalRow {
            case: "CreatePerformanceMonitor naming a scope nothing resolves".to_string(),
            status: 403,
            class: "AccessDeniedException",
            sentence: SCOPE_REFERENCE_DENIED.to_string(),
            answer: emulator
                .create_performance_monitor(json!({
                    "monitorName": "surfaced-unparented-perf",
                    "targets": [vpc_target(2)],
                    "scopeArn": absent_scope,
                }))
                .await,
        },
        RefusalRow {
            case: "GetScope on a well-formed id the store holds nothing under".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: format!(
                "There's no scope with ARN: \
                 [arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:scope/{unheld_scope}]"
            ),
            answer: emulator.get_scope(unheld_scope).await,
        },
        RefusalRow {
            case: "GetPerformanceMonitor on a name the store holds nothing under".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: performance_monitor_absent(REGION, unheld_performance_monitor),
            answer: emulator
                .call(
                    "GET",
                    &format!("/performance-monitors/{unheld_performance_monitor}"),
                    None,
                )
                .await,
        },
        RefusalRow {
            case: "DeletePerformanceMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: performance_monitor_absent(REGION, unheld_performance_monitor),
            answer: emulator
                .call(
                    "DELETE",
                    &format!("/performance-monitors/{unheld_performance_monitor}"),
                    None,
                )
                .await,
        },
        RefusalRow {
            case: "UpdatePerformanceMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: performance_monitor_absent(REGION, unheld_performance_monitor),
            answer: emulator
                .call(
                    "PATCH",
                    &format!("/performance-monitors/{unheld_performance_monitor}"),
                    Some(json!({ "targetsToAdd": [vpc_target(1)] })),
                )
                .await,
        },
        RefusalRow {
            case: "a workload-insights results read whose scopeId could be no identifier"
                .to_string(),
            status: 400,
            class: "ValidationException",
            // The QUERY interface words an unacceptable `scopeId` after the MEMBER the request
            // carried it on, where the scope control plane words it as the ARN it addresses.
            sentence: crate::wire_status_and_error_classes::SCOPE_ID_NOT_VALID.to_string(),
            answer: emulator
                .call(
                    "GET",
                    "/workloadInsights/not-a-scope-identifier/topContributorsQueries/\
                     00000000-0000-4000-9000-000000000001/results",
                    None,
                )
                .await,
        },
        RefusalRow {
            case: "a workload-insights start under a scope nothing resolves".to_string(),
            status: 400,
            class: "ValidationException",
            sentence: "Specified scope does not exist.".to_string(),
            answer: emulator
                .call(
                    "POST",
                    &format!("/workloadInsights/{unheld_scope}/topContributorsQueries"),
                    Some(json!({
                        "startTime": "2026-01-01T00:00:00Z",
                        "endTime": "2026-01-01T01:00:00Z",
                        "metricName": "TIMEOUTS",
                        "destinationCategory": "INTRA_AZ",
                    })),
                )
                .await,
        },
        RefusalRow {
            case: "a listing resuming from a cursor this service never issued".to_string(),
            status: 400,
            class: "ValidationException",
            sentence: "NextToken provided isn't valid.".to_string(),
            answer: emulator.list_monitors("?nextToken=zzzz").await,
        },
        RefusalRow {
            case: "a page size past the declared maximum, raised at the request boundary"
                .to_string(),
            status: 400,
            class: "ValidationException",
            sentence: "1 validation error detected: Value '26' at 'maxResults' failed to satisfy \
                       constraint: Member must have value less than or equal to 25"
                .to_string(),
            answer: emulator.list_monitors("?maxResults=26").await,
        },
        RefusalRow {
            case: "a second scope slot in the Region".to_string(),
            status: 402,
            class: "ServiceQuotaExceededException",
            // `state::SCOPE_QUOTA` is one scope per account and Region.
            sentence: format!(
                "Maximum limit of [1] for resource [scope] exceeded for account [{ACCOUNT_ID}]."
            ),
            answer: emulator
                .create_scope(json!({
                    "targets": targets(&[("123456789012", REGION)]),
                    "clientToken": client_token(62),
                }))
                .await,
        },
        RefusalRow {
            case: "a monitor name the store already holds".to_string(),
            status: 409,
            class: "ConflictException",
            sentence: "Cannot create a monitor which already exists".to_string(),
            answer: emulator
                .create_monitor(monitor_body("surfaced-probe-held", &live_scope))
                .await,
        },
    ];

    // The scope-resource operations, over two identifiers that could be no scope ARN this
    // service ever minted — the catalog of malformed forms the wire suite spans that class
    // with, so one table of forms serves both suites.
    for (fault, scope_id) in crate::wire_status_and_error_classes::MALFORMED_SCOPE_IDS
        .iter()
        .take(2)
    {
        rows.extend([
            RefusalRow {
                case: format!("GetScope / {fault}"),
                status: 400,
                class: "ValidationException",
                sentence: SCOPE_ARN_NOT_VALID.to_string(),
                answer: emulator.get_scope(scope_id).await,
            },
            RefusalRow {
                case: format!("DeleteScope / {fault}"),
                status: 400,
                class: "ValidationException",
                sentence: SCOPE_ARN_NOT_VALID.to_string(),
                answer: emulator.delete_scope(scope_id).await,
            },
            RefusalRow {
                case: format!("UpdateScope / {fault}"),
                status: 400,
                class: "ValidationException",
                sentence: SCOPE_ARN_NOT_VALID.to_string(),
                answer: emulator.update_scope(scope_id, json!({})).await,
            },
        ]);
    }

    // The same conditions under a request signed for ANOTHER Region: the sentence's ARN is
    // built from the Region the request was signed for, and nothing else about the answer
    // changes.
    let elsewhere = extra_region(5);
    let abroad = Emulator::new_in(elsewhere);
    rows.push(RefusalRow {
        case: format!("GetMonitor signed for {elsewhere}"),
        status: 404,
        class: "ResourceNotFoundException",
        sentence: monitor_absent(elsewhere, MONITOR_RESOURCE, absent),
        answer: abroad.get_monitor(absent).await,
    });
    rows.push(RefusalRow {
        case: format!("UpdateMonitor signed for {elsewhere}"),
        status: 404,
        class: "ResourceNotFoundException",
        sentence: UPDATED_MONITOR_ABSENT.to_string(),
        answer: abroad
            .update_monitor(absent, json!({ "clientToken": client_token(53) }))
            .await,
    });
    rows.push(RefusalRow {
        case: format!("GetScope signed for {elsewhere}"),
        status: 400,
        class: "ValidationException",
        sentence: SCOPE_ARN_NOT_VALID.to_string(),
        answer: abroad.get_scope("not-a-scope-identifier").await,
    });

    let mut statuses: BTreeSet<u16> = BTreeSet::new();
    let mut ids: Vec<String> = Vec::new();
    for row in &rows {
        ids.push(assert_sentence_alone(
            &row.case,
            &row.answer,
            row.status,
            row.class,
            &row.sentence,
        ));
        statuses.insert(row.status);
    }

    // Every client-error status this service refuses with, so the table is not one class
    // repeated (`smithy_query` on the five client-error shapes this service declares).
    assert_eq!(
        statuses,
        BTreeSet::from([400u16, 402, 403, 404, 409]),
        "the rows must span the statuses this service refuses a client with, got {statuses:?}"
    );
    // Per REFUSAL, not per condition: no two of the answers above named one call.
    let distinct: BTreeSet<&String> = ids.iter().collect();
    assert_eq!(
        distinct.len(),
        ids.len(),
        "each refusal names its own call, got {ids:?}"
    );
}

/// THE RULE's consequence that one refusal cannot show: refusing ONE condition twice answers
/// one body byte for byte, while each answer names its own call in the header.
///
/// The rows differ along the condition (and so along the class and the status), so the
/// invariant is pinned for a condition a handler decides out of its own store, one it decides
/// about a reference in a body, one it decides about the form of the identifier it was
/// addressed by, and one the request boundary decides.
#[tokio::test]
async fn two_refusals_of_one_condition_carry_one_body_and_two_ids() {
    let emulator = Emulator::new();
    let absent = "surfaced-repeat-probe";
    let absent_scope = absent_scope_arn("00000000-0000-4000-8000-0000000000fe");

    // (case, the method, the URI, the body) for a condition refused three times below.
    let conditions: [(&str, &str, String, Option<Value>); 5] = [
        (
            "a monitor the store holds nothing under",
            "GET",
            format!("/monitors/{absent}"),
            None,
        ),
        (
            "an update of a monitor the store holds nothing under",
            "PATCH",
            format!("/monitors/{absent}"),
            Some(json!({})),
        ),
        (
            "a create naming a scope nothing resolves",
            "POST",
            "/monitors".to_string(),
            Some(json!({
                "monitorName": "surfaced-repeat-create",
                "scopeArn": absent_scope,
                "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-repeat" }],
            })),
        ),
        (
            "a scope addressed by an identifier that could be no ARN",
            "GET",
            "/scopes/not-a-scope-identifier".to_string(),
            None,
        ),
        (
            "a page size past the declared maximum",
            "GET",
            "/monitors?maxResults=26".to_string(),
            None,
        ),
    ];

    for (case, method, uri, body) in conditions {
        let mut ids: Vec<String> = Vec::new();
        let mut bodies: BTreeSet<String> = BTreeSet::new();
        for attempt in 0..3 {
            let row_case = format!("{case} / attempt {attempt}");
            let answer = emulator.call(method, &uri, body.clone()).await;
            assert!(
                (400..500).contains(&answer.status),
                "case {row_case:?}: expected a client error, got {} with body {}",
                answer.status,
                answer.body
            );
            assert_no_client_envelope(&row_case, &answer.body.to_string());
            bodies.insert(answer.body.to_string());
            ids.push(answer.request_id.clone());
        }
        assert_eq!(
            bodies.len(),
            1,
            "case {case:?}: three refusals of one condition carry one body, got {bodies:?}"
        );
        let distinct: BTreeSet<&String> = ids.iter().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case {case:?}: three refusals of one condition are three calls, so each names its \
             own, got {ids:?}"
        );
    }
}
