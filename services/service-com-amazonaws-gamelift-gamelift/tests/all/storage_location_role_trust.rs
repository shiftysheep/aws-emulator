// SPDX-License-Identifier: CC0-1.0

//! Whether this service may read the files at a storage location of the CALLER's own: the
//! trust policy of the IAM role that location names decides it.
//!
//! `S3Location$RoleArn` is "the Amazon Resource Name (ARN) for an IAM role that allows Amazon
//! GameLift Servers to access the S3 bucket", so a request naming a role whose trust policy
//! withholds `sts:AssumeRole` from this service's principal names a location this service can
//! never read. Every operation handed such a location — `CreateBuild`, `CreateScript` and
//! `UpdateScript` — refuses that request with the modelled `InvalidRequestException` at HTTP
//! 400 and records nothing.
//!
//! The harness (`GameLift`) is the one `hosting_loop` drives the production dispatch path
//! with; the roles live in the IAM store of the one engine those services are mounted on,
//! which is the very store `iam:CreateRole` writes.

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State as IamState;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::{
    name_key, role_arn, DEFAULT_PATH,
};

use super::hosting_loop::{error_code, error_message, settle_due_transitions, GameLift, REGION};

/// The caller-owned bucket the build and script files of these cases live in.
const CALLER_BUCKET: &str = "my-own-trusted-builds";

/// The key every case points its storage location at.
const OBJECT_KEY: &str = "server/build.zip";

/// An `OperatingSystem` from the model's own enum (`smithy_query shape=OperatingSystem`).
const OPERATING_SYSTEM: &str = "AMAZON_LINUX_2023";

/// A `NodeJsVersion` the create of a script from a caller-owned location must name
/// (`smithy_query shape=NodeJsVersion`, "the valid values are 10.x | 24.x").
const NODE_JS_VERSION: &str = "24.x";

/// The status a build whose files the service has read reaches: `Build$Status` — "`READY` --
/// the game build has been successfully uploaded."
const STATUS_READY: &str = "READY";

/// The sentence the service words this refusal with, which is the one under test. Fixed text
/// in its entirety: it names neither the role nor the principal.
const REFUSAL_MESSAGE: &str = "GameLift cannot assume the role, access denied";

/// The policy language version every document below declares, the current one IAM publishes.
const POLICY_VERSION: &str = "2012-10-17";

