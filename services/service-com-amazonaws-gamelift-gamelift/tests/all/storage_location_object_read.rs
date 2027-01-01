// SPDX-License-Identifier: CC0-1.0

//! Whether this service may FETCH the files at a storage location of the caller's own: the
//! permissions in force on the IAM role that location names decide it.
//!
//! RULE: the files at a caller-owned `S3Location` are read ACTING AS the role the location
//! names ("the Amazon Resource Name (ARN) for an IAM role that allows Amazon GameLift Servers
//! to access the S3 bucket"), so that read is authorized against the permissions in force on
//! the role — its own identity-based documents and the bucket's own policy, which within one
//! account IAM weighs TOGETHER. An operation handed a location whose role is allowed no read
//! of the named object therefore refuses the request with the modelled
//! `InvalidRequestException` at HTTP 400 and records nothing, exactly as one whose role it
//! cannot assume does ([`super::storage_location_role_trust`]).
//!
//! Only an ANSWER refuses: the question is put to the role IAM HOLDS, so a location naming a
//! role this account's IAM holds nothing under — a role provisioned out of band — is served.
//! What a role IAM does hold may do is settled by the documents in force on it, and a policy set
//! that allows the read nowhere allows nothing: the permissions on a call made under a role are
//! the role's own.
//!
//! The rows differ along what the rule generalises over: which action the role's policy allows
//! (the read itself, a wildcard covering it, a listing that is not it), which resource it
//! allows it on (the object, every object of the bucket, another key), whether a statement
//! denies it outright, whether the role states any permissions at all, which document grants the
//! read (the role's own, the bucket's own), how the location addresses the object (the key's
//! current version, a pinned object version, which IAM authorizes under the version-scoped
//! action), and whether there is a role IAM holds to read at all.
//!
//! The harness (`GameLift`) is the one `hosting_loop` drives the production dispatch path with,
//! with Amazon S3 and IAM mounted on the same engine the way the router mounts every service;
//! every role is written through IAM's OWN `CreateRole` and `PutRolePolicy`, so the documents
//! this service reads are the ones a client stored.

use serde_json::{json, Value};

use super::aws_query_wire::elements;
use super::hosting_loop::{error_code, error_message, GameLift, REGION};

/// The caller-owned bucket every location below names.
const CALLER_BUCKET: &str = "my-own-preflight-builds";

/// The key the build files live at.
const OBJECT_KEY: &str = "server/build.zip";

/// Another key of the same bucket, which a grant scoped to it does not cover the build files.
const OTHER_KEY: &str = "server/other.zip";

/// An `OperatingSystem` from the model's own enum (`smithy_query shape=OperatingSystem`).
const OPERATING_SYSTEM: &str = "AMAZON_LINUX_2023";

/// A `NodeJsVersion` the create of a script from a caller-owned location must name
/// (`smithy_query shape=NodeJsVersion`, "the valid values are 10.x | 24.x").
const NODE_JS_VERSION: &str = "24.x";

/// The sentence the service words this refusal with, which is the one under test: it names both
/// conditions the fetch needs met, with the Region the request was served in as its one variable
/// part.
fn refusal_message() -> String {
    format!(
        "Provided resource is not accessible. Please ensure that the S3 object is hosted in \
         {REGION} region & the provided role has access to the file"
    )
}

/// The policy language version every document below declares, the current one IAM publishes.
const POLICY_VERSION: &str = "2012-10-17";

/// The build files every row's object holds.
const BUILD_FILES: &[u8] = b"PK\x03\x04preflight-build";

/// The ARN a policy names one of this bucket's objects by.
fn object_arn(key: &str) -> String {
    format!("arn:aws:s3:::{CALLER_BUCKET}/{key}")
}

