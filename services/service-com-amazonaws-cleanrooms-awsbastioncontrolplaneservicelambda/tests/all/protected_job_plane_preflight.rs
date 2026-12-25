// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a Clean Rooms protected-job request is checked against BEFORE the
//! job it addresses is resolved, and for the runtime configuration every protected job reports.
//!
//! Three rules are under test:
//!
//! 1. Jobs are an ability of the COLLABORATION. A protected-job operation addressed under a
//!    membership whose collaboration holds no member with the `CAN_RUN_JOB` ability is refused
//!    with `AccessDeniedException` (HTTP 403) naming that collaboration, before the job the
//!    request addresses is looked up — so an identifier that names no job is still answered with
//!    the denial, not with a missing resource.
//! 2. A job runs an analysis the collaboration HOLDS. `StartProtectedJob` resolves
//!    `jobParameters.analysisTemplateArn` in the membership's collaboration and refuses an ARN
//!    naming none of its templates with `ResourceNotFoundException` (HTTP 404), writing no job.
//! 3. A protected job's `jobParameters.parameters` is the runtime configuration map in effect —
//!    the one the start call named, and the EMPTY map where it named none — in the start
//!    response and in every later read of the same job.
//!
//! The tables vary what each rule generalises over: rule 1 over which abilities the
//! collaboration granted and to whom, over every protected-job operation and over whether the
//! addressed job exists; rule 2 over the form the unresolvable ARN takes (never created, a
//! template of another collaboration, a template since deleted); rule 3 over how many parameters
//! the call carried (none at all, an explicit empty map, one, several).
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production router
//! uses.

use serde_json::{json, Value};
use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use super::cleanrooms_collaboration_lifecycle::{account_id, error_code, error_message, Emulator};

/// An account that is not the caller's, for a member of a collaboration the caller does not
/// hold.
const OTHER_ACCOUNT: &str = "210987654321";

/// A well-formed `ProtectedJobIdentifier`/`AnalysisTemplateIdentifier` (model shape `UUID`) that
/// no call ever created, so only state decides the answer.
const ABSENT_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// The PySpark analysis the templates here hold. Nothing in this file waits for a run: the rules
/// under test are decided before a job is accepted and on what a read of it reports.
const ANALYSIS: &str = "def entrypoint(context):\n    return {\"results\": {}}\n";

/// A collaboration and the caller's membership in it.
struct Joined {
    membership_id: String,
    collaboration_id: String,
}

