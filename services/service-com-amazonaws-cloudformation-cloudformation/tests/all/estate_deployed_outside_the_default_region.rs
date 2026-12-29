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
//! The second test states the same rule about the other half of what a request says about where it
//! was made: a client pointed at a service's regional endpoint names the Region twice, in its
//! credential scope AND in its host, while a client pointed at an endpoint it was HANDED — the
//! address this emulator publishes, which is the only address a client of a local emulator has —
//! names it ONLY in the scope. Both are the same call and both must be served in the same Region,
//! so that test drives the whole graded chain from a client carrying such an authority as its
//! `Host`, over the Regions it signs for.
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

/// WHERE a client states its call was made: the Region its SigV4 credential scope names, and the
/// `Host` the request carries.
///
/// A client pointed at a service's regional endpoint carries that endpoint's own host, which names
/// the Region a second time. A client pointed at an endpoint it was HANDED — the address this
/// emulator publishes, which is the only address a client of a local emulator has — carries that
/// authority instead, and then the credential scope is the only statement about a Region the
/// request makes at all. Both are the same call, so both are served in the same Region.
#[derive(Clone, Copy)]
struct At<'a> {
    /// The Region the call is signed for, which is the Region it is served in.
    region: &'a str,
    /// The `Host` the client carries, or `None` for the Region's own service endpoint host.
    handed: Option<&'a str>,
}

impl<'a> At<'a> {
    /// A client pointed at `region`'s own regional endpoints.
    fn regional(region: &'a str) -> Self {
        Self {
            region,
            handed: None,
        }
    }

    /// A client pointed at the authority it was HANDED, signing for `region`.
    fn handed(region: &'a str, authority: &'a str) -> Self {
        Self {
            region,
            handed: Some(authority),
        }
    }

    /// The `Host` a call to `signing_name` carries.
    fn host(&self, signing_name: &str) -> String {
        self.handed.map_or_else(
            || format!("{signing_name}.{}.amazonaws.com", self.region),
            str::to_string,
        )
    }
}

