// SPDX-License-Identifier: CC0-1.0

//! What an EXECUTED change set over a transform-declaring template deploys, in the REGION its
//! caller addressed.
//!
//! RULE under test: **executing a change set whose template the transform processed creates every
//! resource of the EXPANSION in the service that owns it, in the Region the caller addressed, so
//! the stack reaches `CREATE_COMPLETE` whatever Region it was submitted in.** A deployment's own
//! calls to the owning services are addressed at the endpoint of the same Region they are signed
//! for — the stack's own — because the Region in a SigV4 credential scope is part of the signing
//! key: a service reading a scope that names another Region than the endpoint the request reached
//! answers that the request cannot have been signed for that endpoint at all (Amazon S3 answers
//! HTTP 400 `AuthorizationHeaderMalformed`), which fails the resource and rolls the whole
//! expansion back.
//!
//! Why it matters: the expansion is an ESTATE — the tables, the functions, the buckets and the
//! roles the transform synthesizes for them — and a single resource the deployment cannot address
//! takes all of it down with it. A client deploying `sam deploy`'s change set outside this
//! emulator's default Region then has no serverless application at all: no role, no function and
//! no table exists after the rollback, so nothing about what the generated roles may do can even
//! be probed.
//!
//! The rows differ along what the rule generalises over — the REGION the caller addresses: the one
//! this emulator defaults to (the control, where the endpoint a call reaches and the scope it
//! signs under agree either way), the Region of the reported deployment, and a Region on the other
//! side of the world. Every row submits the same declaration and is held to the same assertions,
//! so the Region is all a row differs in.
//!
//! What this suite does NOT re-run, because other suites own it: WHICH logical ids the transform
//! synthesizes and what a `Policies` entry grants (`sam_transform.rs`, `sam_policies_shorthand.rs`
//! and `sam_deployed_resources.rs`, all in the default Region), and the same Region rule over the
//! plain `CreateStack` path (`in_process_calls_address_the_deployed_region.rs`). What is new here
//! is the two together: the transform's output, deployed through a change set, in the caller's own
//! Region, read back in each owning service AT that Region.
//!
//! Nothing is waited out: each stack and change set is polled to the state it settles in, under
//! the target's shared deadline.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, resource_status, status,
};

