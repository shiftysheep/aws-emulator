// SPDX-License-Identifier: CC0-1.0

//! Who may read a service-last-accessed report, and WHEN the report it serves was taken, end
//! to end over the awsQuery wire.
//!
//! Two rules under test, both about the report job
//! `GenerateServiceLastAccessedDetails` records:
//!
//! 1. a report job is PRIVATE to the principal that generated it. "You can generate a report"
//!    and then "retrieve the generated report" with the job id the generate answered with, so
//!    the id names a report of the generator's: another principal reading it is answered the
//!    absence an id nothing was ever recorded under is answered with — `NoSuchEntity`, `Job
//!    <job-id> does not exist.` — rather than handed another principal's access report. It
//!    holds for both reads of a report and in both directions between two principals.
//! 2. a completed report is a POINT-IN-TIME artefact: "the report is generated … when you make
//!    the request", so what it covers is decided then, and a policy attached or detached
//!    afterwards changes a LATER report rather than this one. The contrast is
//!    `ListPoliciesGrantingServiceAccess`, which is no report at all and answers from the
//!    policies in force at the instant it is asked.
//!
//! The rows differ along what each rule generalises over: which read of the report is asked
//! (the service list and the entities beside it), which direction the two principals read in,
//! which resource the report is about, and whether the policy that changed after the generate
//! was embedded in the identity or attached to it.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, and waits for the generation the
//! clock owes by LOOKING at the job until it reports itself completed. The awsQuery harness is
//! the one `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::identity_policy_enforcement::{grant_action, principal};
use crate::user_lifecycle::{
    account_id, call, call_signed_by, element, elements, error_code, router,
};

/// An identity policy allowing one action of `service`, so the report about the identity that
/// holds it covers exactly that service.
fn grant_of(service: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{service}:*","Resource":"*"}}]}}"#
    )
}

/// The reads of a report, each addressed by the job id: `(the action, the extra parameters)`.
///
/// Both are the same rule's subject — a report is private to its generator — so the privacy
/// rows below drive each of them.
const REPORT_READS: [(&str, &[(&str, &str)]); 2] = [
    ("GetServiceLastAccessedDetails", &[]),
    (
        "GetServiceLastAccessedDetailsWithEntities",
        &[("ServiceNamespace", "sqs")],
    ),
];

/// Every IAM action the reads and the generate need, so a fixture principal can make the call
/// the row is about without the row being about authorization.
const REPORT_ACTIONS: [&str; 3] = [
    "iam:GenerateServiceLastAccessedDetails",
    "iam:GetServiceLastAccessedDetails",
    "iam:GetServiceLastAccessedDetailsWithEntities",
];

