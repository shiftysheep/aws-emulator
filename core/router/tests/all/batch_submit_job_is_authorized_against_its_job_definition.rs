// SPDX-License-Identifier: CC0-1.0

//! IAM authorization of `SubmitJob` against the JOB DEFINITION it names, over AWS Batch's
//! restJson1 wire.
//!
//! The rule under test: a request asks for its action on EVERY resource of this service it
//! addresses, and is served only when the caller's identity-based policies cover each of
//! them. `SubmitJob` addresses two — the job queue it submits to and the job-definition
//! REVISION the job is to run, whose ARN carries that revision
//! (`arn:<partition>:batch:<region>:<account>:job-definition/<name>:<revision>`) — so a grant
//! naming only one of the two, or naming the definition without the revision the submission
//! resolves to, admits no job: the call is refused HTTP 403 `AccessDeniedException` with
//! IAM's own sentence, naming the resource the grant did not cover, and the job is never
//! created.
//!
//! What follows from the resource being a REVISION: a grant written on
//! `job-definition/<name>` with no revision suffix matches no submission at all, because
//! every submission resolves to `<name>:<revision>`; a grant written on
//! `job-definition/<name>:*` matches every revision of that name and no other name, a longer
//! name that merely has it as a prefix included; and a submission naming no revision resolves
//! to the latest ACTIVE revision, so it is judged against THAT revision's ARN
//! (`SubmitJob$jobDefinition`: "If the revision is not specified, then the latest active
//! revision is used").
//!
//! This is a CROSS-SERVICE rule and only a cross-service suite can pin it: the principals are
//! made with IAM's and STS's OWN operations over the same engine, so the documents Batch
//! decides on are the ones IAM wrote and the principal a refusal blames is the one STS reports
//! for the credential that signed. The harness — the router, the signed call, the account's
//! own setup leg and the assumed-role builder — is the one `batch_identity_authorization`
//! already owns.
//!
//! The rows vary what the rule generalises over: which resources the grant names (the bare
//! definition name, one exact revision, a revision wildcard, the queue alone, the definition
//! alone), the form the submission spells its definition in (a bare name, `<name>:<revision>`,
//! the full ARN), which revision it names, and whether the definition's name is the granted
//! one or merely starts with it.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::batch_identity_authorization::{
    assumed_role, batch, build_router, served, Principal, ACCESS_DENIED, ACCESS_DENIED_STATUS,
    ACTION_PREFIX, REGION,
};

/// The job definition the rows are written about, registered twice so one revision can be
/// granted while another is submitted.
const NAME: &str = "jd-scoped";

/// A SECOND definition whose name merely has [`NAME`] as a prefix: a grant on
/// `job-definition/<NAME>:*` must not reach it.
const LONGER_NAME: &str = "jd-scoped-extra";

/// The revisions `RegisterJobDefinition` gives the two registrations of [`NAME`]: a per-name
/// counter starting at 1.
const FIRST_REVISION: i32 = 1;
const LATEST_REVISION: i32 = 2;

/// The action every row asks for.
fn submit_action() -> String {
    format!("{ACTION_PREFIX}:SubmitJob")
}

/// A policy document allowing `submit_action` on exactly `resources`, which is how a
/// least-privilege document scopes a submitter: one statement naming the definition and the
/// queue it may submit to.
fn allow_resources(resources: &[String]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": submit_action(),
            "Resource": resources,
        }],
    })
    .to_string()
}

/// The fixture every row is decided against: the queue, and the ARNs of the definitions and
/// the patterns a grant is written on.
struct Fixture {
    /// The queue the submits name.
    queue_arn: String,
    /// `…:job-definition/<NAME>:1` and `…:job-definition/<NAME>:2`.
    first: String,
    latest: String,
    /// `…:job-definition/<LONGER_NAME>:1`.
    longer: String,
    /// `…:job-definition/<NAME>` — the definition named with NO revision, which is what a
    /// grant that covers no submission is written on.
    bare: String,
    /// `…:job-definition/<NAME>:*` — every revision of that one name.
    wildcard: String,
}

/// What a row expects of the answer.
#[derive(Clone, Copy)]
enum Expect {
    /// The policies cover both resources, so the submit reaches the operation and a job is
    /// created.
    Served,
    /// The request is refused, naming the resource the policies did not cover.
    RefusedOn(fn(&Fixture) -> String),
}

/// One row: the resources the caller's grant names, the `jobDefinition` reference the submit
/// spells, and what the answer must be.
struct Case {
    label: &'static str,
    granted: fn(&Fixture) -> Vec<String>,
    submitted: fn(&Fixture) -> String,
    expect: Expect,
}