/// Create [`CALLER_BUCKET`] and put the build files in it, through S3's own API.
async fn seed_objects(gamelift: &GameLift) {
    let body = format!(
        "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
         </CreateBucketConfiguration>"
    );
    let (status, response) = gamelift
        .s3("PUT", &format!("/{CALLER_BUCKET}"), body.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "the bucket {CALLER_BUCKET} must be created, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
    for key in [OBJECT_KEY, OTHER_KEY] {
        let (status, response) = gamelift
            .s3("PUT", &format!("/{CALLER_BUCKET}/{key}"), BUILD_FILES)
            .await;
        assert_eq!(
            status,
            200,
            "the files must upload to {CALLER_BUCKET}/{key}, got {status} with body {}",
            String::from_utf8_lossy(&response)
        );
    }
}

/// A trust document allowing this service's principal to assume the role, so every row below
/// differs in the role's PERMISSIONS and not in whether it can be assumed at all.
fn trusts_gamelift() -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "gamelift.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// One identity-based statement: `effect` for `actions` on `resources`.
fn statement(effect: &str, actions: Value, resources: Value) -> Value {
    json!({"Effect": effect, "Action": actions, "Resource": resources})
}

/// An identity policy document holding `statements`.
fn policy(statements: Vec<Value>) -> String {
    json!({"Version": POLICY_VERSION, "Statement": statements}).to_string()
}

/// Create the role `name` with [`trusts_gamelift`] as its trust document and, when one is
/// given, `permissions` as its inline policy — through IAM's own API — and answer the ARN IAM
/// holds it under.
async fn given_role(gamelift: &GameLift, case: &str, name: &str, permissions: Option<String>) -> String {
    let (status, created) = gamelift
        .iam(
            "CreateRole",
            &[
                ("RoleName", name),
                ("AssumeRolePolicyDocument", &trusts_gamelift()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be created in IAM first, got {status} {created}"
    );
    if let Some(document) = permissions {
        let (status, written) = gamelift
            .iam(
                "PutRolePolicy",
                &[
                    ("RoleName", name),
                    ("PolicyName", "storage-location-access"),
                    ("PolicyDocument", &document),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the role's permissions must be stored, got {status} {written}"
        );
    }
    elements(&created, "Arn")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole answers the role's Arn, got {created}"))
}

/// The ARN IAM holds a role of this account under, for a row whose role is never created.
fn unheld_role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// A caller-owned storage location naming the three members the operation documents as
/// required, with `role` as its `RoleArn`.
fn caller_location(role: &str, key: &str) -> Value {
    json!({"Bucket": CALLER_BUCKET, "Key": key, "RoleArn": role})
}

/// What the permissions in force say about this service reading the object a location names, as
/// far as the request naming that location is concerned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    /// The read is allowed, or nothing was established about it, so the request is served.
    Served,
    /// The permissions in force withhold the read, so the request is refused.
    Refused,
}

/// One role's permissions and the verdict they earn a request naming that role.
struct Case {
    label: &'static str,
    role_name: &'static str,
    /// The role's inline policy, or `None` for a role carrying none.
    permissions: Option<String>,
    /// `false` for a row whose `RoleArn` names no role this account holds at all.
    held: bool,
    verdict: Verdict,
}

/// Every row of the rule (see the module docs).
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "the read of the very object the location names",
            role_name: "PreflightReadsTheObject",
            permissions: Some(policy(vec![statement(
                "Allow",
                json!("s3:GetObject"),
                json!(object_arn(OBJECT_KEY)),
            )])),
            held: true,
            verdict: Verdict::Served,
        },
        Case {
            label: "the read of every object of the bucket",
            role_name: "PreflightReadsTheBucket",
            permissions: Some(policy(vec![statement(
                "Allow",
                json!("s3:GetObject"),
                json!(object_arn("*")),
            )])),
            held: true,
            verdict: Verdict::Served,
        },
        Case {
            label: "a wildcard action covering the read",
            role_name: "PreflightWildcardAction",
            permissions: Some(policy(vec![statement(
                "Allow",
                json!("s3:*"),
                json!(object_arn("*")),
            )])),
            held: true,
            verdict: Verdict::Served,
        },
        Case {
            label: "the listing of the bucket only, which is not the read",
            role_name: "PreflightListsOnly",
            permissions: Some(policy(vec![statement(
                "Allow",
                json!("s3:ListBucket"),
                json!(format!("arn:aws:s3:::{CALLER_BUCKET}")),
            )])),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "the read of another key of the same bucket only",
            role_name: "PreflightReadsAnotherKey",
            permissions: Some(policy(vec![statement(
                "Allow",
                json!("s3:GetObject"),
                json!(object_arn(OTHER_KEY)),
            )])),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "the read allowed and explicitly denied beside it",
            role_name: "PreflightDeniesTheRead",
            permissions: Some(policy(vec![
                statement("Allow", json!("s3:GetObject"), json!(object_arn("*"))),
                statement("Deny", json!("s3:GetObject"), json!(object_arn(OBJECT_KEY))),
            ])),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "a role stating no permissions at all, which allow nothing",
            role_name: "PreflightUnstatedPermissions",
            permissions: None,
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "a role ARN this account holds no role under",
            role_name: "PreflightUnheldRole",
            permissions: None,
            held: false,
            verdict: Verdict::Served,
        },
    ]
}

