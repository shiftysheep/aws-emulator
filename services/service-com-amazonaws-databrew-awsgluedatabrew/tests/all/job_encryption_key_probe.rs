// SPDX-License-Identifier: CC0-1.0

//! The write PROBE DataBrew performs against the encryption key a job names, before the job
//! is stored.
//!
//! The rule pinned here: an operation that stores a job whose `EncryptionMode` is `SSE-KMS`
//! first performs, as a session of the job's `RoleArn`, the `s3:PutObject` its runs would
//! make into the job's output location under the key its `EncryptionKeyArn` names — so the
//! write is refused, and NOTHING is stored, when KMS resolves no key under that ARN (HTTP
//! 400 `ValidationException`) or when the permissions in force on that role do not allow
//! `kms:GenerateDataKey` on the key (HTTP 403 `AccessDeniedException`), and the identical
//! request is served once the role is granted it.
//!
//! Both statuses and codes are the ones the model declares for every job write
//! (`smithy_query(query="operation", operation="CreateProfileJob,CreateRecipeJob,\
//! UpdateProfileJob,UpdateRecipeJob")`: `ValidationException` 400 and `AccessDeniedException`
//! 403), so each row asserts the status, the code and the whole sentence — the wording is
//! only half of what a client matches on.
//!
//! The tables span what the rule generalises over: the operation that stores the
//! configuration (both creates and both updates), the form of the key the request names (a
//! key id's hyphenated UUID form, a multi-Region key id, a key ARN of another Region), the
//! output location the probe writes into (a prefix, a nested prefix, a bare object key), and
//! what the role's own policies say about the key (allowed, allowed on another key only,
//! explicitly denied, nothing at all). The key a row is accepted under is a key KMS really
//! minted, and a refused create is read back through `DescribeJob` and `ListJobs` to prove
//! the store is untouched.

use serde_json::{json, Value};

use crate::databrew_harness::{label, s3_input, Emulator, Reply};

/// The bucket every job here writes into, and the object the dataset reads.
const BUCKET: &str = "brew-bucket";

/// The object a dataset of these cases is defined over.
const INPUT_KEY: &str = "in/rows.csv";

/// The rows that object holds.
const INPUT_CSV: &str = "name,total\nada,3\n";

/// The name the role of these cases is held under in IAM.
const ROLE_NAME: &str = "brew-job-role";

/// The inline policy the role carries, which a case amends to widen what the role may do.
const ROLE_POLICY_NAME: &str = "brew-job-key-use";

/// The KMS action one SSE-KMS `s3:PutObject` performs on the key it names: the data key the
/// object is sealed under is drawn under that key. It is the action the refusal names.
const DATA_KEY_ACTION: &str = "kms:GenerateDataKey";

/// The session name DataBrew performs the probe under — the service's own, fixed text in
/// every refusal of the probe.
const PROBE_SESSION: &str = "DataBrewAccessTestSession";

/// A trust policy admitting the DataBrew service principal, so the role resolves as one this
/// service can assume and every row below is decided by the KEY rather than by the trust.
fn databrew_trust() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "databrew.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// An identity policy stating `effect` for the probe's KMS action on exactly `resources`.
fn key_use_policy(effect: &str, resources: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Action": [DATA_KEY_ACTION, "kms:Decrypt"],
            "Resource": resources,
        }],
    })
}

/// The emulator a case runs against: DataBrew with Amazon S3, IAM and KMS beside it, the
/// bucket and input object staged, one dataset created, and the job role held in IAM.
async fn given_emulator(dataset: &str) -> (Emulator, String) {
    let emulator = Emulator::with_object_store_iam_and_kms();
    emulator.given_bucket(BUCKET).await;
    emulator.given_object(BUCKET, INPUT_KEY, INPUT_CSV).await;
    let created = emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({"Name": dataset, "Input": s3_input(INPUT_KEY), "Format": "CSV"})),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the dataset the jobs act upon must be created, got {} {:?}",
        created.status, created.body
    );
    let role_arn = emulator.given_role(ROLE_NAME, &databrew_trust()).await;
    (emulator, role_arn)
}

/// Which operation stores the encryption configuration a row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobWrite {
    ProfileCreate,
    RecipeCreate,
    ProfileUpdate,
    RecipeUpdate,
}

impl JobWrite {
    /// Whether this write stores a PROFILE job, whose destination is the single
    /// `OutputLocation` rather than a list of `Outputs`.
    fn is_profile(self) -> bool {
        matches!(self, Self::ProfileCreate | Self::ProfileUpdate)
    }

    /// Whether this write MODIFIES a job that must already exist.
    fn is_update(self) -> bool {
        matches!(self, Self::ProfileUpdate | Self::RecipeUpdate)
    }
}

