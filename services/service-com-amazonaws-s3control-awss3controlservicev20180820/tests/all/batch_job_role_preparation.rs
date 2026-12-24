// SPDX-License-Identifier: CC0-1.0

//! WHEN a submitted S3 Batch Operations job is stopped by the role it would have
//! run as, driven end to end over HTTP against IAM, Amazon S3 and S3 Control on
//! one shared engine.
//!
//! The rule under test: **a job's tasks are carried out AS the role the create
//! named ("the IAM role that Batch Operations will use to run this job's
//! operation on every object in the manifest", `JobDescriptor$RoleArn`), so that
//! role is assumed while the job is PREPARED — before its object list is read and
//! before any task runs — and a job this service cannot assume a role for
//! reaches the terminal `Failed` status carrying the `AccessDenied` failure that
//! says so, a `TerminationDate`, and a `ProgressSummary` accounting for no task
//! at all. The preparation is owed to every created job, one held for a
//! confirmation included, so a job with nothing to run under ends instead of
//! waiting for a confirmation that could not start it.** A role this service CAN
//! assume stops nothing: the job runs, and one awaiting a confirmation is still
//! there to be confirmed.
//!
//! Where [`crate::batch_job_role_trust`] pins which trust DOCUMENTS stop a job
//! and [`crate::batch_job_access_denied_reason`] pins the whole sentence the
//! stopped job reports, the rows here span what the PREPARATION generalises
//! over: what the account's IAM has to say about the role (no role at all, a
//! document that withholds the assume, a document that grants it), whether the
//! create asked for a confirmation, and whether the role belongs to the account
//! whose records this IAM store is — a role of another account is outside its
//! authority, so its absence here shows nothing and the job runs.
//!
//! Every role is created through IAM's own `CreateRole`, every object is written
//! and read through Amazon S3's own operations, and each terminal status is the
//! one a client polling `DescribeJob` observes.

use serde_json::{json, Value};

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::{
    JOB_STATUS_COMPLETE, JOB_STATUS_FAILED,
};

use crate::access_point_lifecycle::{xml_escape, Reply, REGION, XMLNS};
use crate::batch_job_access_denied_reason::expected_reason;
use crate::batch_job_execution::{csv_manifest, describe, poll_terminal, progress};
use crate::batch_job_role_trust::{
    create_role, failures, statement, trust, ASSUME_ROLE, ASSUME_ROLE_FAILURE_CODE,
    BATCH_OPERATIONS_PRINCIPAL, MANIFEST_KEY, TAG, TARGET_KEY,
};
use crate::object_store::ObjectStore;

/// An account that is NOT the one this emulator's IAM holds the records of, for
/// the row whose role is outside that store's authority. Twelve digits, as
/// `IAMRoleArn`'s `^arn:[^:]+:iam::\d{12}:role/` requires.
const OTHER_ACCOUNT: &str = "210987654321";

/// The `<Code>` and the fixed sentence a status move this surface will not make
/// is refused with. Source: `crate::batch_job_status`, which pins the same pair
/// for every move the job's status does not admit.
const JOB_STATUS_REFUSAL: &str = "InvalidRequest";
const JOB_STATUS_FORBIDDEN: &str = "Requested job status forbidden";

/// The priority every job below is created with, and the one a refused update
/// has to leave it carrying. `JobPriority` is a plain number in the model
/// (range 0..2147483647), so any value inside it will do.
const PRIORITY: i32 = 1;

/// What the account's IAM has to say about the role a row's job names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Known {
    /// A document that grants the batch-operations principal the assume.
    Trusting,
    /// A document that grants the assume to another service's principal only.
    Withholding,
    /// No role at all under that ARN, in this account.
    Absent,
    /// No role at all under that ARN, in ANOTHER account — which this store is
    /// not the authority on.
    AbsentElsewhere,
}

/// One job the rule is asserted over.
struct Row {
    case: &'static str,
    /// The role name, unique within the row's own IAM store.
    role_name: &'static str,
    known: Known,
    /// What the create says about `ConfirmationRequired`: `Some` for a create
    /// that names it, `None` for one that leaves the member out.
    confirmation_required: Option<bool>,
    /// Whether the preparation stops the job.
    stopped: bool,
}