use crate::change_set_lifecycle::settle_the_store;
use crate::dynamodb_table_resources::dynamodb_in;
use crate::harness::{
    call_in, member, reported_failures, router_with_engine, settled_stack, xml_blocks, xml_text,
    xml_texts, AMBIENT_ACCESS_KEY_ID, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::hotswapped_function_code::lambda_in;
use crate::iam_identity_resources::xml_policy_document;
use crate::stack_lifecycle::{iam, ACCOUNT_ID};
use crate::stack_resource_provisioning::{s3_in, stage_code_objects_in, S3Answer};

/// The Regions the rule is read over.
const REGIONS: [&str; 3] = [REGION, "us-west-2", "ap-southeast-2"];

/// The namespace the transform's INPUT types live under: no resource of a deployed stack may
/// carry it, because the macro consumed every such declaration.
const SERVERLESS_TYPE_PREFIX: &str = "AWS::Serverless::";

/// The logical ids the expansion of [`template`] carries, in the order a sorted list reports
/// them: the bucket and the plain table the declaration states itself, the simple table, the two
/// functions, the execution role the transform generates for each of them, and the event source
/// mapping it generates for the stream event.
const EXPANDED: [&str; 8] = [
    "Assets",
    "Decoy",
    "Items",
    "Probe",
    "ProbeRole",
    "Streamer",
    "StreamerDdb",
    "StreamerRole",
];

/// The tag the declaration puts on the bucket itself, which reaches Amazon S3 as a
/// `PutBucketTagging` on the bucket the create had just made — a follow-up call addressing the
/// resource that now exists, which is the call a mis-addressed endpoint refuses.
const BUCKET_TAG_KEY: &str = "purpose";
const BUCKET_TAG_VALUE: &str = "sam-assets";

/// The inline policy one `Policies` entry becomes on the role the transform generates, named for
/// the declaration and the entry's position in the declared list (`<LogicalId>RolePolicy<n>`, from
/// zero) — the naming `sam_policies_shorthand.rs` owns the rule for.
fn inline_policy_name(logical_id: &str, position: usize) -> String {
    format!("{logical_id}RolePolicy{position}")
}

/// The names one row's estate carries, so every row is an estate of its own on the one engine:
/// a bucket name and a table name each name ONE resource, and a stack deployed in another Region
/// may not collide with another row's.
struct Names {
    stack: String,
    change_set: String,
    bucket: String,
    table: String,
    code_bucket: String,
}

fn names(region: &str) -> Names {
    Names {
        stack: format!("sam-region-{region}"),
        change_set: format!("sam-region-{region}-set"),
        bucket: format!("sam-region-{region}-assets"),
        table: format!("sam-region-{region}-items"),
        code_bucket: format!("sam-region-{region}-code"),
    }
}

/// The declaration every row submits: an `AWS::S3::Bucket` carrying a tag of its own, a streamed
/// `AWS::DynamoDB::Table`, an `AWS::Serverless::SimpleTable` beside it, and two
/// `AWS::Serverless::Function`s whose `Policies` shorthand names the bucket and the table — one of
/// them triggered by the table's stream, so the deployment also creates the mapping the transform
/// generates for that event.
fn template(names: &Names) -> String {
    json!({
        "Transform": "AWS::Serverless-2016-10-31",
        "Resources": {
            "Assets": {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": names.bucket,
                    "Tags": [{"Key": BUCKET_TAG_KEY, "Value": BUCKET_TAG_VALUE}],
                },
            },
            "Items": {
                "Type": "AWS::DynamoDB::Table",
                "Properties": {
                    "TableName": names.table,
                    "KeySchema": [{"AttributeName": "itemId", "KeyType": "HASH"}],
                    "AttributeDefinitions": [
                        {"AttributeName": "itemId", "AttributeType": "S"},
                    ],
                    "BillingMode": "PAY_PER_REQUEST",
                    "StreamSpecification": {"StreamViewType": "NEW_AND_OLD_IMAGES"},
                },
            },
            "Decoy": {
                "Type": "AWS::Serverless::SimpleTable",
                "Properties": {"PrimaryKey": {"Name": "decoyId", "Type": "String"}},
            },
            "Probe": {
                "Type": "AWS::Serverless::Function",
                "Properties": {
                    "Handler": "index.handler",
                    "Runtime": "python3.12",
                    "CodeUri": format!("s3://{}/probe.zip", names.code_bucket),
                    "Policies": [{"S3ReadPolicy": {"BucketName": {"Ref": "Assets"}}}],
                },
            },
            "Streamer": {
                "Type": "AWS::Serverless::Function",
                "Properties": {
                    "Handler": "index.handler",
                    "Runtime": "python3.12",
                    "CodeUri": format!("s3://{}/streamer.zip", names.code_bucket),
                    "Policies": [{"DynamoDBCrudPolicy": {"TableName": {"Ref": "Items"}}}],
                    "Events": {
                        "Ddb": {
                            "Type": "DynamoDB",
                            "Properties": {
                                "Stream": {"Fn::GetAtt": ["Items", "StreamArn"]},
                                "StartingPosition": "LATEST",
                                "BatchSize": 1,
                            },
                        },
                    },
                },
            },
        },
    })
    .to_string()
}

/// One Amazon S3 request of this suite, addressed at and signed for `region`'s own endpoint as the
/// account's own published credential.
async fn s3(router: &MultiServiceRouter, region: &str, method: &str, path: &str) -> S3Answer {
    s3_in(router, region, AMBIENT_ACCESS_KEY_ID, method, path, &[]).await
}