/// Every `Name` the account's builds are listed under, across every page.
async fn listed_build_names(gamelift: &GameLift) -> Vec<String> {
    let mut names = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(token) = &next {
            request["NextToken"] = json!(token);
        }
        let page = gamelift.ok("ListBuilds", request).await;
        for build in page["Builds"]
            .as_array()
            .unwrap_or_else(|| panic!("ListBuilds must report a Builds list, got {page}"))
        {
            names.push(build["Name"].as_str().unwrap_or_default().to_string());
        }
        match page["NextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => return names,
        }
    }
}

/// `CreateBuild` serves a caller-owned storage location whose role may read the object it names
/// and refuses one whose role may not, leaving no build behind when it refuses.
#[tokio::test]
async fn create_build_refuses_a_storage_location_whose_role_cannot_read_the_object() {
    let gamelift = GameLift::new();
    seed_objects(&gamelift).await;
    let cases = cases();

    let mut served: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for case in &cases {
        let label = case.label;
        let arn = if case.held {
            given_role(&gamelift, label, case.role_name, case.permissions.clone()).await
        } else {
            unheld_role_arn(case.role_name)
        };
        let name = format!("build-for-{}", case.role_name);
        let request = json!({
            "Name": name,
            "Version": "1.0.0",
            "OperatingSystem": OPERATING_SYSTEM,
            "ServerSdkVersion": "5.2.0",
            "StorageLocation": caller_location(&arn, OBJECT_KEY),
        });
        let (status, body) = gamelift.call("CreateBuild", &request).await;
        match case.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: expected the create to be served with HTTP 200, got {status} \
                     with body {body}"
                );
                served.push(name);
            }
            Verdict::Refused => {
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str(), error_message(&body).as_str()),
                    (400, "InvalidRequestException", refusal_message().as_str()),
                    "case {label:?}: expected the modelled refusal, got {status} {code} with body \
                     {body}"
                );
                refused.push(name);
            }
        }
    }

    // A refused create records NOTHING, while every served one is held.
    let listed = listed_build_names(&gamelift).await;
    for name in &served {
        assert!(
            listed.contains(name),
            "case {name:?}: a served create must leave a build behind, got {listed:?}"
        );
    }
    for name in &refused {
        assert!(
            !listed.contains(name),
            "case {name:?}: a refused create must leave no build behind, got {listed:?}"
        );
    }
    assert!(
        !served.is_empty() && !refused.is_empty(),
        "the table must cover both verdicts, got {} served and {} refused",
        served.len(),
        refused.len()
    );
}