/// The table: every combination of what IAM says about the role and what the
/// create asked for that the rule decides differently.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role of this account IAM holds nothing under, no confirmation asked for",
            role_name: "prep-absent-unconfirmed",
            known: Known::Absent,
            confirmation_required: Some(false),
            stopped: true,
        },
        Row {
            case: "a role of this account IAM holds nothing under, awaiting a confirmation",
            role_name: "prep-absent-awaiting",
            known: Known::Absent,
            confirmation_required: Some(true),
            stopped: true,
        },
        Row {
            case: "a role of this account IAM holds nothing under, the member left out",
            role_name: "prep-absent-unstated",
            known: Known::Absent,
            confirmation_required: None,
            stopped: true,
        },
        Row {
            case: "a role whose document withholds the assume, awaiting a confirmation",
            role_name: "prep-withholding-awaiting",
            known: Known::Withholding,
            confirmation_required: Some(true),
            stopped: true,
        },
        Row {
            case: "a role whose document withholds the assume, no confirmation asked for",
            role_name: "prep-withholding-unconfirmed",
            known: Known::Withholding,
            confirmation_required: Some(false),
            stopped: true,
        },
        Row {
            case: "a role whose document grants the assume, no confirmation asked for",
            role_name: "prep-trusting-unconfirmed",
            known: Known::Trusting,
            confirmation_required: Some(false),
            stopped: false,
        },
        Row {
            case: "a role of another account IAM holds nothing under",
            role_name: "prep-absent-elsewhere",
            known: Known::AbsentElsewhere,
            confirmation_required: Some(false),
            stopped: false,
        },
    ]
}

/// A trust document granting `principal` the assume.
fn granting(principal: &str) -> Value {
    trust(json!([statement(
        "Allow",
        json!(principal),
        json!(ASSUME_ROLE)
    )]))
}

/// A `CreateJob` body: one `S3PutObjectTagging` action over the CSV manifest of
/// `bucket`, running as `role_arn`, asking for `confirmation_required`.
fn create_job_body(
    token: &str,
    bucket: &str,
    e_tag: &str,
    role_arn: &str,
    confirmation_required: Option<bool>,
) -> String {
    let confirmation = match confirmation_required {
        Some(required) => {
            format!("<ConfirmationRequired>{required}</ConfirmationRequired>")
        }
        None => String::new(),
    };
    format!(
        "<CreateJobRequest xmlns=\"{XMLNS}\">\
         <ClientRequestToken>{}</ClientRequestToken>{confirmation}\
         <Operation><S3PutObjectTagging><TagSet>\
         <member><Key>{}</Key><Value>{}</Value></member></TagSet></S3PutObjectTagging>\
         </Operation><Report><Enabled>false</Enabled></Report>{}\
         <Priority>{PRIORITY}</Priority><RoleArn>{}</RoleArn></CreateJobRequest>",
        xml_escape(token),
        xml_escape(TAG.0),
        xml_escape(TAG.1),
        csv_manifest(bucket, MANIFEST_KEY, e_tag),
        xml_escape(role_arn)
    )
}

/// Ask for `requested` on `job_id`, as the model binds it: a POST to the job's
/// `status` sub-resource carrying the requested status in the query string.
async fn update_job_status(store: &ObjectStore, job_id: &str, requested: &str) -> Reply {
    store
        .s3control(
            REGION,
            "POST",
            &format!("/v20180820/jobs/{job_id}/status?requestedJobStatus={requested}"),
            "",
        )
        .await
}

/// Ask for `priority` on `job_id`, as the model binds it: a POST to the job's
/// `priority` sub-resource carrying the priority in the query string.
async fn update_job_priority(store: &ObjectStore, job_id: &str, priority: i32) -> Reply {
    store
        .s3control(
            REGION,
            "POST",
            &format!("/v20180820/jobs/{job_id}/priority?priority={priority}"),
            "",
        )
        .await
}