/// Create [`CALLER_BUCKET`] and put the build files in it, through S3's own API.
async fn seed_object(gamelift: &GameLift) {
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
    let (status, response) = gamelift
        .s3(
            "PUT",
            &format!("/{CALLER_BUCKET}/{OBJECT_KEY}"),
            b"PK\x03\x04trusted-build",
        )
        .await;
    assert_eq!(
        status,
        200,
        "the build files must upload to {CALLER_BUCKET}/{OBJECT_KEY}, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
}

/// A trust-policy document with the statements `statements` names.
fn trust(statements: Value) -> String {
    json!({"Version": POLICY_VERSION, "Statement": statements}).to_string()
}

/// One statement: `effect` for the service principals `principals` performing the actions
/// `actions`.
fn statement(effect: &str, principals: Value, actions: Value) -> Value {
    json!({
        "Effect": effect,
        "Principal": {"Service": principals},
        "Action": actions,
    })
}

/// Seed the role `role_name` into the IAM store of the engine the services are mounted on —
/// the record `iam:CreateRole` writes — carrying `document` as its `AssumeRolePolicyDocument`,
/// and answer the ARN the store holds it under.
fn seed_role(gamelift: &GameLift, role_name: &str, document: Option<String>) -> String {
    let arn = role_arn(DEFAULT_PATH, role_name);
    let state = gamelift.engine().state::<IamState>();
    state.lock().roles.insert(
        name_key(role_name),
        Role {
            path: DEFAULT_PATH.to_string(),
            role_name: role_name.to_string(),
            role_id: format!("AROA{}", role_name.to_uppercase()),
            arn: arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            assume_role_policy_document: document,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    arn
}

/// A caller-owned storage location naming the three members the operation documents as
/// required, with `role` as its `RoleArn`.
fn caller_location(role: &str) -> Value {
    json!({"Bucket": CALLER_BUCKET, "Key": OBJECT_KEY, "RoleArn": role})
}

/// What a trust document says about this service assuming the role it is attached to, as far
/// as the request that names the role is concerned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    /// The role may be assumed, so the request is served.
    Served,
    /// The trust policy withholds the assume, so the request is refused.
    Refused,
}

/// One trust document and the verdict it earns a request that names the role carrying it.
struct Case {
    label: &'static str,
    role_name: &'static str,
    /// The role's `AssumeRolePolicyDocument`, or `None` for a role carrying none.
    document: Option<String>,
    /// `false` for a case whose `RoleArn` names no role this account holds at all, where the
    /// role is not seeded into the store.
    held: bool,
    verdict: Verdict,
}

/// Every row of the rule: what IAM answers about the role a caller-owned storage location names —
/// whether it holds the role at all, and what the trust document it reports for it says about this
/// service assuming it — and nothing else, decides whether the request is served or refused.
///
/// The rows differ along what the rule generalises over: the effect the statement carries, which
/// principals it names and in which form (one string or a list, and the casing IAM compares
/// case-insensitively), which actions it names (the assume action itself, a wildcard covering it,
/// and an action that is not it), how many statements the document holds, and whether there is a
/// readable document — or a role IAM holds at all — to read.
fn cases() -> Vec<Case> {
    let assume = json!("sts:AssumeRole");
    vec![
        Case {
            label: "the service principal is allowed the assume",
            role_name: "GameLiftTrusted",
            document: Some(trust(json!([statement(
                "Allow",
                json!("gamelift.amazonaws.com"),
                assume.clone()
            )]))),
            held: true,
            verdict: Verdict::Served,
        },
        Case {
            label: "only another service principal is allowed the assume",
            role_name: "Ec2OnlyTrusted",
            document: Some(trust(json!([statement(
                "Allow",
                json!("ec2.amazonaws.com"),
                assume.clone()
            )]))),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "the service principal is one of a list of allowed principals",
            role_name: "GameLiftAmongOthers",
            document: Some(trust(json!([statement(
                "Allow",
                json!(["ec2.amazonaws.com", "gamelift.amazonaws.com"]),
                assume.clone()
            )]))),
            held: true,
            verdict: Verdict::Served,
        },
        Case {
            label: "the allowed principal is spelled in another case",
            role_name: "GameLiftOtherCase",
            document: Some(trust(json!([statement(
                "Allow",
                json!("GameLift.AmazonAWS.com"),
                assume.clone()
            )]))),
            held: true,
            verdict: Verdict::Served,
        },
        Case {
            label: "a wildcard action covers the assume",
            role_name: "GameLiftWildcardAction",
            document: Some(trust(json!([statement(
                "Allow",
                json!("gamelift.amazonaws.com"),
                json!("sts:*")
            )]))),
            held: true,
            verdict: Verdict::Served,
        },
        Case {
            label: "the service principal is allowed some other action only",
            role_name: "GameLiftTagSessionOnly",
            document: Some(trust(json!([statement(
                "Allow",
                json!("gamelift.amazonaws.com"),
                json!("sts:TagSession")
            )]))),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "an explicit deny of the service principal beside an allow",
            role_name: "GameLiftDenied",
            document: Some(trust(json!([
                statement("Allow", json!("gamelift.amazonaws.com"), assume.clone()),
                statement("Deny", json!("gamelift.amazonaws.com"), assume.clone()),
            ]))),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "a policy holding no statement at all",
            role_name: "GameLiftNoStatements",
            document: Some(trust(json!([]))),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "a held role carrying a document that is not a policy",
            role_name: "GameLiftUnreadableTrust",
            document: Some("not a policy document".to_string()),
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "a held role carrying no trust document",
            role_name: "GameLiftNoTrust",
            document: None,
            held: true,
            verdict: Verdict::Refused,
        },
        Case {
            label: "a role ARN this account holds no role under",
            role_name: "GameLiftUnheld",
            document: None,
            held: false,
            verdict: Verdict::Served,
        },
    ]
}

/// Seed every case's role and answer the ARN each case's request names.
fn seed_roles(gamelift: &GameLift, cases: &[Case]) -> Vec<String> {
    cases
        .iter()
        .map(|case| {
            if case.held {
                seed_role(gamelift, case.role_name, case.document.clone())
            } else {
                role_arn(DEFAULT_PATH, case.role_name)
            }
        })
        .collect()
}

/// Grant every HELD role the read of the files at the storage location, through IAM's own
/// `PutRolePolicy`.
///
/// What these rows are about is the TRUST document and nothing else, and the permissions in
/// force on the role decide a second question of their own — whether this service may read the
/// object once it has assumed the role ([`super::storage_location_object_read`]) — so every
/// role here is allowed that read and the verdicts below turn on the trust alone.
async fn grant_object_read(gamelift: &GameLift, cases: &[Case]) {
    let document = json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{CALLER_BUCKET}/*"),
        }],
    })
    .to_string();
    for case in cases.iter().filter(|case| case.held) {
        let (status, written) = gamelift
            .iam(
                "PutRolePolicy",
                &[
                    ("RoleName", case.role_name),
                    ("PolicyName", "storage-location-read"),
                    ("PolicyDocument", &document),
                ],
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {:?}: the role's permissions must be stored, got {status} {written}",
            case.label
        );
    }
}

/// Every `BuildId` the account's builds are listed under, across every page.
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

/// `CreateBuild` serves a caller-owned storage location whose role this service may assume and
/// refuses one whose role it may not, leaving no build behind when it refuses.
#[tokio::test]
async fn create_build_refuses_a_storage_location_role_it_cannot_assume() {
    let gamelift = GameLift::new();
    seed_object(&gamelift).await;
    let cases = cases();
    let arns = seed_roles(&gamelift, &cases);
    grant_object_read(&gamelift, &cases).await;

    let mut served: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for (case, arn) in cases.iter().zip(&arns) {
        let label = case.label;
        let name = format!("build-for-{}", case.role_name);
        let request = json!({
            "Name": name,
            "Version": "1.0.0",
            "OperatingSystem": OPERATING_SYSTEM,
            "ServerSdkVersion": "5.2.0",
            "StorageLocation": caller_location(arn),
        });
        let (status, body) = gamelift.call("CreateBuild", &request).await;
        match case.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: expected the create to be served with HTTP 200, got {status} \
                     with body {body}"
                );
                assert_eq!(
                    body["Build"]["Name"],
                    json!(name),
                    "case {label:?}: expected the created build to carry the requested name, got \
                     {body}"
                );
                assert_eq!(
                    body["StorageLocation"],
                    caller_location(arn),
                    "case {label:?}: expected the caller's own location to be echoed, got {body}"
                );
                served.push(name);
            }
            Verdict::Refused => {
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str(), error_message(&body).as_str()),
                    (400, "InvalidRequestException", REFUSAL_MESSAGE),
                    "case {label:?}: expected the modelled refusal, got {status} {code} with body \
                     {body}"
                );
                refused.push(name);
            }
        }
    }

    // A refused create records NOTHING: no build of the account carries the name it asked
    // for, while every served one is held.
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

    // The build created from the trusted role's location is READY once the service has read
    // the files, which is what makes the served half a usable build and not just a 200.
    settle_due_transitions(&gamelift);
    let trusted = gamelift
        .ok("ListBuilds", json!({"Status": STATUS_READY}))
        .await;
    let ready: Vec<String> = trusted["Builds"]
        .as_array()
        .unwrap_or_else(|| panic!("ListBuilds must report a Builds list, got {trusted}"))
        .iter()
        .map(|build| build["Name"].as_str().unwrap_or_default().to_string())
        .collect();
    for name in &served {
        assert!(
            ready.contains(name),
            "case {name:?}: a build created from readable files must reach {STATUS_READY}, got \
             {ready:?}"
        );
    }
}

/// The same rule holds for the script operations handed a caller-owned storage location:
/// `CreateScript` refuses one whose role this service may not assume, and `UpdateScript` refuses
/// a revision pointed at such a location, leaving the version and the storage location the stored
/// script carries where the served revisions left them.
#[tokio::test]
async fn the_script_operations_hold_a_storage_location_role_to_the_same_trust() {
    let gamelift = GameLift::new();
    seed_object(&gamelift).await;
    let cases = cases();
    let arns = seed_roles(&gamelift, &cases);
    grant_object_read(&gamelift, &cases).await;

    // One script to update, created from a local zip file so its own create names no role.
    let created = gamelift
        .ok(
            "CreateScript",
            json!({
                "Name": "revised-script",
                "Version": "1.0.0",
                "ZipFile": aws_smithy_types::base64::encode(b"PK\x03\x04script"),
            }),
        )
        .await["Script"]
        .clone();
    let script_id = created["ScriptId"]
        .as_str()
        .expect("CreateScript must report a ScriptId")
        .to_string();
    // What the stored script reports now, which only a SERVED update moves: the version and the
    // storage location the create left on it.
    let mut expected_version = created["Version"].clone();
    let mut expected_location = created["StorageLocation"].clone();

    for (index, (case, arn)) in cases.iter().zip(&arns).enumerate() {
        let label = case.label;
        let location = caller_location(arn);
        // Each update asks for a version of its own, so a refusal that nevertheless applied the
        // update is visible in the stored record rather than hidden by an unchanged field.
        let version = json!(format!("2.{index}.0"));

        let (status, body) = gamelift
            .call(
                "CreateScript",
                &json!({
                    "Name": format!("script-for-{}", case.role_name),
                    "Version": "1.0.0",
                    "NodeJsVersion": NODE_JS_VERSION,
                    "StorageLocation": location,
                }),
            )
            .await;
        let (status_update, body_update) = gamelift
            .call(
                "UpdateScript",
                &json!({
                    "ScriptId": script_id,
                    "Version": version,
                    "StorageLocation": location,
                }),
            )
            .await;

        match case.verdict {
            Verdict::Served => {
                assert_eq!(
                    (status, status_update),
                    (200, 200),
                    "case {label:?}: expected both script calls to be served, got {status} with \
                     body {body} and {status_update} with body {body_update}"
                );
                expected_version = version;
                expected_location = location.clone();
            }
            Verdict::Refused => {
                for (operation, status, body) in [
                    ("CreateScript", status, &body),
                    ("UpdateScript", status_update, &body_update),
                ] {
                    let code = error_code(body);
                    assert_eq!(
                        (status, code.as_str(), error_message(body).as_str()),
                        (400, "InvalidRequestException", REFUSAL_MESSAGE),
                        "case {label:?}: expected {operation} to answer the modelled refusal, got \
                         {status} {code} with body {body}"
                    );
                }
            }
        }

        // The stored script carries exactly what the SERVED updates left on it: a refused update
        // moved neither the version it asked for nor the location it pointed at.
        let described = gamelift
            .ok("DescribeScript", json!({"ScriptId": script_id}))
            .await["Script"]
            .clone();
        assert_eq!(
            (
                described["Version"].clone(),
                described["StorageLocation"].clone()
            ),
            (expected_version.clone(), expected_location.clone()),
            "case {label:?}: expected the stored script to report the version and location the \
             served updates left, got {described}"
        );
    }
}