/// A grant in the BUCKET's own policy is a document in force on the read just as the role's own
/// are: within one account an `Allow` from either side permits the fetch, and an explicit `Deny`
/// from either withholds it.
///
/// The rows differ along which document says what: a bucket policy that grants the role the
/// read its own policies do not, and one that denies a read its own policies allow.
#[tokio::test]
async fn the_buckets_own_policy_is_in_force_on_the_build_fetch() {
    let gamelift = GameLift::new();
    seed_objects(&gamelift).await;

    // (case, the role's own statements, the bucket's own statements, the verdict)
    let rows: Vec<(&str, Option<String>, Option<Value>, Verdict)> = vec![
        (
            "the bucket grants the read the role's own policies withhold",
            Some(policy(vec![statement(
                "Allow",
                json!("s3:ListBucket"),
                json!(format!("arn:aws:s3:::{CALLER_BUCKET}")),
            )])),
            Some(json!("Allow")),
            Verdict::Served,
        ),
        (
            "the bucket denies the read the role's own policies allow",
            Some(policy(vec![statement(
                "Allow",
                json!("s3:GetObject"),
                json!(object_arn("*")),
            )])),
            Some(json!("Deny")),
            Verdict::Refused,
        ),
    ];

    for (index, (case, permissions, effect, verdict)) in rows.into_iter().enumerate() {
        let role_name = format!("PreflightBucketPolicy{index}");
        let arn = given_role(&gamelift, case, &role_name, permissions).await;
        if let Some(effect) = effect {
            let document = json!({
                "Version": POLICY_VERSION,
                "Statement": [{
                    "Effect": effect,
                    "Principal": {"AWS": arn},
                    "Action": "s3:GetObject",
                    "Resource": object_arn("*"),
                }],
            })
            .to_string();
            let (status, response) = gamelift
                .s3(
                    "PUT",
                    &format!("/{CALLER_BUCKET}?policy"),
                    document.as_bytes(),
                )
                .await;
            assert!(
                (200..300).contains(&status),
                "case {case:?}: the bucket policy must be stored, got {status} with body {}",
                String::from_utf8_lossy(&response)
            );
        }

        let (status, body) = gamelift
            .call(
                "CreateBuild",
                &json!({
                    "Name": format!("bucket-policy-{index}"),
                    "OperatingSystem": OPERATING_SYSTEM,
                    "StorageLocation": caller_location(&arn, OBJECT_KEY),
                }),
            )
            .await;
        match verdict {
            Verdict::Served => assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with body {body}"
            ),
            Verdict::Refused => {
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str(), error_message(&body).as_str()),
                    (400, "InvalidRequestException", refusal_message().as_str()),
                    "case {case:?}: expected the modelled refusal, got {status} {code} with body \
                     {body}"
                );
            }
        }
    }
}

/// A location that PINS an object version is fetched under the VERSION-scoped read, so a role
/// allowed only the plain read of the key cannot fetch a pinned version while one allowed the
/// version-scoped read can.
#[tokio::test]
async fn a_pinned_object_version_is_fetched_under_the_version_scoped_read() {
    let gamelift = GameLift::new();
    seed_objects(&gamelift).await;
    // Versioning, so the key carries a version id a location can pin at all.
    let (status, response) = gamelift
        .s3(
            "PUT",
            &format!("/{CALLER_BUCKET}?versioning"),
            b"<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>",
        )
        .await;
    assert_eq!(
        status,
        200,
        "versioning must be enabled on {CALLER_BUCKET}, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
    let (status, response) = gamelift
        .s3("PUT", &format!("/{CALLER_BUCKET}/{OBJECT_KEY}"), BUILD_FILES)
        .await;
    assert_eq!(
        status,
        200,
        "the pinned version must be written, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
    let (status, listing) = gamelift
        .s3("GET", &format!("/{CALLER_BUCKET}?versions"), b"")
        .await;
    let listing = String::from_utf8_lossy(&listing).to_string();
    assert_eq!(
        status, 200,
        "the version listing must be served, got {status} with body {listing}"
    );
    let version_id = elements(&listing, "VersionId")
        .into_iter()
        .find(|id| id != "null")
        .unwrap_or_else(|| panic!("a versioning-enabled bucket mints an id, got {listing}"));

    // (case, the action the role's policy allows, the verdict a PINNED location earns)
    let rows = [
        (
            "the plain read only, which does not cover a pinned version",
            "s3:GetObject",
            Verdict::Refused,
        ),
        (
            "the version-scoped read a pinned fetch is authorized under",
            "s3:GetObjectVersion",
            Verdict::Served,
        ),
    ];
    for (index, (case, action, verdict)) in rows.into_iter().enumerate() {
        let role_name = format!("PreflightPinnedVersion{index}");
        let arn = given_role(
            &gamelift,
            case,
            &role_name,
            Some(policy(vec![statement(
                "Allow",
                json!(action),
                json!(object_arn("*")),
            )])),
        )
        .await;
        let mut location = caller_location(&arn, OBJECT_KEY);
        location["ObjectVersion"] = json!(version_id);
        let (status, body) = gamelift
            .call(
                "CreateBuild",
                &json!({
                    "Name": format!("pinned-{index}"),
                    "OperatingSystem": OPERATING_SYSTEM,
                    "StorageLocation": location,
                }),
            )
            .await;
        match verdict {
            Verdict::Served => assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with body {body}"
            ),
            Verdict::Refused => {
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str(), error_message(&body).as_str()),
                    (400, "InvalidRequestException", refusal_message().as_str()),
                    "case {case:?}: expected the modelled refusal, got {status} {code} with body \
                     {body}"
                );
            }
        }
    }
}