/// Write the bucket, the target object and the manifest one row runs over, and
/// answer the manifest's `ETag`.
async fn given_objects(store: &ObjectStore, case: &str, bucket: &str) -> String {
    store.create_bucket(case, REGION, bucket).await;
    store
        .put_object(case, REGION, bucket, TARGET_KEY, b"target-bytes")
        .await;
    let manifest = format!("{bucket},{TARGET_KEY}\n");
    store
        .put_object(case, REGION, bucket, MANIFEST_KEY, manifest.as_bytes())
        .await
}

/// Submit one row's job and answer the job id the service assigned.
async fn given_job(
    store: &ObjectStore,
    case: &str,
    token: &str,
    bucket: &str,
    e_tag: &str,
    role_arn: &str,
    confirmation_required: Option<bool>,
) -> String {
    let created = store
        .s3control(
            REGION,
            "POST",
            "/v20180820/jobs",
            &create_job_body(token, bucket, e_tag, role_arn, confirmation_required),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected CreateJob to accept the job whatever its role, got {} with body \
         {}",
        created.status, created.body
    );
    created
        .text("JobId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateJob answers a JobId: {}", created.body))
}

/// RULE: the role is assumed while the job is prepared, so a job this service
/// cannot assume a role for settles `Failed` with the `AccessDenied` failure, a
/// `TerminationDate` and no task accounted for — whether it was awaiting a
/// confirmation or not — while a job whose role it can assume runs.
#[tokio::test]
async fn the_preparation_stops_exactly_the_job_whose_role_cannot_be_assumed() {
    for (row_at, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let (store, iam) = ObjectStore::with_iam();
        let bucket = format!("batch-prep-{row_at}");
        let e_tag = given_objects(&store, case, &bucket).await;

        let role_arn = match row.known {
            Known::Trusting => {
                create_role(
                    &iam,
                    case,
                    "/",
                    row.role_name,
                    &granting(BATCH_OPERATIONS_PRINCIPAL),
                )
                .await
            }
            Known::Withholding => {
                create_role(&iam, case, "/", row.role_name, &granting("ec2.amazonaws.com")).await
            }
            Known::Absent => format!(
                "arn:aws:iam::{}:role/{}",
                ::emulator_server::EMULATOR_ACCOUNT_ID,
                row.role_name
            ),
            Known::AbsentElsewhere => {
                format!("arn:aws:iam::{OTHER_ACCOUNT}:role/{}", row.role_name)
            }
        };

        let job_id = given_job(
            &store,
            case,
            &format!("prep-{row_at}"),
            &bucket,
            &e_tag,
            &role_arn,
            row.confirmation_required,
        )
        .await;

        // A job awaiting a confirmation that its preparation does NOT stop is
        // still waiting for a caller, so this row confirms it rather than
        // polling for a status nothing would move it to.
        if !row.stopped && row.confirmation_required == Some(true) {
            let confirmed = update_job_status(&store, &job_id, "Ready").await;
            assert_eq!(
                confirmed.status, 200,
                "case {case:?}: expected the confirmation to be accepted, got {} with body {}",
                confirmed.status, confirmed.body
            );
        }

        let settled = poll_terminal(&store, case, &job_id).await;
        let status = settled.text("Status").unwrap_or_default();
        let reported = failures(&settled);
        let tags = store.object_tags(REGION, &bucket, TARGET_KEY).await;

        if !row.stopped {
            assert_eq!(
                status, JOB_STATUS_COMPLETE,
                "case {case:?}: expected the job to run and settle {JOB_STATUS_COMPLETE}, got \
                 {status:?} with body {}",
                settled.body
            );
            assert!(
                reported.is_empty(),
                "case {case:?}: expected no FailureReasons on a job that ran, got {reported:?}"
            );
            assert_eq!(
                tags,
                vec![(TAG.0.to_string(), TAG.1.to_string())],
                "case {case:?}: expected the job's run to tag {TARGET_KEY}, got {tags:?}"
            );
            continue;
        }

        assert_eq!(
            status, JOB_STATUS_FAILED,
            "case {case:?}: expected a job whose role cannot be assumed to settle \
             {JOB_STATUS_FAILED}, got {status:?} with body {}",
            settled.body
        );
        let expected = expected_reason(&role_arn);
        assert_eq!(
            reported,
            vec![(ASSUME_ROLE_FAILURE_CODE.to_string(), expected.clone())],
            "case {case:?}: expected exactly the {ASSUME_ROLE_FAILURE_CODE:?} failure reading \
             {expected:?}, got {reported:?}"
        );
        // "A timestamp indicating when this job terminated" — a job that has
        // ended carries one.
        assert!(
            settled.text("TerminationDate").is_some(),
            "case {case:?}: expected the settled job to report a TerminationDate, got body {}",
            settled.body
        );
        // The object list is read AS the role, so a job that could not assume it
        // has no list and accounts for no task.
        assert_eq!(
            progress(case, &settled),
            (0, 0, 0),
            "case {case:?}: expected a job stopped by its preparation to account for no task, got \
             body {}",
            settled.body
        );
        assert!(
            tags.is_empty(),
            "case {case:?}: expected {TARGET_KEY} to be left untagged, got {tags:?}"
        );
    }
}

