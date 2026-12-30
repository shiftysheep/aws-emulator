// SPDX-License-Identifier: CC0-1.0

//! A build STARTED BY A SCOPED CALLER, on the emulator a customer starts: the built binary on
//! its own TLS port, with every call signed as an SDK signs one.
//!
//! RULE under test: **a build is a terminal-state resource whoever started it. Whichever
//! principal's identity policy admitted the `StartBuild` — the account's own credential or a
//! vended session scoped to one project — the build it minted leaves its `QUEUED` phase, walks
//! its phases and settles on one of `StatusType`'s terminal values with `buildComplete` true,
//! `endTime` set and `currentPhase` `COMPLETED`; and the calls it makes while it runs are made
//! as its project's service role, so a grant on that role written over
//! `${codebuild:projectArn}` resolves to the project whose build is calling and its output
//! lands under that project's own prefix.**
//!
//! Why this suite is HERE: a build started this way reaches four services — IAM holds the
//! documents of both the caller and the build's own role, STS vends the session the call is
//! signed with, Amazon S3 holds the bucket the output lands in, CodeBuild runs the build — and
//! only the started binary exercises the run with all of them answering BEHIND ITS OWN FRONT
//! DOOR, where each request's signature is verified and the build's own `s3:PutObject` is made
//! by the running process against itself. The CodeBuild crate's own suites pin what the run
//! does in process; what this adds is that the same run settles for a caller that is not the
//! account.
//!
//! The rows differ along what the rule generalises over: which principal starts the build (a
//! scoped session, the account's own credential), and which project of the two the scoped
//! session's grant names — so the same document admits one project's build and refuses its
//! sibling's until it is granted too.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};
use crate::query_wire::{element, elements};
use crate::started_emulator::LOOK_INTERVAL;

/// How long a poll waits for the transition the clock owes the build. Generous: what is waited
/// for is the CONDITION (the build reporting itself complete), never an elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The file every build writes and declares as its one artifact, and what it holds.
const PRODUCED_FILE: &str = "result.txt";
/// See [`PRODUCED_FILE`].
const PRODUCED_CONTENTS: &str = "produced";

/// The `name` the output destination carries — "the name of the output artifact object".
const OUTPUT_NAME: &str = "bundle";

/// The `StatusType` a build that ran every command to a zero exit settles on.
const SUCCEEDED: &str = "SUCCEEDED";

/// A vended session credential, as `sts:AssumeRole` answers one.
struct Session {
    /// The access key id the session is presented by.
    key: String,
    /// Its secret. Signed with and never written to a file, a log or a response.
    secret: String,
    /// The security token that travels with the pair.
    token: String,
}

/// One CodeBuild call signed with the account's own published credential, which must be served.
fn codebuild(started: &Started, operation: &str, body: &Value) -> Value {
    let (status, text) = started.rpc(
        "codebuild",
        &format!("CodeBuild_20161006.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    assert_eq!(status, 200, "codebuild {operation} answered {status}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One CodeBuild call signed with `session`'s vended credential, answered with its status and
/// body text — which is how a SCOPED caller makes the same call.
fn codebuild_as(
    started: &Started,
    session: &Session,
    operation: &str,
    body: &Value,
) -> (u16, String) {
    let authority = started.authority();
    let bytes = body.to_string().into_bytes();
    let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes));
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{authority}/"))
        .header("host", format!("codebuild.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CodeBuild_20161006.{operation}"))
        .header("x-amz-content-sha256", digest)
        .body(bytes)
        .expect("a well-formed request");
    let signed = crate::sigv4_request_signing::signed_session_request(
        request,
        "codebuild",
        REGION,
        &session.key,
        &session.secret,
        Some(session.token.clone()),
    );
    let response = started
        .client()
        .execute(signed.try_into().expect("a request reqwest can send"))
        .unwrap_or_else(|error| panic!("nothing answered for {operation}: {error}"));
    let status = response.status().as_u16();
    (status, response.text().unwrap_or_default())
}

/// Create the role `name` trusting `trust`, and answer the ARN IAM holds it under.
fn role_trusting(started: &Started, name: &str, trust: &Value) -> String {
    let (status, body) = started.form_call(
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name),
            ("AssumeRolePolicyDocument", &trust.to_string()),
        ],
    );
    assert_eq!(
        status, 200,
        "setup: CreateRole({name:?}) answered {status}: {body}"
    );
    element(&body, "Arn")
}