/// Perform one job write: the modelled method and URI of the operation, carrying the role,
/// the destination the probe writes into and the encryption the row asks for.
async fn job_write(
    emulator: &Emulator,
    write: JobWrite,
    name: &str,
    dataset: &str,
    role_arn: &str,
    output_key: &str,
    encryption: &Value,
) -> Reply {
    let mut body = json!({"RoleArn": role_arn});
    if write.is_profile() {
        body["OutputLocation"] = json!({"Bucket": BUCKET, "Key": output_key});
    } else {
        body["Outputs"] = json!([{
            "Format": "CSV",
            "Location": {"Bucket": BUCKET, "Key": output_key},
            "Overwrite": true,
        }]);
    }
    if !write.is_update() {
        body["Name"] = json!(name);
        body["DatasetName"] = json!(dataset);
    }
    for (member, value) in encryption.as_object().expect("the encryption is an object") {
        body[member] = value.clone();
    }
    let (method, uri) = match write {
        JobWrite::ProfileCreate => ("POST", "/profileJobs".to_string()),
        JobWrite::RecipeCreate => ("POST", "/recipeJobs".to_string()),
        JobWrite::ProfileUpdate => ("PUT", format!("/profileJobs/{}", label(name))),
        JobWrite::RecipeUpdate => ("PUT", format!("/recipeJobs/{}", label(name))),
    };
    emulator.call(method, &uri, Some(body)).await
}

/// Create the job an UPDATE row then modifies, under no encryption at all, so the row's own
/// refusal is the update's.
async fn given_job(emulator: &Emulator, write: JobWrite, name: &str, dataset: &str, role: &str) {
    let create = match write {
        JobWrite::ProfileUpdate => JobWrite::ProfileCreate,
        JobWrite::RecipeUpdate => JobWrite::RecipeCreate,
        other => other,
    };
    let created = job_write(
        emulator,
        create,
        name,
        dataset,
        role,
        "before/",
        &json!({}),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the job {write:?} modifies must be created first, got {} {:?}",
        created.status, created.body
    );
}

/// `DescribeJob`: `GET /jobs/{Name}`.
async fn describe_job(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call("GET", &format!("/jobs/{}", label(name)), None)
        .await
}