/// The rows, spanning what the rule generalises over.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a grant naming the definition with no revision at all",
            granted: |fixture| vec![fixture.bare.clone(), fixture.queue_arn.clone()],
            submitted: |_| format!("{NAME}:{FIRST_REVISION}"),
            expect: Expect::RefusedOn(|fixture| fixture.first.clone()),
        },
        Case {
            label: "a grant naming one revision, submitting another",
            granted: |fixture| vec![fixture.first.clone(), fixture.queue_arn.clone()],
            submitted: |_| format!("{NAME}:{LATEST_REVISION}"),
            expect: Expect::RefusedOn(|fixture| fixture.latest.clone()),
        },
        Case {
            label: "a grant naming the very revision submitted",
            granted: |fixture| vec![fixture.first.clone(), fixture.queue_arn.clone()],
            submitted: |_| format!("{NAME}:{FIRST_REVISION}"),
            expect: Expect::Served,
        },
        Case {
            label: "a revision wildcard, submitting the first revision",
            granted: |fixture| vec![fixture.wildcard.clone(), fixture.queue_arn.clone()],
            submitted: |_| format!("{NAME}:{FIRST_REVISION}"),
            expect: Expect::Served,
        },
        Case {
            label: "a revision wildcard, submitting the latest revision by its full ARN",
            granted: |fixture| vec![fixture.wildcard.clone(), fixture.queue_arn.clone()],
            submitted: |fixture| fixture.latest.clone(),
            expect: Expect::Served,
        },
        Case {
            label: "a revision wildcard, submitting a definition whose name merely starts with \
                    the granted one",
            granted: |fixture| vec![fixture.wildcard.clone(), fixture.queue_arn.clone()],
            submitted: |_| format!("{LONGER_NAME}:{FIRST_REVISION}"),
            expect: Expect::RefusedOn(|fixture| fixture.longer.clone()),
        },
        Case {
            label: "a grant covering the definition but not the queue",
            granted: |fixture| vec![fixture.wildcard.clone()],
            submitted: |_| format!("{NAME}:{FIRST_REVISION}"),
            expect: Expect::RefusedOn(|fixture| fixture.queue_arn.clone()),
        },
        Case {
            label: "a submission naming no revision, granted the latest one",
            granted: |fixture| vec![fixture.latest.clone(), fixture.queue_arn.clone()],
            submitted: |_| NAME.to_string(),
            expect: Expect::Served,
        },
        Case {
            label: "a submission naming no revision, granted only an earlier revision",
            granted: |fixture| vec![fixture.first.clone(), fixture.queue_arn.clone()],
            submitted: |_| NAME.to_string(),
            expect: Expect::RefusedOn(|fixture| fixture.latest.clone()),
        },
    ]
}