/// Put `statements` in force as the one inline policy of the role `name`.
fn put_role_policy(started: &Started, name: &str, statements: Value) {
    let document = json!({"Version": "2012-10-17", "Statement": statements}).to_string();
    let (status, body) = started.form_call(
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "scoped-caller-permissions"),
            ("PolicyDocument", &document),
        ],
    );
    assert_eq!(
        status, 200,
        "setup: PutRolePolicy({name:?}) answered {status}: {body}"
    );
}

/// Assume `role_arn` and answer the session credential STS vended for it.
fn assumed(started: &Started, role_arn: &str) -> Session {
    let (status, body) = started.form_call(
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[("RoleArn", role_arn), ("RoleSessionName", "scoped-starter")],
    );
    assert_eq!(
        status, 200,
        "setup: AssumeRole({role_arn:?}) answered {status}: {body}"
    );
    Session {
        key: element(&body, "AccessKeyId"),
        secret: element(&body, "SecretAccessKey"),
        token: element(&body, "SessionToken"),
    }
}

/// Create the project `name` running as `role_arn`, and answer the ARN CodeBuild holds it under.
///
/// Its buildspec writes one file and declares exactly that file as its artifact; its log
/// delivery is DISABLED, so the only permission its run needs is the one its output write
/// performs.
fn create_project(started: &Started, name: &str, role_arn: &str) -> String {
    let buildspec = format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - echo {PRODUCED_CONTENTS} > \
         {PRODUCED_FILE}\nartifacts:\n  files:\n    - {PRODUCED_FILE}\n"
    );
    let created = codebuild(
        started,
        "CreateProject",
        &json!({
            "name": name,
            "source": {"type": "NO_SOURCE", "buildspec": buildspec},
            "artifacts": {"type": "NO_ARTIFACTS"},
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": role_arn,
            "logsConfig": {"cloudWatchLogs": {"status": "DISABLED"}},
            "timeoutInMinutes": 5,
        }),
    );
    created["project"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the project {name:?} reports its ARN, got {created}"))
        .to_string()
}

/// The `StartBuild` body that sends a build's output under `path` of `bucket`.
fn start_body(project: &str, bucket: &str, path: &str) -> Value {
    json!({
        "projectName": project,
        "artifactsOverride": {
            "type": "S3",
            "location": bucket,
            "path": path,
            "name": OUTPUT_NAME,
            "packaging": "NONE",
            "namespaceType": "NONE",
        },
    })
}