/// Ask for a report about `arn`, signed by `akid` when the row names one, answering the
/// `JobId`.
async fn generate_as(
    router: &MultiServiceRouter,
    case: &str,
    akid: Option<&str>,
    arn: &str,
) -> String {
    let (status, body) =
        call_signed_by(router, akid, "GenerateServiceLastAccessedDetails", &[("Arn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture generate must succeed, got {status}: {body}"
    );
    element(&body, "JobId")
}

/// Look at the report `job_id` names, as the principal `akid` names, until it reports itself
/// completed — never a fixed span of waiting.
async fn await_completed_as(
    router: &MultiServiceRouter,
    case: &str,
    akid: Option<&str>,
    job_id: &str,
) {
    let deadline = ::std::time::Instant::now() + ::std::time::Duration::from_secs(30);
    loop {
        let (status, body) = call_signed_by(
            router,
            akid,
            "GetServiceLastAccessedDetails",
            &[("JobId", job_id), ("MaxItems", "1")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the generator's own read must succeed, got {status}: {body}"
        );
        if element(&body, "JobStatus") == "COMPLETED" {
            return;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the generation the clock owes must become due, got {body}"
        );
        ::tokio::time::sleep(::std::time::Duration::from_millis(25)).await;
    }
}

/// RULE: a report job is private to the principal that generated it — another principal
/// reading it is answered `NoSuchEntity` naming the job id, while the generator reads it — and
/// that holds for both reads and in both directions between two principals.
#[tokio::test]
async fn a_report_job_is_private_to_the_principal_that_generated_it() {
    let router = router();
    let case = "two principals reading each other's report";

    // Two principals, each holding every permission the report calls need, so what decides a
    // read here is WHOSE report it is and nothing else.
    let first = principal(&router, case, "first-reader", &[]).await;
    let second = principal(&router, case, "second-reader", &[]).await;
    for (user_name, _) in [("first-reader", &first), ("second-reader", &second)] {
        for action in REPORT_ACTIONS {
            grant_action(&router, case, user_name, action).await;
        }
    }

    // The resource both reports are about: a user holding a grant of one service.
    let (status, created) = call(&router, "CreateUser", &[("UserName", "report-subject")]).await;
    assert_eq!(
        status, 200,
        "the fixture CreateUser must succeed, got {status}: {created}"
    );
    let subject_arn = element(&created, "Arn");
    let (status, put) = call(
        &router,
        "PutUserPolicy",
        &[
            ("UserName", "report-subject"),
            ("PolicyName", "queues"),
            ("PolicyDocument", &grant_of("sqs")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture PutUserPolicy must succeed, got {status}: {put}"
    );

    // Both directions: each principal generates a report, and the OTHER one is refused it.
    for (generator, reader, direction) in [
        (&first, &second, "the first principal's report, read by the second"),
        (&second, &first, "the second principal's report, read by the first"),
    ] {
        let job_id = generate_as(&router, direction, Some(generator), &subject_arn).await;
        await_completed_as(&router, direction, Some(generator), &job_id).await;

        for (action, extra) in REPORT_READS {
            let mut params: Vec<(&str, &str)> = vec![("JobId", job_id.as_str())];
            params.extend_from_slice(extra);
            let (status, body) = call_signed_by(&router, Some(reader), action, &params).await;
            assert_eq!(
                status, 404,
                "case {direction:?}: {action} by another principal must report the job absent, \
                 got {status}: {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "NoSuchEntity",
                "case {direction:?}: {action} expected NoSuchEntity, got {code:?}: {body}"
            );
            let message = element(&body, "Message");
            assert_eq!(
                message,
                format!("Job {job_id} does not exist."),
                "case {direction:?}: {action} expected the absence sentence, got {message:?}"
            );

            // ...and the generator still reads its own report through the same call.
            let (status, body) = call_signed_by(&router, Some(generator), action, &params).await;
            assert_eq!(
                status, 200,
                "case {direction:?}: {action} by the generator must succeed, got {status}: \
                 {body}"
            );
        }
    }
}

/// RULE: a completed report follows the policies in force when it was GENERATED — a grant
/// added afterwards does not change it — while `ListPoliciesGrantingServiceAccess`, which is
/// no report, answers from the policies in force at the instant it is asked.
#[tokio::test]
async fn a_completed_report_is_the_snapshot_its_generation_took() {
    let router = router();
    // Rows: how the grant added AFTER the generate reaches the identity — embedded in it, and
    // attached to it as a managed policy — so the rule is about the report and not about one
    // way of granting.
    let rows: [(&str, bool); 2] = [
        ("a grant embedded after the generate", false),
        ("a managed policy attached after the generate", true),
    ];
    for (row, (case, attached)) in rows.into_iter().enumerate() {
        let user_name = format!("snapshot-subject-{row}");
        let (status, created) = call(&router, "CreateUser", &[("UserName", &user_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture CreateUser must succeed, got {status}: {created}"
        );
        let subject_arn = element(&created, "Arn");
        let (status, put) = call(
            &router,
            "PutUserPolicy",
            &[
                ("UserName", &user_name),
                ("PolicyName", "queues"),
                ("PolicyDocument", &grant_of("sqs")),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture PutUserPolicy must succeed, got {status}: {put}"
        );

        let job_id = generate_as(&router, case, None, &subject_arn).await;
        await_completed_as(&router, case, None, &job_id).await;
        let before = reported_services(&router, case, &job_id).await;
        assert_eq!(
            before,
            vec!["sqs".to_string()],
            "case {case:?}: the report must cover the service the grant allowed, got {before:?}"
        );

        // Grant another service AFTER the report was generated.
        if attached {
            let policy_name = format!("notifications-{row}");
            let (status, body) = call(
                &router,
                "CreatePolicy",
                &[
                    ("PolicyName", &policy_name),
                    ("PolicyDocument", &grant_of("sns")),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the fixture CreatePolicy must succeed, got {status}: {body}"
            );
            let policy_arn = element(&body, "Arn");
            let (status, body) = call(
                &router,
                "AttachUserPolicy",
                &[("UserName", &user_name), ("PolicyArn", &policy_arn)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the fixture AttachUserPolicy must succeed, got {status}: {body}"
            );
        } else {
            let (status, body) = call(
                &router,
                "PutUserPolicy",
                &[
                    ("UserName", &user_name),
                    ("PolicyName", "notifications"),
                    ("PolicyDocument", &grant_of("sns")),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the fixture PutUserPolicy must succeed, got {status}: {body}"
            );
        }

        // The completed report is unchanged: it is the snapshot its generation took.
        let after = reported_services(&router, case, &job_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: the completed report must not follow the live policies, got \
             {after:?}"
        );

        // ...while a read that is no report sees the new grant, and so does the NEXT report.
        let (status, body) = call(
            &router,
            "ListPoliciesGrantingServiceAccess",
            &[
                ("Arn", &subject_arn),
                ("ServiceNamespaces.member.1", "sns"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListPoliciesGrantingServiceAccess must succeed, got {status}: \
             {body}"
        );
        assert!(
            !elements(&body, "PolicyName").is_empty(),
            "case {case:?}: the live read must see the grant added after the report, got {body}"
        );

        let next = generate_as(&router, case, None, &subject_arn).await;
        await_completed_as(&router, case, None, &next).await;
        let regenerated = reported_services(&router, case, &next).await;
        assert_eq!(
            regenerated,
            vec!["sns".to_string(), "sqs".to_string()],
            "case {case:?}: a report generated after the grant must cover both services, got \
             {regenerated:?}"
        );
    }
}

/// The service namespaces the completed report `job_id` covers, read as a client on the socket
/// reads them.
async fn reported_services(
    router: &MultiServiceRouter,
    case: &str,
    job_id: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        "GetServiceLastAccessedDetails",
        &[("JobId", job_id), ("MaxItems", "1000")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetServiceLastAccessedDetails must succeed, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "JobStatus"),
        "COMPLETED",
        "case {case:?}: expected the generation the clock owed to be done, got {body}"
    );
    elements(&body, "ServiceNamespace")
}

/// RULE: an ARN this service READS that names no resource a last-accessed report covers is
/// refused as an invalid input naming the entity ARN it was given — the IAM resource types a
/// report is not about, and another service's resource alike.
#[tokio::test]
async fn an_arn_naming_no_reportable_resource_is_refused_as_an_unsupported_entity() {
    let router = router();
    let account = account_id();
    // Rows: IAM resource types a report does not cover, and a resource of another service.
    let rows: [(&str, String); 4] = [
        (
            "an instance profile",
            format!("arn:aws:iam::{account}:instance-profile/a-profile"),
        ),
        (
            "a server certificate",
            format!("arn:aws:iam::{account}:server-certificate/a-certificate"),
        ),
        (
            "a SAML provider",
            format!("arn:aws:iam::{account}:saml-provider/a-provider"),
        ),
        (
            "another service's resource",
            format!("arn:aws:sqs:us-east-1:{account}:a-queue"),
        ),
    ];
    for (case, arn) in rows {
        let (status, body) = call(
            &router,
            "GenerateServiceLastAccessedDetails",
            &[("Arn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidInput",
            "case {case:?}: expected InvalidInput, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message,
            format!("Invalid Entity Arn: {arn} is not supported."),
            "case {case:?}: expected the unsupported-entity sentence, got {message:?}"
        );
    }
}