/// Create a collaboration whose creator holds `creator_abilities`, with `members` declared
/// beside it, and join it with the caller's membership.
async fn given_collaboration(
    emulator: &Emulator,
    name: &str,
    creator_abilities: &[&str],
    members: Value,
) -> Joined {
    let (status, collaboration) = emulator
        .create_collaboration(json!({
            "name": name,
            "creatorDisplayName": "job-plane-owner",
            "creatorMemberAbilities": creator_abilities,
            "members": members,
            "queryLogStatus": "DISABLED",
            "jobLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateCollaboration answered {status} with {collaboration}"
    );
    let collaboration_id = collaboration["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no collaboration.id in {collaboration}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "DISABLED",
            "jobLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateMembership answered {status} with {joined}"
    );
    Joined {
        membership_id: joined["membership"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("setup {name:?}: no membership.id in {joined}"))
            .to_string(),
        collaboration_id,
    }
}

/// Create a PySpark analysis template under `membership_id` and answer its ARN.
async fn given_analysis_template(emulator: &Emulator, membership_id: &str) -> String {
    let (status, created) = emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/analysistemplates"),
            Some(json!({
                "name": format!("analysis-{}", cleanrooms_state::new_uuid()),
                "format": "PYSPARK_1_0",
                "source": { "text": ANALYSIS },
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: CreateAnalysisTemplate answered {status} with {created}"
    );
    created["analysisTemplate"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("no analysisTemplate.arn in {created}"))
        .to_string()
}

/// An `AnalysisTemplateArn` under `membership_id` naming `template_id`, in the form the model's
/// `AnalysisTemplateArn` pattern declares.
fn analysis_template_arn(membership_id: &str, template_id: &str) -> String {
    format!(
        "arn:aws:cleanrooms:us-east-1:{}:membership/{membership_id}/analysistemplate/{template_id}",
        account_id()
    )
}

/// A `StartProtectedJob` body naming `template_arn`, carrying `parameters` when it is some map.
fn start_body(template_arn: &str, parameters: Option<&Value>) -> Value {
    let mut job_parameters = json!({ "analysisTemplateArn": template_arn });
    if let Some(parameters) = parameters {
        job_parameters["parameters"] = parameters.clone();
    }
    json!({ "type": "PYSPARK", "jobParameters": job_parameters })
}

/// One row of the collaboration-authorization table.
struct PlaneCase {
    label: &'static str,
    /// The abilities the collaboration's CREATOR — the caller — was granted.
    creator_abilities: &'static [&'static str],
    /// The members declared beside the creator.
    members: fn() -> Value,
    /// Whether the collaboration holds a member that can run jobs at all, which is what decides
    /// the denial.
    has_job_runner: bool,
}

fn plane_cases() -> Vec<PlaneCase> {
    vec![
        PlaneCase {
            label: "a collaboration whose one member can only query",
            creator_abilities: &["CAN_QUERY"],
            members: || json!([]),
            has_job_runner: false,
        },
        PlaneCase {
            label: "a collaboration whose one member can only receive results",
            creator_abilities: &["CAN_RECEIVE_RESULTS"],
            members: || json!([]),
            has_job_runner: false,
        },
        PlaneCase {
            label: "a collaboration granting every ability but CAN_RUN_JOB, to two members",
            creator_abilities: &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
            members: || {
                json!([{
                    "accountId": OTHER_ACCOUNT,
                    "displayName": "the receiver",
                    "memberAbilities": ["CAN_RECEIVE_RESULTS"],
                }])
            },
            has_job_runner: false,
        },
        PlaneCase {
            label: "a collaboration whose creator can run jobs",
            creator_abilities: &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
            members: || json!([]),
            has_job_runner: true,
        },
        PlaneCase {
            label: "a collaboration where ANOTHER member can run jobs",
            creator_abilities: &["CAN_QUERY"],
            members: || {
                json!([{
                    "accountId": OTHER_ACCOUNT,
                    "displayName": "the runner",
                    "memberAbilities": ["CAN_RUN_JOB"],
                }])
            },
            has_job_runner: true,
        },
    ]
}

/// RULE 1: every protected-job operation of a membership is refused with the modelled
/// `AccessDeniedException` when the collaboration behind that membership holds no member with
/// the `CAN_RUN_JOB` ability — before the job it addresses is resolved, so an identifier that
/// names no job is answered with that denial rather than as a missing resource. A collaboration
/// that holds such a member — whoever holds it — denies none of them.
#[tokio::test]
async fn the_protected_job_plane_is_denied_to_a_collaboration_with_no_job_runner() {
    for (index, case) in plane_cases().iter().enumerate() {
        let emulator = Emulator::new();
        let joined = given_collaboration(
            &emulator,
            &format!("job-plane-collab-{index}"),
            case.creator_abilities,
            (case.members)(),
        )
        .await;
        let membership_id = &joined.membership_id;
        let label = case.label;
        let expected = cleanrooms_state::no_job_runner_in_collaboration_message(
            &joined.collaboration_id,
        );

        // Every protected-job operation the model binds under a membership, each addressing a
        // job identifier nothing created: the request is decided on the collaboration, not on
        // the job.
        let requests: Vec<(&str, &str, String, Option<Value>)> = vec![
            (
                "GetProtectedJob",
                "GET",
                format!("/memberships/{membership_id}/protectedJobs/{ABSENT_UUID}"),
                None,
            ),
            (
                "ListProtectedJobs",
                "GET",
                format!("/memberships/{membership_id}/protectedJobs"),
                None,
            ),
            (
                "UpdateProtectedJob",
                "PATCH",
                format!("/memberships/{membership_id}/protectedJobs/{ABSENT_UUID}"),
                Some(json!({ "targetStatus": "CANCELLED" })),
            ),
            (
                "StartProtectedJob",
                "POST",
                format!("/memberships/{membership_id}/protectedJobs"),
                Some(start_body(
                    &analysis_template_arn(membership_id, ABSENT_UUID),
                    None,
                )),
            ),
        ];

        for (operation, method, path, body) in requests {
            let (status, error_type, answered) = emulator
                .call_with_error_type(method, &path, body)
                .await;
            if case.has_job_runner {
                // The plane is OPEN: whatever this request is answered with, it is not the
                // refusal that names the collaboration. (A start may still be denied by the
                // CALLER's own grant, which the next test pins.)
                assert_ne!(
                    error_message(&answered),
                    expected,
                    "case {label:?}/{operation}: a collaboration with a job runner denies no \
                     protected-job request for want of one, got {status}: {answered}"
                );
                continue;
            }
            assert_eq!(
                status, 403,
                "case {label:?}/{operation}: expected HTTP 403, got {status}: {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "AccessDeniedException",
                "case {label:?}/{operation}: unexpected error code: {answered}"
            );
            assert_eq!(
                error_type.rsplit(['#', ':']).next().unwrap_or_default(),
                "AccessDeniedException",
                "case {label:?}/{operation}: unexpected x-amzn-errortype {error_type:?}"
            );
            assert_eq!(
                error_message(&answered),
                expected,
                "case {label:?}/{operation}: expected {expected:?}, got {answered}"
            );
        }
    }
}

/// RULE 1, continued: the denial is about the COLLABORATION and not about the caller. In a
/// collaboration where another member can run jobs, the caller's own reads and listings are
/// served, and only the start — which the caller's own `CAN_RUN_JOB` ability decides — is
/// denied, with the member-ability sentence that names the caller's own membership instead.
#[tokio::test]
async fn a_caller_without_the_ability_is_denied_by_its_own_grant_not_by_the_collaboration() {
    let emulator = Emulator::new();
    let joined = given_collaboration(
        &emulator,
        "job-plane-other-runner",
        &["CAN_QUERY"],
        json!([{
            "accountId": OTHER_ACCOUNT,
            "displayName": "the runner",
            "memberAbilities": ["CAN_RUN_JOB"],
        }]),
    )
    .await;
    let membership_id = &joined.membership_id;

    // The read of a job nothing created is the missing resource it is.
    let (status, answered) = emulator
        .call(
            "GET",
            &format!("/memberships/{membership_id}/protectedJobs/{ABSENT_UUID}"),
            None,
        )
        .await;
    assert_eq!(
        status, 404,
        "a collaboration with a job runner serves this read, got {status}: {answered}"
    );
    assert_eq!(
        error_message(&answered),
        cleanrooms_state::protected_job_not_found_message(ABSENT_UUID),
        "expected the missing-job sentence, got {answered}"
    );

    // The listing is served, and empty.
    let (status, listed) = emulator
        .call(
            "GET",
            &format!("/memberships/{membership_id}/protectedJobs"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "a collaboration with a job runner serves this listing, got {status}: {listed}"
    );
    assert_eq!(
        listed["protectedJobs"].as_array().map(Vec::len),
        Some(0),
        "nothing was started, so the listing is empty, got {listed}"
    );

    // The start is denied by the caller's own grant.
    let (status, answered) = emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/protectedJobs"),
            Some(start_body(
                &analysis_template_arn(membership_id, ABSENT_UUID),
                None,
            )),
        )
        .await;
    assert_eq!(
        status, 403,
        "a caller without CAN_RUN_JOB starts nothing, got {status}: {answered}"
    );
    assert_eq!(
        error_message(&answered),
        cleanrooms_state::member_ability_denied_message(
            membership_id,
            &joined.collaboration_id,
            cleanrooms_state::ABILITY_CAN_RUN_JOB
        ),
        "the denial must name the membership, its collaboration and the ability to add, got \
         {answered}"
    );
}

/// RULE 2: a start whose `jobParameters.analysisTemplateArn` names no analysis template of the
/// membership's collaboration is refused as a missing resource, naming the ARN it could not
/// resolve and the collaboration it looked in — and writes no job, so the membership lists
/// none afterwards. A start naming a template that collaboration does hold is accepted.
///
/// The rows vary the form the unresolvable ARN takes: one nothing ever created, one naming a
/// template of ANOTHER collaboration, and one naming a template that has since been deleted.
#[tokio::test]
async fn start_protected_job_resolves_its_analysis_template_in_the_collaboration() {
    let emulator = Emulator::new();
    let joined = given_collaboration(
        &emulator,
        "job-template-collab",
        &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
        json!([]),
    )
    .await;
    let membership_id = joined.membership_id.clone();

    // A template of a DIFFERENT collaboration, which this one does not hold.
    let elsewhere = given_collaboration(
        &emulator,
        "job-template-other-collab",
        &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
        json!([]),
    )
    .await;
    let elsewhere_arn = given_analysis_template(&emulator, &elsewhere.membership_id).await;

    // A template of this collaboration that is then deleted.
    let deleted_arn = given_analysis_template(&emulator, &membership_id).await;
    let deleted_id = deleted_arn
        .rsplit('/')
        .next()
        .expect("the template id of the ARN")
        .to_string();
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/memberships/{membership_id}/analysistemplates/{deleted_id}"),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "setup: DeleteAnalysisTemplate answered {status} with {body}"
    );

    let rows: Vec<(&str, String)> = vec![
        (
            "an analysis template id nothing created",
            analysis_template_arn(&membership_id, ABSENT_UUID),
        ),
        (
            "a template of another collaboration",
            elsewhere_arn.clone(),
        ),
        ("a template that has been deleted", deleted_arn.clone()),
    ];

    for (label, template_arn) in rows {
        let (status, error_type, answered) = emulator
            .call_with_error_type(
                "POST",
                &format!("/memberships/{membership_id}/protectedJobs"),
                Some(start_body(&template_arn, None)),
            )
            .await;
        assert_eq!(
            status, 404,
            "case {label:?}: expected HTTP 404, got {status}: {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {label:?}: unexpected error code: {answered}"
        );
        assert_eq!(
            error_type.rsplit(['#', ':']).next().unwrap_or_default(),
            "ResourceNotFoundException",
            "case {label:?}: unexpected x-amzn-errortype {error_type:?}"
        );
        let expected = cleanrooms_state::analysis_template_not_found_in_collaboration_message(
            &template_arn,
            &joined.collaboration_id,
        );
        assert_eq!(
            error_message(&answered),
            expected,
            "case {label:?}: expected {expected:?}, got {answered}"
        );

        // NOTHING was written: the refusal happens before any job state.
        let (status, listed) = emulator
            .call(
                "GET",
                &format!("/memberships/{membership_id}/protectedJobs"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: ListProtectedJobs answered {status}: {listed}"
        );
        assert_eq!(
            listed["protectedJobs"].as_array().map(Vec::len),
            Some(0),
            "case {label:?}: a refused start leaves no job behind, got {listed}"
        );
    }

    // And a template this collaboration holds is accepted.
    let held_arn = given_analysis_template(&emulator, &membership_id).await;
    let (status, started) = emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/protectedJobs"),
            Some(start_body(&held_arn, None)),
        )
        .await;
    assert_eq!(
        status, 200,
        "a template the collaboration holds is accepted, got {status}: {started}"
    );
    assert_eq!(
        started["protectedJob"]["jobParameters"]["analysisTemplateArn"].as_str(),
        Some(held_arn.as_str()),
        "the accepted job names the analysis it was started with, got {started}"
    );
}

/// RULE 3: a protected job reports `jobParameters.parameters` as the runtime configuration map
/// in effect — the map the start call named, and the EMPTY map where it named none — in the
/// start response and in every later read of that same job.
///
/// The rows vary how many parameters the call carried: no `parameters` member at all, an
/// explicit empty map, one entry, and several.
#[tokio::test]
async fn a_protected_job_always_reports_its_runtime_parameter_map() {
    let rows: Vec<(&str, Option<Value>, Value)> = vec![
        ("no parameters member at all", None, json!({})),
        (
            "an explicit empty map",
            Some(json!({})),
            json!({}),
        ),
        (
            "one parameter",
            Some(json!({ "window_days": "7" })),
            json!({ "window_days": "7" }),
        ),
        (
            "several parameters, one of them empty",
            Some(json!({ "window_days": "30", "region_code": "eu", "note": "" })),
            json!({ "window_days": "30", "region_code": "eu", "note": "" }),
        ),
    ];

    for (index, (label, requested, expected)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let joined = given_collaboration(
            &emulator,
            &format!("job-parameters-collab-{index}"),
            &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
            json!([]),
        )
        .await;
        let membership_id = &joined.membership_id;
        let template_arn = given_analysis_template(&emulator, membership_id).await;

        let (status, started) = emulator
            .call(
                "POST",
                &format!("/memberships/{membership_id}/protectedJobs"),
                Some(start_body(&template_arn, requested.as_ref())),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status}: {started}"
        );
        assert_eq!(
            &started["protectedJob"]["jobParameters"]["parameters"], expected,
            "case {label:?}: expected parameters {expected}, got {started}"
        );

        // ROUND TRIP: the read reports the same map.
        let job_id = started["protectedJob"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no protectedJob.id in {started}"))
            .to_string();
        let (status, read) = emulator
            .call(
                "GET",
                &format!("/memberships/{membership_id}/protectedJobs/{job_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200 reading the job back, got {status}: {read}"
        );
        assert_eq!(
            &read["protectedJob"]["jobParameters"]["parameters"], expected,
            "case {label:?}: the read reports the same parameters, got {read}"
        );
    }
}