/// Register one `container` revision of `name` as the account, and answer the ARN the
/// register minted for it.
async fn register(router: &MultiServiceRouter, name: &str) -> String {
    let registered = served(
        router,
        "fixture",
        "/v1/registerjobdefinition",
        &json!({
            "jobDefinitionName": name,
            "type": "container",
            "containerProperties": {
                "image": "busybox",
                "command": ["echo", "hi"],
                "resourceRequirements": [
                    {"type": "VCPU", "value": "1"},
                    {"type": "MEMORY", "value": "512"},
                ],
            },
        }),
    )
    .await;
    registered["jobDefinitionArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// How many jobs the queue holds under `job_name`, read back as the account through the
/// `JOB_NAME` filter `ListJobs` documents.
async fn jobs_named(
    router: &MultiServiceRouter,
    case: &str,
    queue_arn: &str,
    job_name: &str,
) -> usize {
    let listed = served(
        router,
        case,
        "/v1/listjobs",
        &json!({
            "jobQueue": queue_arn,
            "filters": [{"name": "JOB_NAME", "values": [job_name]}],
        }),
    )
    .await;
    listed["jobSummaryList"].as_array().map_or(0, Vec::len)
}

/// The fixture: an unmanaged compute environment, a queue over it, two revisions of one job
/// definition and one revision of a definition whose name starts with the same text.
async fn fixture(router: &MultiServiceRouter) -> Fixture {
    let environment = served(
        router,
        "fixture",
        "/v1/createcomputeenvironment",
        &json!({
            "computeEnvironmentName": "ce-submit-authz",
            "type": "UNMANAGED",
            "state": "ENABLED",
            "serviceRole": format!(
                "arn:aws:iam::{}:role/service-role/AWSBatchServiceRole",
                engine::emulator_account_id()
            ),
        }),
    )
    .await;
    let environment_arn = environment["computeEnvironmentArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let queue = served(
        router,
        "fixture",
        "/v1/createjobqueue",
        &json!({
            "jobQueueName": "q-submit-authz",
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": environment_arn}],
        }),
    )
    .await;
    let first = register(router, NAME).await;
    let latest = register(router, NAME).await;
    let longer = register(router, LONGER_NAME).await;
    let bare = first
        .rsplit_once(':')
        .map_or_else(|| first.clone(), |(prefix, _)| prefix.to_string());
    Fixture {
        queue_arn: queue["jobQueueArn"].as_str().unwrap_or_default().to_string(),
        first,
        latest,
        longer,
        wildcard: format!("{bare}:*"),
        bare,
    }
}

/// RULE: `SubmitJob` is authorized against the job-definition REVISION it resolves to as well
/// as the queue it names, and is served only to a caller whose policies cover both; every
/// other caller is refused `AccessDeniedException` naming the uncovered resource, and no job
/// is created.
#[tokio::test]
async fn submit_job_is_authorized_against_the_job_definition_it_resolves_to() {
    let router = build_router();
    let fixture = fixture(&router).await;

    // The revisions the register really minted, which the rows' ARNs are written from.
    assert_eq!(
        fixture.first,
        format!("{}:{FIRST_REVISION}", fixture.bare),
        "case fixture: expected the first revision's own ARN, got {:?}",
        fixture.first
    );
    assert_eq!(
        fixture.latest,
        format!("{}:{LATEST_REVISION}", fixture.bare),
        "case fixture: expected the latest revision's own ARN, got {:?}",
        fixture.latest
    );

    for (index, case) in cases().iter().enumerate() {
        let label = case.label;
        let job_name = format!("j-submit-authz-{index}");
        let principal: Principal = assumed_role(
            &router,
            &format!("r-submit-authz-{index}"),
            &allow_resources(&(case.granted)(&fixture)),
        )
        .await;
        let body = json!({
            "jobName": &job_name,
            "jobQueue": &fixture.queue_arn,
            "jobDefinition": (case.submitted)(&fixture),
        });
        let reply = batch(&router, &principal.access_key_id, "/v1/submitjob", &body).await;

        match case.expect {
            Expect::Served => {
                assert_eq!(
                    reply.status, 200,
                    "case {label:?}: a grant covering both resources must submit, got {reply:?}"
                );
                assert!(
                    reply.body["jobId"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty()),
                    "case {label:?}: expected a job id for the accepted submit, got {reply:?}"
                );
                assert_eq!(
                    jobs_named(&router, label, &fixture.queue_arn, &job_name).await,
                    1,
                    "case {label:?}: the accepted submit created its job"
                );
            }
            Expect::RefusedOn(resource_of) => {
                let resource = resource_of(&fixture);
                let action = submit_action();
                assert_eq!(
                    reply.status, ACCESS_DENIED_STATUS,
                    "case {label:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {reply:?}"
                );
                assert_eq!(
                    reply.error_code.as_deref(),
                    Some(ACCESS_DENIED),
                    "case {label:?}: expected the {ACCESS_DENIED} code, got {reply:?}"
                );
                let message = reply.message();
                let expected = format!(
                    "User: {} is not authorized to perform: {action} on resource: {resource} \
                     because no identity-based policy allows the {action} action",
                    principal.arn
                );
                assert_eq!(
                    message, expected,
                    "case {label:?}: expected IAM's sentence {expected:?}, got {message:?}"
                );
                // The refusal was taken ahead of the operation: nothing was submitted.
                assert_eq!(
                    jobs_named(&router, label, &fixture.queue_arn, &job_name).await,
                    0,
                    "case {label:?}: a refused submit creates no job"
                );
            }
        }
    }

    // The refusal blames the principal STS reports for the credential that signed, in the
    // Region the call was signed for: the session ARN of the role, not the role's own.
    let session: Principal = assumed_role(
        &router,
        "r-submit-authz-blamed",
        &allow_resources(std::slice::from_ref(&fixture.queue_arn)),
    )
    .await;
    let reply = batch(
        &router,
        &session.access_key_id,
        "/v1/submitjob",
        &json!({
            "jobName": "j-submit-authz-blamed",
            "jobQueue": &fixture.queue_arn,
            "jobDefinition": format!("{NAME}:{FIRST_REVISION}"),
        }),
    )
    .await;
    assert!(
        session.arn.starts_with("arn:aws:sts::") && session.arn.contains(":assumed-role/"),
        "case the blamed principal: expected an assumed-role session ARN, got {:?}",
        session.arn
    );
    assert!(
        reply.message().starts_with(&format!("User: {}", session.arn)),
        "case the blamed principal: expected the session ARN, got {:?}",
        reply.message()
    );
    assert!(
        reply.message().contains(&format!(
            " on resource: arn:aws:batch:{REGION}:{}:job-definition/{NAME}:{FIRST_REVISION} ",
            engine::emulator_account_id()
        )),
        "case the blamed principal: expected the submitted revision's ARN, got {:?}",
        reply.message()
    );
}
