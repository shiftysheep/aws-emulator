// SPDX-License-Identifier: CC0-1.0

//! The REGION a deployment's own calls are addressed in, with request authentication ON — the
//! setting a served emulator runs under, and the only one in which a call's credential scope is a
//! credential the services it reaches can resolve at all.
//!
//! RULE under test: **a call a resource provider makes to the service that owns a stack's
//! resource is addressed to the endpoint of the SAME Region it is signed for — the stack's own —
//! so a stack deployed in any Region creates and configures its resources there, whatever Region
//! this emulator treats as its default.** A regional endpoint names the Region the requests sent
//! to it are signed for; a call that addresses one Region's endpoint while signing for another
//! presents a credential scope that endpoint does not sign under, and the owning service refuses
//! it for its authorization header (Amazon S3 answers HTTP 400 `AuthorizationHeaderMalformed`)
//! rather than serving it.
//!
//! Why it matters: a client deploying outside this emulator's default Region otherwise watches
//! every stack that declares a bucket roll back — the resource failing for a mis-signed internal
//! request no AWS deployment ever makes, the bucket it half-created left undeletable, and the
//! RDS/IAM resources the template really is about never reached, so no estate deployed by
//! template is usable there at all.
//!
//! The rows differ along what the rule generalises over: the REGION the stack is deployed in —
//! the one this emulator defaults to, and two others — since the defect is invisible in the first
//! and fails every resource in the rest.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or the
//! target's shared deadline passes — one far beyond every span this emulator gives these
//! transitions — so a loaded host cannot decide an outcome.

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::callback_signature::sign_with_the_emulators_credentials;
use crate::harness::{
    member, router_with_engine, xml_blocks, xml_text, xml_unescape, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM").
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "regionadmin";
const MASTER_PASSWORD: &str = "region-Secret-99";

/// The terminal `StackStatus` a create that deployed everything reaches, and the one a create
/// whose resources failed and were rolled back reaches.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// `DBInstance$DBInstanceStatus` / `DBSnapshot$Status` — what each reports once it is up, and the
/// value a snapshot carries while it is still being taken.
const AVAILABLE: &str = "available";
const SNAPSHOT_CREATING: &str = "creating";

/// `ExportTask$Status` — the statuses an accepted export carries while it is still on its way, and
/// the terminal ones it settles on. The values AWS documents for this member are `CANCELED`,
/// `CANCELING`, `COMPLETE`, `FAILED`, `IN_PROGRESS` and `STARTING`
/// (`smithy_query(query="shape",shape="ExportTask")`, member `Status`).
const RUNNING_EXPORT_STATUSES: [&str; 3] = ["STARTING", "IN_PROGRESS", "CANCELING"];
const TERMINAL_EXPORT_STATUSES: [&str; 3] = ["COMPLETE", "CANCELED", "FAILED"];
const EXPORT_FAILED: &str = "FAILED";

/// What Amazon RDS answers for an export whose destination it cannot find: the `httpError` of the
/// `InvalidS3BucketFault` `StartExportTask` models, and the `awsQueryError` code that fault
/// carries (`smithy_query(query="operation",operation="StartExportTask")`).
const INVALID_BUCKET_STATUS: u16 = 400;
const INVALID_BUCKET_CODE: &str = "InvalidS3BucketFault";

/// The Regions this rule is exercised in: the one this emulator treats as its default — in which
/// the defect is invisible, since the endpoint a call was addressed to then happens to be the one
/// it signed for — and two others a client is just as entitled to deploy in.
const REGIONS: [&str; 3] = ["us-east-1", "us-west-2", "ap-southeast-2"];

/// A router carrying this service beside the ones that own the types these templates declare,
/// with request authentication ON — the setting a served emulator runs under.
fn authenticating_router() -> MultiServiceRouter {
    let (mut router, _engine) = router_with_engine();
    router.set_request_authentication(true);
    router
}

/// One request to `signing_name`'s endpoint in `region`, REALLY signed with the emulator's own
/// published credential, dispatched through the router and answered with the HTTP status and the
/// body.
///
/// Signed through the one signer this crate puts on an in-process call
/// ([`sign_with_the_emulators_credentials`], over
/// `state::provisioning::sign_callback_request` — the signature the emulator's own verifier
/// recomputes), because with authentication on a request carrying anything else is refused before
/// any service sees it.
async fn signed_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    region: &str,
    body: String,
) -> (u16, String) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
        .expect("a well-formed request");
    sign_with_the_emulators_credentials(region, &mut request, signing_name, region);
    let (parts, body) = request.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(body));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// The form body an awsQuery call carries: the action, the API version and the members.
fn query_body(action: &str, version: &str, members: &[(String, String)]) -> String {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", version);
    for (key, value) in members {
        form.append_pair(key, value);
    }
    form.finish()
}

/// One CloudFormation call in `region`, signed (`Version: 2010-05-15`).
async fn cfn(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let body = query_body(action, "2010-05-15", members);
    signed_call(router, "cloudformation", region, body).await
}