/// The same rule holds for every operation handed a caller-owned storage location: `CreateScript`
/// and `UpdateScript` refuse one whose role may not read the object it names and serve one whose
/// role may.
#[tokio::test]
async fn the_script_operations_hold_a_storage_location_to_the_same_object_read() {
    let gamelift = GameLift::new();
    seed_objects(&gamelift).await;

    // One script to revise, created from a local zip file so its own create names no role.
    let script_id = gamelift
        .ok(
            "CreateScript",
            json!({
                "Name": "preflight-script",
                "Version": "1.0.0",
                "ZipFile": aws_smithy_types::base64::encode(b"PK\x03\x04script"),
            }),
        )
        .await["Script"]["ScriptId"]
        .as_str()
        .expect("CreateScript must report a ScriptId")
        .to_string();

    // (case, the role's inline policy, the verdict)
    let rows: Vec<(&str, Option<String>, Verdict)> = vec![
        (
            "a role allowed the read of the object",
            Some(policy(vec![statement(
                "Allow",
                json!("s3:GetObject"),
                json!(object_arn("*")),
            )])),
            Verdict::Served,
        ),
        (
            "a role allowed no read of the object",
            Some(policy(vec![statement(
                "Allow",
                json!("s3:ListBucket"),
                json!(format!("arn:aws:s3:::{CALLER_BUCKET}")),
            )])),
            Verdict::Refused,
        ),
    ];

    for (index, (case, permissions, verdict)) in rows.into_iter().enumerate() {
        let role_name = format!("PreflightScriptRole{index}");
        let arn = given_role(&gamelift, case, &role_name, permissions).await;
        let location = caller_location(&arn, OBJECT_KEY);
        let (create_status, create_body) = gamelift
            .call(
                "CreateScript",
                &json!({
                    "Name": format!("script-{index}"),
                    "Version": "1.0.0",
                    "NodeJsVersion": NODE_JS_VERSION,
                    "StorageLocation": location,
                }),
            )
            .await;
        let (update_status, update_body) = gamelift
            .call(
                "UpdateScript",
                &json!({
                    "ScriptId": script_id,
                    "Version": format!("2.{index}.0"),
                    "StorageLocation": location,
                }),
            )
            .await;
        match verdict {
            Verdict::Served => assert_eq!(
                (create_status, update_status),
                (200, 200),
                "case {case:?}: expected both script calls to be served, got {create_status} with \
                 body {create_body} and {update_status} with body {update_body}"
            ),
            Verdict::Refused => {
                for (operation, status, body) in [
                    ("CreateScript", create_status, &create_body),
                    ("UpdateScript", update_status, &update_body),
                ] {
                    let code = error_code(body);
                    assert_eq!(
                        (status, code.as_str(), error_message(body).as_str()),
                        (400, "InvalidRequestException", refusal_message().as_str()),
                        "case {case:?}: expected {operation} to answer the modelled refusal, got \
                         {status} {code} with body {body}"
                    );
                }
            }
        }
    }
}