/// The names `ListJobs` reports for the account.
async fn listed_job_names(emulator: &Emulator) -> Vec<String> {
    let listed = emulator.call("GET", "/jobs", None).await;
    assert_eq!(
        listed.status, 200,
        "ListJobs must be served, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["Jobs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|job| job["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The whole sentence a job write refuses a key KMS resolves nothing under with.
fn unresolved_key_message(role_arn: &str, key_arn: &str, output_key: &str) -> String {
    format!(
        "{role_arn} received an error when calling s3:PutObject with key {key_arn} for location \
         s3://{BUCKET}/{output_key}. Error: Key '{key_arn}' does not exist"
    )
}

/// The whole sentence a job write refuses an unauthorized probe with: the service's own
/// wrapper around IAM's sentence about the session the probe is performed as.
fn access_denied_message(role_arn: &str, key_arn: &str, output_key: &str, clause: &str) -> String {
    let account = ::engine::emulator_account_id();
    format!(
        "Access denied to s3:PutObject with key {key_arn} for {role_arn} for location \
         s3://{BUCKET}/{output_key}. Error: User: \
         arn:aws:sts::{account}:assumed-role/{ROLE_NAME}/{PROBE_SESSION} is not authorized to \
         perform: {DATA_KEY_ACTION} on resource: {key_arn} {clause}"
    )
}

/// Every operation that stores a job's encryption configuration.
const EVERY_JOB_WRITE: [JobWrite; 4] = [
    JobWrite::ProfileCreate,
    JobWrite::RecipeCreate,
    JobWrite::ProfileUpdate,
    JobWrite::RecipeUpdate,
];

/// A job write naming a key KMS resolves nothing under is refused with the service's
/// `ValidationException`, and leaves the store exactly as it was.
///
/// The rows span the key-identifier forms KMS issues ARNs for — the hyphenated UUID of a
/// single-Region key id, the `mrk-` form of a multi-Region one, and a key ARN of another
/// Region, which is resolved at the endpoint THAT ARN names — and the destinations the probe
/// writes into.
#[tokio::test]
async fn a_job_write_naming_a_key_kms_resolves_nothing_under_is_refused() {
    let absent_keys = [
        (
            "a single-Region key id no key is held under",
            "profile/",
            format!(
                "arn:aws:kms:us-east-1:{}:key/00000000-0000-4000-8000-000000000000",
                ::engine::emulator_account_id()
            ),
        ),
        (
            "a multi-Region key id no key is held under",
            "out/deep/nested/",
            format!(
                "arn:aws:kms:us-east-1:{}:key/mrk-00112233445566778899aabbccddeeff",
                ::engine::emulator_account_id()
            ),
        ),
        (
            "a key ARN of another Region",
            "one.csv",
            format!(
                "arn:aws:kms:eu-west-2:{}:key/11111111-1111-4111-8111-111111111111",
                ::engine::emulator_account_id()
            ),
        ),
    ];

    for write in EVERY_JOB_WRITE {
        for (case, output_key, key_arn) in &absent_keys {
            let case = format!("{write:?} with {case}");
            let dataset = "probe-ds";
            let (emulator, role_arn) = given_emulator(dataset).await;
            // The role may use any key, so nothing but the key's own absence can refuse
            // the rows below.
            emulator
                .given_role_policy(ROLE_NAME, ROLE_POLICY_NAME, &key_use_policy("Allow", &["*"]))
                .await;
            let job = "probe-job";
            if write.is_update() {
                given_job(&emulator, write, job, dataset, &role_arn).await;
            }

            let answered = job_write(
                &emulator,
                write,
                job,
                dataset,
                &role_arn,
                output_key,
                &json!({"EncryptionMode": "SSE-KMS", "EncryptionKeyArn": key_arn}),
            )
            .await;
            assert_eq!(
                answered.status, 400,
                "case {case:?}: expected HTTP 400, got {} {:?}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.error_type.as_deref(),
                Some("ValidationException"),
                "case {case:?}: expected ValidationException, got {:?}",
                answered.error_type
            );
            assert_eq!(
                answered.error_message(),
                unresolved_key_message(&role_arn, key_arn, output_key),
                "case {case:?}: unexpected refusal message, got {:?}",
                answered.error_message()
            );

            // Nothing was stored: a create leaves the account holding no such job, and an
            // update leaves the job exactly as it stood.
            let described = describe_job(&emulator, job).await;
            if write.is_update() {
                assert_eq!(
                    described.status, 200,
                    "case {case:?}: the job the refused update names must still be held, got {} {:?}",
                    described.status, described.body
                );
                assert!(
                    described.is_absent("EncryptionMode") && described.is_absent("EncryptionKeyArn"),
                    "case {case:?}: the refused update must not have stored its encryption, got {:?}",
                    described.body
                );
            } else {
                assert_eq!(
                    described.status, 404,
                    "case {case:?}: the refused create must leave no job behind, got {} {:?}",
                    described.status, described.body
                );
                assert_eq!(
                    described.error_message(),
                    format!("Job {job} wasn't found."),
                    "case {case:?}: unexpected not-found message, got {:?}",
                    described.error_message()
                );
                assert!(
                    listed_job_names(&emulator).await.is_empty(),
                    "case {case:?}: ListJobs must hold no job the create refused"
                );
            }
        }
    }
}

/// A job write under a key the role may not draw a data key from is refused with the
/// service's `AccessDeniedException`, naming the session the probe is performed as — and the
/// same request is served once the role is granted that key.
///
/// The rows span what the role's own documents say about the key: a grant on another key
/// only (IAM's default deny), an explicit `Deny`, and a grant on the key itself.
#[tokio::test]
async fn a_job_write_under_a_key_the_role_may_not_use_is_refused() {
    // Each row: the case's name, the effect its statement states, whether that statement
    // names the key the write asks for, and the reason clause IAM's refusal then carries —
    // `None` where the write is served.
    let grants: [(&str, &str, bool, Option<&str>); 3] = [
        (
            "a grant on another key only",
            "Allow",
            false,
            Some("because no identity-based policy allows the kms:GenerateDataKey action"),
        ),
        (
            "an explicit deny of the key",
            "Deny",
            true,
            Some("with an explicit deny in an identity-based policy"),
        ),
        ("a grant on the key itself", "Allow", true, None),
    ];

    for write in EVERY_JOB_WRITE {
        for (case, effect, names_the_key, expected_clause) in grants {
            let case = format!("{write:?} with {case}");
            let dataset = "grant-ds";
            let (emulator, role_arn) = given_emulator(dataset).await;
            let granted = emulator.given_kms_key().await;
            let named = emulator.given_kms_key().await;
            let resources = if names_the_key {
                vec![named.as_str()]
            } else {
                vec![granted.as_str()]
            };
            emulator
                .given_role_policy(
                    ROLE_NAME,
                    ROLE_POLICY_NAME,
                    &key_use_policy(effect, &resources),
                )
                .await;
            let job = "grant-job";
            if write.is_update() {
                given_job(&emulator, write, job, dataset, &role_arn).await;
            }

            let answered = job_write(
                &emulator,
                write,
                job,
                dataset,
                &role_arn,
                "out/",
                &json!({"EncryptionMode": "SSE-KMS", "EncryptionKeyArn": named}),
            )
            .await;

            let Some(clause) = expected_clause else {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: a key the role may use must be served, got {} {:?}",
                    answered.status, answered.body
                );
                let described = describe_job(&emulator, job).await;
                assert_eq!(
                    (
                        described.text("EncryptionMode"),
                        described.text("EncryptionKeyArn")
                    ),
                    ("SSE-KMS".to_string(), named.clone()),
                    "case {case:?}: the stored job must report the encryption it was written \
                     with, got {:?}",
                    described.body
                );
                continue;
            };

            assert_eq!(
                answered.status, 403,
                "case {case:?}: expected HTTP 403, got {} {:?}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.error_type.as_deref(),
                Some("AccessDeniedException"),
                "case {case:?}: expected AccessDeniedException, got {:?}",
                answered.error_type
            );
            assert_eq!(
                answered.error_message(),
                access_denied_message(&role_arn, &named, "out/", clause),
                "case {case:?}: unexpected refusal message, got {:?}",
                answered.error_message()
            );
            if !write.is_update() {
                let described = describe_job(&emulator, job).await;
                assert_eq!(
                    described.status, 404,
                    "case {case:?}: the refused create must leave no job behind, got {} {:?}",
                    described.status, described.body
                );
            }

            // The byte-identical request is served once the role's own policy allows the key
            // the request names: the decision is the policy's, not the request's.
            emulator
                .given_role_policy(
                    ROLE_NAME,
                    ROLE_POLICY_NAME,
                    &key_use_policy("Allow", &[granted.as_str(), named.as_str()]),
                )
                .await;
            let retried = job_write(
                &emulator,
                write,
                job,
                dataset,
                &role_arn,
                "out/",
                &json!({"EncryptionMode": "SSE-KMS", "EncryptionKeyArn": named}),
            )
            .await;
            assert_eq!(
                retried.status, 200,
                "case {case:?}: the identical request must be served once the role is granted \
                 the key, got {} {:?}",
                retried.status, retried.body
            );
            let described = describe_job(&emulator, job).await;
            assert_eq!(
                (
                    described.text("EncryptionMode"),
                    described.text("EncryptionKeyArn")
                ),
                ("SSE-KMS".to_string(), named.clone()),
                "case {case:?}: the stored job must report the encryption it was written with, \
                 got {:?}",
                described.body
            );
        }
    }
}

/// What a write that the probe does not refuse carries, and why.
type ServedCase = (&'static str, Value);

/// A job write the probe has nothing to refuse is stored unchanged: the probe is performed
/// only for a job sealed under a KMS key the caller NAMED, and only what KMS and IAM answered
/// about that key can refuse it.
#[tokio::test]
async fn a_job_write_the_probe_does_not_refuse_is_stored() {
    let dataset = "served-ds";
    let (emulator, role_arn) = given_emulator(dataset).await;
    // A role provisioned out of band carries no permissions policy at all, so a policy set
    // that says nothing about the key is evidence about this store rather than about the
    // role: such a write is served.
    let live_key = emulator.given_kms_key().await;
    let cases: [ServedCase; 4] = [
        (
            "Amazon S3 managed keys",
            json!({"EncryptionMode": "SSE-S3"}),
        ),
        ("no encryption asked for", json!({})),
        (
            "SSE-KMS naming no key of its own",
            json!({"EncryptionMode": "SSE-KMS"}),
        ),
        (
            "SSE-KMS under a key KMS holds, the role carrying no policy",
            json!({"EncryptionMode": "SSE-KMS", "EncryptionKeyArn": live_key.clone()}),
        ),
    ];

    for (at, (case, encryption)) in cases.into_iter().enumerate() {
        for write in [JobWrite::ProfileCreate, JobWrite::RecipeCreate] {
            let job = format!("served-{at}-{write:?}");
            let answered = job_write(
                &emulator,
                write,
                &job,
                dataset,
                &role_arn,
                "served/",
                &encryption,
            )
            .await;
            assert_eq!(
                answered.status, 200,
                "case {case:?} on {write:?}: the write must be served, got {} {:?}",
                answered.status, answered.body
            );
            let described = describe_job(&emulator, &job).await;
            assert_eq!(
                described.status, 200,
                "case {case:?} on {write:?}: the stored job must be readable, got {} {:?}",
                described.status, described.body
            );
            assert_eq!(
                described.member("EncryptionMode"),
                encryption
                    .get("EncryptionMode")
                    .cloned()
                    .unwrap_or(Value::Null),
                "case {case:?} on {write:?}: the stored job must report the mode it was \
                 written with, got {:?}",
                described.body
            );
            assert_eq!(
                described.member("EncryptionKeyArn"),
                encryption
                    .get("EncryptionKeyArn")
                    .cloned()
                    .unwrap_or(Value::Null),
                "case {case:?} on {write:?}: the stored job must report the key it was \
                 written with, got {:?}",
                described.body
            );
        }
    }
}