/// Poll `DescribeChangeSet` until the change set reports a status its creation is no longer in
/// flight in, and answer that read's body.
///
/// A change set's terminal status is due at an INSTANT this service records, so what a caller
/// waits for is that status APPEARING; the store's due instants are pulled into the past between
/// reads ([`settle_the_store`]) so a loaded host cannot decide the outcome.
async fn settled_change_set_in(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    names: &Names,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        settle_the_store(router, engine).await;
        let (code, body) = call_in(
            router,
            region,
            "DescribeChangeSet",
            &[
                member("ChangeSetName", &names.change_set),
                member("StackName", &names.stack),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeChangeSet must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        let in_flight = reported.is_empty()
            || reported.ends_with("_IN_PROGRESS")
            || reported == change_set_status::CREATE_PENDING;
        if !in_flight {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the change set to settle, last reported {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The same wait for the STACK, settling what the store owes between reads.
async fn settled_stack_in(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    stack: &str,
) -> String {
    settle_the_store(router, engine).await;
    settled_stack(case, router, region, stack).await
}

/// The `(LogicalResourceId, ResourceType, PhysicalResourceId, ResourceStatus)` of every resource
/// the deployed stack reports, read in the Region it was deployed in.
async fn deployed_resources(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String, String, String)> {
    let (code, body) = call_in(
        router,
        region,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceType").unwrap_or_default(),
                xml_text(entry, "PhysicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect()
}

/// The physical resource id the deployed stack reports for one logical id.
fn physical_of(
    case: &str,
    deployed: &[(String, String, String, String)],
    logical_id: &str,
) -> String {
    deployed
        .iter()
        .find(|(logical, ..)| logical == logical_id)
        .map(|(_, _, physical, _)| physical.clone())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the deployed stack to carry {logical_id}, got {:?}",
                deployed
                    .iter()
                    .map(|(logical, ..)| logical.clone())
                    .collect::<Vec<_>>()
            )
        })
}

/// The inline policy names IAM reports for one of the generated roles.
async fn inline_policy_names(router: &MultiServiceRouter, case: &str, role: &str) -> Vec<String> {
    let (code, body) = iam(router, "ListRolePolicies", &[("RoleName", role)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListRolePolicies({role:?}) to answer, got {code} {body}"
    );
    xml_texts(&body, "member")
}

/// The document IAM holds under one inline policy name.
async fn inline_document(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    policy: &str,
) -> String {
    let (code, body) = iam(
        router,
        "GetRolePolicy",
        &[("RoleName", role), ("PolicyName", policy)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetRolePolicy({role:?}, {policy:?}) to answer, got {code} {body}"
    );
    xml_policy_document(&body, "PolicyDocument")
        .unwrap_or_else(|| panic!("case {case:?}: expected a document for {policy:?}, got {body}"))
}

#[tokio::test]
async fn an_executed_change_set_deploys_the_expansion_in_the_region_its_caller_addressed() {
    for region in REGIONS {
        let case = region;
        let (router, engine) = router_with_engine();
        let names = names(region);
        let template = template(&names);

        // The packages `sam package` uploads before the change set is submitted, staged in the
        // Region the stack is deployed in — which is where AWS Lambda reads them.
        stage_code_objects_in(&router, region, case, &template).await;

        // ---- the plan: the transform runs at change-set creation ----
        let (code, body) = call_in(
            &router,
            region,
            "CreateChangeSet",
            &[
                member("StackName", &names.stack),
                member("ChangeSetName", &names.change_set),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &template),
                member("Capabilities.member.1", "CAPABILITY_IAM"),
                member("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateChangeSet must answer 200, got {code} {body}"
        );
        let planned = settled_change_set_in(case, &router, &engine, region, &names).await;
        assert_eq!(
            xml_text(&planned, "Status").as_deref(),
            Some(change_set_status::CREATE_COMPLETE),
            "case {case:?}: expected the change set to plan the expansion, got {planned} because \
             {:?}",
            xml_text(&planned, "StatusReason")
        );
        let mut planned_ids: Vec<String> = xml_blocks(&planned, "ResourceChange")
            .iter()
            .filter_map(|change| xml_text(change, "LogicalResourceId"))
            .collect();
        planned_ids.sort();
        let expanded: Vec<String> = EXPANDED.iter().map(|id| (*id).to_string()).collect();
        assert_eq!(
            planned_ids, expanded,
            "case {case:?}: expected the plan to carry the expanded set, got {planned}"
        );

        // ---- the execution: every expanded resource is created ----
        let (code, body) = call_in(
            &router,
            region,
            "ExecuteChangeSet",
            &[
                member("ChangeSetName", &names.change_set),
                member("StackName", &names.stack),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ExecuteChangeSet must answer 200, got {code} {body}"
        );
        let described = settled_stack_in(case, &router, &engine, region, &names.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the executed change set to create every resource the \
             transform expanded, got {described} because {:?}",
            reported_failures(&router, region, &names.stack).await
        );

        let deployed = deployed_resources(case, &router, region, &names.stack).await;
        let mut reported_ids: Vec<String> = deployed
            .iter()
            .map(|(logical, ..)| logical.clone())
            .collect();
        reported_ids.sort();
        assert_eq!(
            reported_ids, expanded,
            "case {case:?}: expected the deployed stack to hold the expanded set, got {deployed:?}"
        );
        for (logical, resource_type, physical, reported) in &deployed {
            assert_eq!(
                reported, resource_status::CREATE_COMPLETE,
                "case {case:?}: expected {logical} to be created, got {reported:?}"
            );
            assert!(
                !physical.is_empty(),
                "case {case:?}: expected a physical id for {logical}, got none"
            );
            assert!(
                !resource_type.starts_with(SERVERLESS_TYPE_PREFIX),
                "case {case:?}: expected no {SERVERLESS_TYPE_PREFIX}* type in the deployed stack, \
                 got {logical} as a {resource_type}"
            );
        }

        // ---- the object store holds the bucket, in that Region, configured as declared ----
        let located = s3(&router, region, "GET", &format!("/{}?location", names.bucket)).await;
        assert_eq!(
            located.status, 200,
            "case {case:?}: expected Amazon S3 to answer for the deployed bucket at {region}'s \
             endpoint, got HTTP {} with {}",
            located.status, located.body
        );
        // "Buckets in Region us-east-1 have a LocationConstraint of null."
        let expected_constraint = match region == REGION {
            true => String::new(),
            false => region.to_string(),
        };
        let constraint = xml_blocks(&located.body, "LocationConstraint")
            .into_iter()
            .next()
            .unwrap_or_default();
        assert_eq!(
            constraint, expected_constraint,
            "case {case:?}: expected the bucket's location constraint to be \
             {expected_constraint:?}, got {}",
            located.body
        );
        let tagged = s3(&router, region, "GET", &format!("/{}?tagging", names.bucket)).await;
        let carried = xml_blocks(&tagged.body, "Tag").iter().any(|entry| {
            xml_text(entry, "Key").as_deref() == Some(BUCKET_TAG_KEY)
                && xml_text(entry, "Value").as_deref() == Some(BUCKET_TAG_VALUE)
        });
        assert!(
            carried,
            "case {case:?}: expected the deployed bucket to carry \
             {BUCKET_TAG_KEY}={BUCKET_TAG_VALUE}, got HTTP {} with {}",
            tagged.status, tagged.body
        );

        // ---- Amazon DynamoDB holds both tables of the expansion, in that Region ----
        for logical in ["Items", "Decoy"] {
            let name = physical_of(case, &deployed, logical);
            let (code, answered) = dynamodb_in(
                &router,
                region,
                "DescribeTable",
                &json!({"TableName": name}),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected Amazon DynamoDB to hold {logical} as {name:?} in \
                 {region}, got {code} {answered}"
            );
            assert_eq!(
                answered.pointer("/Table/TableName").and_then(Value::as_str),
                Some(name.as_str()),
                "case {case:?}: expected the table the stack published, got {answered}"
            );
        }

        // ---- AWS Lambda holds both functions, in that Region ----
        for logical in ["Probe", "Streamer"] {
            let name = physical_of(case, &deployed, logical);
            let answer = lambda_in(
                &router,
                region,
                "GET",
                &format!("https://lambda.{region}.amazonaws.com/2015-03-31/functions/{name}"),
                b"",
                &[],
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected AWS Lambda to hold {logical} as {name:?} in {region}, \
                 got {} with {}",
                answer.status, answer.body
            );
        }

        // ---- and IAM holds the generated roles, each embedding the one document its
        // declaration's `Policies` entry asked for, over the resources of THIS Region ----
        let probe_role = physical_of(case, &deployed, "ProbeRole");
        let streamer_role = physical_of(case, &deployed, "StreamerRole");
        for (logical, role) in [("Probe", &probe_role), ("Streamer", &streamer_role)] {
            let names_reported = inline_policy_names(&router, case, role).await;
            assert_eq!(
                names_reported,
                vec![inline_policy_name(logical, 0)],
                "case {case:?}: expected the one declared entry embedded at its position on \
                 {role:?}, got {names_reported:?}"
            );
        }
        let probe_document =
            inline_document(&router, case, &probe_role, &inline_policy_name("Probe", 0)).await;
        for granted in [
            "s3:GetObject",
            &format!("arn:aws:s3:::{}", names.bucket),
            &format!("arn:aws:s3:::{}/*", names.bucket),
        ] {
            assert!(
                probe_document.contains(granted),
                "case {case:?}: expected the read-only document to grant {granted:?} on the \
                 bucket the stack created, got {probe_document:?}"
            );
        }
        // The half of the rule that makes an ungranted call a denied one: a read template grants
        // no write, and names no other service's resources at all.
        for withheld in ["s3:PutObject", "s3:DeleteObject", "dynamodb:"] {
            assert!(
                !probe_document.contains(withheld),
                "case {case:?}: expected the read-only document to withhold {withheld:?}, got \
                 {probe_document:?}"
            );
        }
        let streamer_document = inline_document(
            &router,
            case,
            &streamer_role,
            &inline_policy_name("Streamer", 0),
        )
        .await;
        // A table-scoped entry is granted over the table in the Region the stack deployed it in,
        // and its indexes — never over another Region's table of the same name.
        for granted in [
            "dynamodb:PutItem",
            &format!("arn:aws:dynamodb:{region}:{ACCOUNT_ID}:table/{}", names.table),
            &format!(
                "arn:aws:dynamodb:{region}:{ACCOUNT_ID}:table/{}/index/*",
                names.table
            ),
        ] {
            assert!(
                streamer_document.contains(granted),
                "case {case:?}: expected the table document to grant {granted:?} on the table the \
                 stack created, got {streamer_document:?}"
            );
        }
        assert!(
            !streamer_document.contains("dynamodb:DeleteTable"),
            "case {case:?}: expected the crud document to withhold dynamodb:DeleteTable, got \
             {streamer_document:?}"
        );
    }
}