/// One Amazon RDS call in `region`, signed (`Version: 2014-10-31`) — the wire a DB instance,
/// its snapshot and its export task are read and driven over.
async fn rds(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let members: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| member(name, value))
        .collect();
    let body = query_body(action, "2014-10-31", &members);
    signed_call(router, "rds", region, body).await
}

/// One Amazon S3 request in `region`, signed: the bucket a stack created is read back as a client
/// reads it, at the endpoint of the Region the stack was deployed in.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
) -> (u16, String) {
    let host = format!("s3.{region}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .body(Vec::new())
        .expect("a well-formed S3 request");
    sign_with_the_emulators_credentials(region, &mut request, "s3", region);
    let (parts, body) = request.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(body));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// The names one row's resources are declared under, each derived from that row's own stack so
/// every Region deploys an estate of its own.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    instance: String,
    snapshot: String,
}

impl Names {
    fn in_region(region: &str) -> Self {
        let stack = format!("estate-{region}");
        Self {
            bucket: format!("{stack}-destination"),
            role: format!("{stack}-role"),
            instance: format!("{stack}-instance"),
            snapshot: format!("{stack}-snapshot"),
            stack,
        }
    }
}

/// The tag the destination bucket is declared with, which the deployment applies to the created
/// bucket by a `PutBucketTagging` of its own — a call ADDRESSED to the bucket the create just
/// made, and so one the owning service judges the request's credential scope against.
const BUCKET_TAG_KEY: &str = "Estate";
const BUCKET_TAG_VALUE: &str = "snapshot-export";

/// The whole estate: the destination bucket (carrying a tag and a versioning configuration, so
/// the deployment makes follow-up calls on the bucket it created), the key the export is
/// encrypted under, the role the export runs as, and the DB instance whose snapshot is exported.
fn template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": names.bucket,
                    "VersioningConfiguration": {"Status": "Enabled"},
                    "Tags": [{"Key": BUCKET_TAG_KEY, "Value": BUCKET_TAG_VALUE}],
                },
            },
            "ExportKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the export's own key",
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "Default",
                            "Effect": "Allow",
                            "Principal": {"AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"}},
                            "Action": "kms:*",
                            "Resource": "*",
                        }],
                    },
                },
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    // The principal that performs a snapshot export, which is the only one that
                    // can assume an export role.
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [
                                {
                                    "Effect": "Allow",
                                    "Action": [
                                        "s3:PutObject*",
                                        "s3:GetObject*",
                                        "s3:ListBucket",
                                        "s3:DeleteObject*",
                                        "s3:GetBucketLocation",
                                    ],
                                    "Resource": [
                                        {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                                        {"Fn::Sub": "${GoodBucket.Arn}/*"},
                                    ],
                                },
                                {
                                    "Effect": "Allow",
                                    "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                    "Resource": {"Fn::GetAtt": ["ExportKey", "Arn"]},
                                },
                            ],
                        },
                    }],
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "Properties": {
                    "DBInstanceIdentifier": names.instance,
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": MASTER_PASSWORD,
                    "BackupRetentionPeriod": 0,
                    "PubliclyAccessible": false,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
        },
    })
    .to_string()
}

/// The `(LogicalResourceId, ResourceStatus, ResourceStatusReason)` triples the stack reports, for
/// a failure message that names the resource that did not come up and why.
async fn resource_failures(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (_, body) = cfn(
        router,
        region,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason")
                    .map(|reason| xml_unescape(&reason))
                    .unwrap_or_default(),
            )
        })
        .filter(|(_, status, _)| status.ends_with("_FAILED"))
        .collect()
}