/// RULE: a job its preparation stopped has ENDED, so neither the confirmation it
/// was created awaiting nor any other change to it is carried out — the status a
/// job has ended in admits no move and no reordering — and the job is left
/// reporting exactly what the preparation left it.
#[tokio::test]
async fn a_job_stopped_by_its_preparation_admits_no_further_change() {
    let case = "a job awaiting a confirmation whose role cannot be assumed";
    let (store, _iam) = ObjectStore::with_iam();
    let bucket = "batch-prep-terminal";
    let e_tag = given_objects(&store, case, bucket).await;
    let role_arn = format!(
        "arn:aws:iam::{}:role/prep-terminal-absent",
        ::emulator_server::EMULATOR_ACCOUNT_ID
    );
    let job_id = given_job(
        &store,
        case,
        "prep-terminal",
        bucket,
        &e_tag,
        &role_arn,
        Some(true),
    )
    .await;

    let settled = poll_terminal(&store, case, &job_id).await;
    assert_eq!(
        settled.text("Status").unwrap_or_default(),
        JOB_STATUS_FAILED,
        "case {case:?}: expected the job to settle {JOB_STATUS_FAILED}, got body {}",
        settled.body
    );
    let terminated = settled.text("TerminationDate");
    assert!(
        terminated.is_some(),
        "case {case:?}: expected a TerminationDate on the settled job, got body {}",
        settled.body
    );

    for requested in ["Ready", "Cancelled"] {
        let refused = update_job_status(&store, &job_id, requested).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected {requested} on an ended job to be refused, got {} with body \
             {}",
            refused.status, refused.body
        );
        assert_eq!(
            (refused.text("Code"), refused.text("Message")),
            (
                Some(JOB_STATUS_REFUSAL.to_string()),
                Some(JOB_STATUS_FORBIDDEN.to_string())
            ),
            "case {case:?}: expected {JOB_STATUS_REFUSAL}/{JOB_STATUS_FORBIDDEN} for {requested}, \
             got body {}",
            refused.body
        );
    }

    // The other change this surface makes to a job is refused the same way: a
    // job that has ended has no run left to order against the account's others.
    let reordered = update_job_priority(&store, &job_id, PRIORITY + 10).await;
    assert_eq!(
        reordered.status, 400,
        "case {case:?}: expected a priority update on an ended job to be refused, got {} with \
         body {}",
        reordered.status, reordered.body
    );
    assert_eq!(
        (reordered.text("Code"), reordered.text("Message")),
        (
            Some(JOB_STATUS_REFUSAL.to_string()),
            Some(JOB_STATUS_FORBIDDEN.to_string())
        ),
        "case {case:?}: expected {JOB_STATUS_REFUSAL}/{JOB_STATUS_FORBIDDEN} for a priority \
         update, got body {}",
        reordered.body
    );

    let after = describe(&store, &job_id).await;
    assert_eq!(
        (
            after.text("Status"),
            after.text("TerminationDate"),
            after.text("Priority"),
            failures(&after)
        ),
        (
            Some(JOB_STATUS_FAILED.to_string()),
            terminated,
            Some(PRIORITY.to_string()),
            failures(&settled)
        ),
        "case {case:?}: expected the refused updates to leave the job exactly as it settled, got \
         body {}",
        after.body
    );
}