/// Look again at the build `id` until it reports itself complete, and answer that record.
fn settled(started: &Started, case: &str, id: &str) -> Value {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < giving_up_at {
        let read = codebuild(started, "BatchGetBuilds", &json!({"ids": [id]}));
        last = read["builds"][0].clone();
        if last["buildComplete"] == json!(true) {
            return last;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
    panic!("case {case:?}: the build {id} never reported itself complete; last read {last}");
}

/// The keys the bucket holds, as its own `ListObjectsV2` reports them.
fn object_keys(started: &Started, bucket: &str) -> Vec<String> {
    let (status, body) = started.s3("GET", &format!("/{bucket}?list-type=2"), "");
    assert_eq!(
        status, 200,
        "ListObjectsV2({bucket:?}) answered {status}: {body}"
    );
    elements(&body, "Key")
}

/// Assert that `build` reached its outcome: a terminal status, complete, with the terminal
/// phase marker and an end instant.
fn assert_settled(case: &str, build: &Value) {
    assert_eq!(
        build["buildStatus"],
        json!(SUCCEEDED),
        "case {case:?}: every command of this build exits zero, so it settles {SUCCEEDED}, \
         got {build}"
    );
    assert_eq!(
        build["currentPhase"],
        json!("COMPLETED"),
        "case {case:?}: a build that settled reports the terminal phase, got {build}"
    );
    assert!(
        build["endTime"].is_number(),
        "case {case:?}: a build that settled reports when it ended, got {build}"
    );
}

/// RULE: a build started by a session scoped to one project settles exactly as one the account
/// started, and its output lands under its own project's ARN because the grant on its service
/// role is read against the project whose build is calling.
#[test]
fn a_build_started_by_a_scoped_caller_settles_and_uploads_under_its_own_project_arn() {
    let started = Started::start();
    let bucket = "codebuild-scoped-caller";
    // `us-east-1` is the location a bucket with no `LocationConstraint` is created in, and the
    // one value the element may not carry, so the body is empty for it.
    let configuration = if REGION == "us-east-1" {
        String::new()
    } else {
        format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
        )
    };
    let (status, body) = started.s3("PUT", &format!("/{bucket}"), &configuration);
    assert_eq!(
        status, 200,
        "setup: CreateBucket({bucket:?}) answered {status}: {body}"
    );

    // The role every build of this suite RUNS AS: one role for both projects, so the only thing
    // that can decide their builds differently is the project each build belongs to. Its one
    // grant is written with the policy variable.
    let build_role_name = "scoped-caller-build-role";
    let build_role = role_trusting(
        &started,
        build_role_name,
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": "codebuild.amazonaws.com"},
                "Action": "sts:AssumeRole",
            }],
        }),
    );
    put_role_policy(
        &started,
        build_role_name,
        json!([
            {
                "Effect": "Allow",
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{bucket}/${{codebuild:projectArn}}/*"),
            },
            {
                "Effect": "Allow",
                "Action": ["s3:GetBucketAcl", "s3:GetBucketLocation"],
                "Resource": format!("arn:aws:s3:::{bucket}"),
            },
        ]),
    );

    let first = "scoped-caller-first";
    let sibling = "scoped-caller-sibling";
    let first_arn = create_project(&started, first, &build_role);
    let sibling_arn = create_project(&started, sibling, &build_role);

    // The principal that STARTS the builds: a role this account may assume, granted
    // `codebuild:StartBuild` on the first project's ARN and on nothing else.
    let starter_name = "scoped-caller-starter";
    let starter = role_trusting(
        &started,
        starter_name,
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID)},
                "Action": "sts:AssumeRole",
            }],
        }),
    );
    put_role_policy(
        &started,
        starter_name,
        json!([{
            "Effect": "Allow",
            "Action": "codebuild:StartBuild",
            "Resource": first_arn.clone(),
        }]),
    );
    let session = assumed(&started, &starter);

    // The sibling the session holds no grant for is refused, and nothing of it is started.
    let (status, refused) = codebuild_as(
        &started,
        &session,
        "StartBuild",
        &start_body(sibling, bucket, &sibling_arn),
    );
    assert_eq!(
        status, 403,
        "a session holding no grant on {sibling} is refused its StartBuild, got {refused}"
    );
    assert!(
        refused.contains("AccessDeniedException"),
        "the refusal is an AccessDeniedException, got {refused}"
    );

    // The project the session IS granted starts, and the build it minted settles.
    let case = "the scoped session's own project";
    let (status, text) = codebuild_as(
        &started,
        &session,
        "StartBuild",
        &start_body(first, bucket, &first_arn),
    );
    assert_eq!(status, 200, "case {case:?}: StartBuild answered {status}: {text}");
    let begun: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let id = begun["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: StartBuild must mint a build, got {begun}"))
        .to_string();
    let build = settled(&started, case, &id);
    assert_settled(case, &build);
    let first_key = format!("{first_arn}/{OUTPUT_NAME}/{PRODUCED_FILE}");
    assert_eq!(
        object_keys(&started, bucket),
        vec![first_key.clone()],
        "case {case:?}: expected the artifact at {first_key}, with {build}"
    );

    // The same document, granted the sibling too: that project's build settles as well, and its
    // output lands under ITS own project ARN — the variable stands for the project whose build
    // is calling.
    put_role_policy(
        &started,
        starter_name,
        json!([{
            "Effect": "Allow",
            "Action": "codebuild:StartBuild",
            "Resource": [first_arn.clone(), sibling_arn.clone()],
        }]),
    );
    let case = "the sibling, once the session is granted it";
    let (status, text) = codebuild_as(
        &started,
        &session,
        "StartBuild",
        &start_body(sibling, bucket, &sibling_arn),
    );
    assert_eq!(status, 200, "case {case:?}: StartBuild answered {status}: {text}");
    let begun: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let id = begun["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: StartBuild must mint a build, got {begun}"))
        .to_string();
    let build = settled(&started, case, &id);
    assert_settled(case, &build);
    let sibling_key = format!("{sibling_arn}/{OUTPUT_NAME}/{PRODUCED_FILE}");
    let mut expected = vec![first_key, sibling_key.clone()];
    expected.sort();
    let mut held = object_keys(&started, bucket);
    held.sort();
    assert_eq!(
        held, expected,
        "case {case:?}: expected each project's artifact under its own ARN, with {build}"
    );
}