/// Wait for the stack to leave its in-progress status and answer the `DescribeStacks` body that
/// reported it settled.
///
/// The deadline and the interval are the target's shared ones
/// ([`crate::harness::SETTLE_DEADLINE`], [`crate::harness::SETTLE_POLL_INTERVAL`]), so this wait
/// cannot drift from the waiter every other suite polls with; only the CALL differs, since the
/// shared one presents an authorization header this router — which verifies signatures — would
/// refuse.
async fn settled_stack(case: &str, router: &MultiServiceRouter, region: &str, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = cfn(
            router,
            region,
            "DescribeStacks",
            &[member("StackName", stack)],
        )
        .await;
        if code != 200 {
            // A completed deletion is a stack this service no longer reports at all, which is
            // the one answer other than a settled status that ends the wait.
            return String::new();
        }
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, it is still {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The stack's outputs, keyed by `OutputKey`.
fn outputs_of(case: &str, described: &str) -> std::collections::BTreeMap<String, String> {
    let keys = crate::harness::xml_texts(described, "OutputKey");
    let values = crate::harness::xml_texts(described, "OutputValue");
    assert_eq!(
        keys.len(),
        values.len(),
        "case {case:?}: expected one OutputValue per OutputKey {keys:?}, got {values:?}"
    );
    keys.into_iter().zip(values).collect()
}

/// RULE: a stack deployed in any Region creates and configures its resources in that Region, and
/// the estate it deployed is then usable there — the bucket reports the configuration the
/// template declared, the instance is available, its manual snapshot settles, and
/// `StartExportTask` is decided on the call.
#[tokio::test]
async fn an_estate_deploys_in_whatever_region_the_stack_is_created_in() {
    for region in REGIONS {
        let case = region;
        let names = Names::in_region(region);
        let router = authenticating_router();

        let (code, created) = cfn(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &names.stack),
                member("TemplateBody", &template(&names)),
                member("Capabilities.member.1", NAMED_IAM),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, region, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the failures {:?}",
            resource_failures(&router, region, &names.stack).await
        );
        let outputs = outputs_of(case, &described);

        // ---- the bucket is one Amazon S3 holds in THAT Region, carrying what the template
        // declared: the deployment's follow-up calls on the bucket it created were served ----
        let (code, tagging) = s3(&router, region, "GET", &format!("/{}?tagging", names.bucket)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon S3 to report the deployed bucket's tags at the \
             Region's own endpoint, got {code} {tagging}"
        );
        assert!(
            tagging.contains(BUCKET_TAG_KEY) && tagging.contains(BUCKET_TAG_VALUE),
            "case {case:?}: expected the declared tag on the deployed bucket, got {tagging}"
        );
        let (code, versioning) =
            s3(&router, region, "GET", &format!("/{}?versioning", names.bucket)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon S3 to report the deployed bucket's versioning, got \
             {code} {versioning}"
        );
        assert!(
            versioning.contains("Enabled"),
            "case {case:?}: expected the declared versioning state, got {versioning}"
        );

        // ---- and the estate the export needs: the instance Amazon RDS reports available ----
        let (code, instance) = rds(
            &router,
            region,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &names.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} \
             {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some(AVAILABLE),
            "case {case:?}: expected the deployed instance to be available once the stack reports \
             it created, got {instance}"
        );

        // ---- its manual snapshot, settled ----
        let (code, taken) = rds(
            &router,
            region,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", &names.instance),
                ("DBSnapshotIdentifier", &names.snapshot),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must answer 200, got {code} {taken}"
        );
        let snapshot = settled_snapshot(case, &router, region, &names.snapshot).await;
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();

        // ---- and the DECISION the estate was deployed to make, taken on the call ----
        let absent = format!("{}-absent", names.bucket);
        let (code, refused) = rds(
            &router,
            region,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &format!("{}-absent-task", names.stack)),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &absent),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected the export to a destination nobody holds to be refused on \
             the call, got {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got \
             {refused}"
        );

        // ---- the control: the same export against the bucket the stack created ----
        let control = format!("{}-task", names.stack);
        let (code, accepted) = rds(
            &router,
            region,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &control),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the export to the bucket the stack created to be accepted, \
             got {code} {accepted}"
        );
        let settled = settled_export(case, &router, region, &control).await;
        assert_ne!(
            settled, EXPORT_FAILED,
            "case {case:?}: expected the accepted export to finish its work, got {settled:?}"
        );

        // ---- and the estate is TORN DOWN again where it was deployed: the delete each owning
        // service is asked for is addressed in the same Region, so the stack reaches a terminal
        // status rather than waiting for an answer no endpoint will give it ----
        let (code, deleted) = cfn(
            &router,
            region,
            "DeleteStack",
            &[member("StackName", &names.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {deleted}"
        );
        let torn_down = settled_stack(case, &router, region, &names.stack).await;
        let reached = xml_text(&torn_down, "StackStatus").unwrap_or_default();
        assert!(
            reached.is_empty() || reached.starts_with("DELETE_"),
            "case {case:?}: expected the teardown to reach a terminal status, got {reached:?}"
        );
    }
}

/// Wait for the manual snapshot to leave `creating` and answer the `DescribeDBSnapshots` body that
/// reported it settled.
async fn settled_snapshot(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    snapshot: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = rds(
            router,
            region,
            "DescribeDBSnapshots",
            &[("DBSnapshotIdentifier", snapshot)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeDBSnapshots must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if reported != SNAPSHOT_CREATING {
            assert_eq!(
                reported, AVAILABLE,
                "case {case:?}: expected the manual snapshot to settle available, got {body}"
            );
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the snapshot to settle, it is still {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Wait for the accepted export to leave its running statuses and answer the terminal one it
/// settled on.
async fn settled_export(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    task: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = rds(
            router,
            region,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", task)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeExportTasks must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if !RUNNING_EXPORT_STATUSES.contains(&reported.as_str()) {
            // Whatever it settled on has to be one of the statuses this member is documented to
            // carry: an answer reporting none at all would otherwise read as "settled, and not
            // FAILED".
            assert!(
                TERMINAL_EXPORT_STATUSES.contains(&reported.as_str()),
                "case {case:?}: expected the export to settle on one of \
                 {TERMINAL_EXPORT_STATUSES:?}, got {reported:?} in {body}"
            );
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the export to leave its running statuses, it is still \
             {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}