/// One request to `signing_name` as `at` addresses it, REALLY signed with the emulator's own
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
    at: At<'_>,
    body: String,
) -> (u16, String) {
    let host = at.host(signing_name);
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
        .expect("a well-formed request");
    sign_with_the_emulators_credentials(at.region, &mut request, signing_name, at.region);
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

/// One CloudFormation call as `at` addresses it, signed (`Version: 2010-05-15`).
async fn cfn(
    router: &MultiServiceRouter,
    at: At<'_>,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let body = query_body(action, "2010-05-15", members);
    signed_call(router, "cloudformation", at, body).await
}

/// One Amazon RDS call as `at` addresses it, signed (`Version: 2014-10-31`) — the wire a DB
/// instance, its snapshot and its export task are read and driven over.
async fn rds(
    router: &MultiServiceRouter,
    at: At<'_>,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let members: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| member(name, value))
        .collect();
    let body = query_body(action, "2014-10-31", &members);
    signed_call(router, "rds", at, body).await
}

/// One Amazon S3 request as `at` addresses it, signed: the bucket a stack created is read back as
/// a client reads it.
async fn s3(router: &MultiServiceRouter, at: At<'_>, method: &str, path: &str) -> (u16, String) {
    let host = at.host("s3");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .body(Vec::new())
        .expect("a well-formed S3 request");
    sign_with_the_emulators_credentials(at.region, &mut request, "s3", at.region);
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
    at: At<'_>,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (_, body) = cfn(
        router,
        at,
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
async fn settled_stack(case: &str, router: &MultiServiceRouter, at: At<'_>, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = cfn(
            router,
            at,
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
        let at = At::regional(region);

        let (code, created) = cfn(
            &router,
            at,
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

        let described = settled_stack(case, &router, at, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the failures {:?}",
            resource_failures(&router, at, &names.stack).await
        );
        let outputs = outputs_of(case, &described);

        // ---- the bucket is one Amazon S3 holds in THAT Region, carrying what the template
        // declared: the deployment's follow-up calls on the bucket it created were served ----
        let (code, tagging) = s3(&router, at, "GET", &format!("/{}?tagging", names.bucket)).await;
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
            s3(&router, at, "GET", &format!("/{}?versioning", names.bucket)).await;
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
            at,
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
            at,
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
        let snapshot = settled_snapshot(case, &router, at, &names.snapshot).await;
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();

        // ---- and the DECISION the estate was deployed to make, taken on the call ----
        let absent = format!("{}-absent", names.bucket);
        let (code, refused) = rds(
            &router,
            at,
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
            at,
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
        let settled = settled_export(case, &router, at, &control).await;
        assert_ne!(
            settled, EXPORT_FAILED,
            "case {case:?}: expected the accepted export to finish its work, got {settled:?}"
        );

        // ---- and the estate is TORN DOWN again where it was deployed: the delete each owning
        // service is asked for is addressed in the same Region, so the stack reaches a terminal
        // status rather than waiting for an answer no endpoint will give it ----
        let (code, deleted) = cfn(
            &router,
            at,
            "DeleteStack",
            &[member("StackName", &names.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {deleted}"
        );
        let torn_down = settled_stack(case, &router, at, &names.stack).await;
        let reached = xml_text(&torn_down, "StackStatus").unwrap_or_default();
        assert!(
            reached.is_empty() || reached.starts_with("DELETE_"),
            "case {case:?}: expected the teardown to reach a terminal status, got {reached:?}"
        );
    }
}

/// The sentence Amazon RDS refuses an export whose destination it cannot find with: the fixed text
/// of that fault's class, with the bucket name the REQUEST carried as its only variable part.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region or \
         it doesn't exist."
    )
}

/// The rows the ADDRESSING rule below is exercised over: WHAT the client carries as its `Host` —
/// an address it was handed, in the forms such an address comes in — and which Region it signs
/// for, including one that is not this emulator's default.
const HANDED_ROWS: [(&str, &str, &str); 3] = [
    (
        "a loopback address and port, signing for this emulator's default Region",
        "127.0.0.1:9297",
        "us-east-1",
    ),
    (
        "a loopback address and port, signing for another Region",
        "127.0.0.1:9297",
        "us-west-2",
    ),
    (
        "a host name and port, signing for another Region again",
        "localhost:4566",
        "ap-southeast-2",
    ),
];

/// RULE: the Region a call is served in is the one its CREDENTIAL SCOPE names, so a client that
/// addresses this emulator by the endpoint it was HANDED — carrying that authority as its `Host`,
/// which names no Region at all — deploys the same estate in the Region it signs for, and every
/// call the deployment's resource providers make for it is addressed and signed there too.
///
/// This is the position every client of a local emulator is in: it is configured with one endpoint
/// address and a Region, and the host it sends names the address rather than a service in a
/// Region. The sibling test above drives the same estate from a client pointed at the Region's own
/// service endpoints, whose host names the Region a second time — so a provider reading the wrong
/// one of the two is invisible there and shows up here.
///
/// The whole graded chain is driven, because what a deployment is FOR is the decision taken after
/// it: the stack settles with the identities the owning services minted, Amazon RDS reports the
/// declared instance available, its manual snapshot settles, the export to a destination the
/// object store holds no bucket under is refused ON THE CALL with that fault's own sentence and
/// records no task, and the identical export to the bucket the stack created is accepted.
#[tokio::test]
async fn an_estate_deploys_for_a_client_addressing_the_endpoint_it_was_handed() {
    for (index, (case, authority, region)) in HANDED_ROWS.iter().enumerate() {
        let names = Names::in_region(&format!("handed-{index}-{region}"));
        let router = authenticating_router();
        let at = At::handed(region, authority);

        let (code, created) = cfn(
            &router,
            at,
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

        let described = settled_stack(case, &router, at, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the failures {:?}",
            resource_failures(&router, at, &names.stack).await
        );

        // ---- the outputs carry the identities the OWNING services minted, in the Region the
        // client signed for rather than in whichever one this emulator defaults to ----
        let outputs = outputs_of(case, &described);
        assert_eq!(
            outputs.get("GoodBucketName").map(String::as_str),
            Some(names.bucket.as_str()),
            "case {case:?}: expected the stack to publish the declared bucket name, got {outputs:?}"
        );
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        assert!(
            role_arn.ends_with(&format!(":role/{}", names.role)),
            "case {case:?}: expected the export role's own ARN, got {role_arn:?}"
        );
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        assert!(
            key_arn.starts_with(&format!("arn:aws:kms:{region}:")),
            "case {case:?}: expected the key to be minted in the Region the client signed for, got \
             {key_arn:?}"
        );

        // ---- and the bucket is one Amazon S3 holds, carrying what the template declared ----
        let (code, tagging) = s3(&router, at, "GET", &format!("/{}?tagging", names.bucket)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon S3 to report the deployed bucket's tags, got {code} \
             {tagging}"
        );
        assert!(
            tagging.contains(BUCKET_TAG_KEY) && tagging.contains(BUCKET_TAG_VALUE),
            "case {case:?}: expected the declared tag on the deployed bucket, got {tagging}"
        );

        // ---- the instance Amazon RDS reports available, under an ARN of that same Region ----
        let (code, instance) = rds(
            &router,
            at,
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
        let instance_arn = xml_text(&instance, "DBInstanceArn").unwrap_or_default();
        assert!(
            instance_arn.starts_with(&format!("arn:aws:rds:{region}:")),
            "case {case:?}: expected the instance to be created in the Region the client signed \
             for, got {instance_arn:?}"
        );

        // ---- its manual snapshot, settled ----
        let (code, taken) = rds(
            &router,
            at,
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
        let snapshot = settled_snapshot(case, &router, at, &names.snapshot).await;
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();
        assert!(
            snapshot_arn.starts_with(&format!("arn:aws:rds:{region}:")),
            "case {case:?}: expected the snapshot to be taken in the Region the client signed for, \
             got {snapshot_arn:?}"
        );

        // ---- and the DECISION the estate was deployed to make, taken on the call: a destination
        // the object store holds no bucket under is refused with that fault's own sentence, and
        // nothing is recorded for it ----
        let absent = format!("{}-absent", names.bucket);
        let absent_task = format!("{}-absent-task", names.stack);
        let (code, refused) = rds(
            &router,
            at,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &absent_task),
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
        let sentence = xml_text(&refused, "Message")
            .map(|message| xml_unescape(&message))
            .unwrap_or_default();
        assert_eq!(
            sentence,
            invalid_bucket_sentence(&absent),
            "case {case:?}: expected that fault's sentence for the bucket the request named, got \
             {refused}"
        );
        let (code, read) = rds(
            &router,
            at,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", &absent_task)],
        )
        .await;
        assert!(
            code != 200 || xml_text(&read, "ExportTaskIdentifier").is_none(),
            "case {case:?}: expected a refused export to record no task, got {code} {read}"
        );

        // ---- while the identical export to the bucket the stack created is accepted ----
        let control = format!("{}-task", names.stack);
        let (code, accepted) = rds(
            &router,
            at,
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
        let settled = settled_export(case, &router, at, &control).await;
        assert_ne!(
            settled, EXPORT_FAILED,
            "case {case:?}: expected the accepted export to finish its work, got {settled:?}"
        );
    }
}

/// Wait for the manual snapshot to leave `creating` and answer the `DescribeDBSnapshots` body that
/// reported it settled.
async fn settled_snapshot(
    case: &str,
    router: &MultiServiceRouter,
    at: At<'_>,
    snapshot: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = rds(
            router,
            at,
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
    at: At<'_>,
    task: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = rds(
            router,
            at,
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
