// SPDX-License-Identifier: CC0-1.0

//! The Backup-plan REFERENCE STACK — a customer managed key, a versioned bucket encrypted
//! with it, a backup vault encrypted with the same key, a backup plan and its selection —
//! deploys and destroys in whatever Region the stack was created in.
//!
//! The rule pinned here: **CloudFormation provisions EVERY resource a template declares by
//! calling the service that owns it in the stack's OWN Region, so a stack whose resources
//! span several services reaches `CREATE_COMPLETE` and each declared resource is readable
//! through its owning service's own API under the handle the stack published; deleting the
//! stack removes them there.** A stack is not partly deployed: one provider that cannot
//! reach its service fails its resource and rolls the whole stack back, which is why a
//! multi-service estate is where that rule is observable at all.
//!
//! Four crates have to agree for it to hold — CloudFormation makes the calls, KMS mints the
//! key both the bucket and the vault name, Amazon S3 owns the bucket's default encryption
//! and its versioning, and AWS Backup owns the vault, the plan and the selection — so the
//! suite lives here rather than in any one of them.
//!
//! The rows differ along what the rule generalises over: the REGION the stack is created in
//! (the one an unspecified bucket location constraint stands for, another of the same
//! partition, and one on another continent), the default encryption the bucket declares
//! (`aws:kms` and `aws:kms:dsse` over the key the stack created, and `AES256`, which names
//! no key), whether the vault is NAMED or left for CloudFormation to name, which optional
//! members the plan's rule states (a lifecycle, both backup windows, a schedule timezone),
//! and how the selection picks its resources (tag conditions, listed resource ARNs with
//! exclusions). The Region the recorded lifecycle used is one row and nothing here is keyed
//! to it.
//!
//! Every expected value is computed from what the row declares, except the identities the
//! owning services MINT — the key id and ARN, the plan id, the selection id and the vault
//! name of the row that declares none — which are read off what the stack published and
//! then resolved against the service that minted them.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{
    authorization, blocks_of, opt_element, outputs_of, pairs_of, physical_ids_of, query,
};

/// The account every resource this emulator holds belongs to.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The awsQuery API version CloudFormation's wire carries.
const CLOUDFORMATION_VERSION: &str = "2010-05-15";

/// How a read waits for a deployment's clock-owed transition to come due: look again until
/// the condition holds, with a deadline generous enough that a loaded host still reaches it.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The `StackStatus` and `ResourceStatus` a completed create records, and the `StackStatus` a
/// completed teardown reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The two modelled refusals AWS Backup answers a read of a resource this account no longer
/// holds with: a `BackupPlanId` naming no plan it holds is that parameter's value
/// (`InvalidParameterValueException`), and a resource the call did resolve a plan for but
/// cannot find is the absent resource (`ResourceNotFoundException`) — both HTTP 400, as the
/// model binds them.
const SELECTION_PLAN_REFUSAL: &str = "InvalidParameterValueException";
const NOT_FOUND_REFUSAL: &str = "ResourceNotFoundException";

/// The header Amazon S3 reports a bucket's own Region in (`HeadBucketOutput$BucketRegion` is
/// bound to it).
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// `KeyManager` of a key the customer manages, and the two `KeyState`s a key the stack
/// created passes through (the KMS model's `KeyManagerType` and `KeyState` enums): a created
/// key is usable, and a key whose deletion the teardown SCHEDULED is pending deletion.
const KEY_MANAGER_CUSTOMER: &str = "CUSTOMER";
const KEY_STATE_ENABLED: &str = "Enabled";
const KEY_STATE_PENDING_DELETION: &str = "PendingDeletion";

/// The backup window AWS Backup fills a rule's in where the declaration states none: 8 hours
/// for the start window and 7 days for the completion window (that service's own defaults).
const DEFAULT_START_WINDOW_MINUTES: i64 = 480;
const DEFAULT_COMPLETION_WINDOW_MINUTES: i64 = 10_080;

/// The time zone a rule's schedule runs in where the declaration names none: "the timezone in
/// which the schedule expression is set. By default, ScheduleExpressions are in UTC" (model
/// doc for `BackupRule$ScheduleExpressionTimezone`), named as the IANA zone UTC is published
/// under.
const DEFAULT_SCHEDULE_TIMEZONE: &str = "Etc/UTC";

/// The IAM role every row's selection names. A literal ARN: AWS Backup takes the ARN the
/// declaration states, and the role itself is no part of what this suite is about.
const BACKUP_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSBackupDefaultServiceRole";

/// The logical ids the reference stack declares its five resources under.
const KEY_ID: &str = "BackupKey";
const BUCKET_ID: &str = "BackupSourceBucket";
const VAULT_ID: &str = "BackupVault";
const PLAN_ID: &str = "BackupPlan";
const SELECTION_ID: &str = "BackupSelection";

/// The four services this suite exercises over ONE engine, mounted exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other
/// suite here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_backup_cryocontrollerusermanager::EmulatedService::new(engine),
    );
    router
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        "cloudformation",
        region,
        CLOUDFORMATION_VERSION,
        action,
        members,
    )
    .await
}

/// Call one AWS Backup operation over its restJson1 wire, signed for `region`: the method and
/// URI its model binds the operation to.
async fn backup(router: &MultiServiceRouter, region: &str, method: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("backup.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("backup", region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Call one KMS operation over its awsJson1_1 wire, signed for `region`.
async fn kms(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header("authorization", authorization("kms", region))
        .body(Bytes::from(
            serde_json::to_vec(request).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// What one Amazon S3 request answered: the status, the Region the answer reports the bucket
/// in, and the body.
struct S3Answer {
    status: u16,
    bucket_region: Option<String>,
    body: String,
}

/// One Amazon S3 request, addressed path-style at `region`'s own endpoint and signed for that
/// Region — the way a client that knows where the bucket lives addresses it.
async fn s3(router: &MultiServiceRouter, region: &str, method: &str, path: &str) -> S3Answer {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("authorization", authorization("s3", region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bucket_region = response
        .headers()
        .get(BUCKET_REGION_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    S3Answer {
        status,
        bucket_region,
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// What one `DescribeStacks` answered: the HTTP status, the `StackStatus` it reported (empty
/// for an answer carrying none) and the body it was read from — the status is kept because a
/// stack CloudFormation no longer resolves by name is refused rather than reported.
async fn described_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> (u16, String, String) {
    let (code, body) =
        cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
    let reported = opt_element(&body, "StackStatus").unwrap_or_default();
    (code, reported, body)
}

/// Poll `stack` until it reports a status that is no longer in progress — the condition a
/// deploying client waits on — and answer that status with the answer it was read from.
async fn settled_stack_status(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> (String, String) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let mut last = described_stack(router, region, stack).await;
    while last.1.ends_with("_IN_PROGRESS") && Instant::now() < giving_up_at {
        tokio::time::sleep(POLL_INTERVAL).await;
        last = described_stack(router, region, stack).await;
    }
    (last.1, last.2)
}

/// The `DescribeStackEvents` body the stack recorded, which is what names the resource a
/// rolled back create failed on.
async fn stack_events_body(router: &MultiServiceRouter, region: &str, stack: &str) -> String {
    let (_, body) = cloudformation(
        router,
        region,
        "DescribeStackEvents",
        &[("StackName", stack)],
    )
    .await;
    body
}

/// The default-encryption rule `GetBucketEncryption` reports: the algorithm and the key, each
/// as the document carries it.
fn reported_encryption(body: &str) -> (Option<String>, Option<String>) {
    let rule = blocks_of(body, "Rule")
        .first()
        .map(|rule| (*rule).to_string())
        .unwrap_or_default();
    (
        opt_element(&rule, "SSEAlgorithm"),
        opt_element(&rule, "KMSMasterKeyID"),
    )
}

/// The key policy the reference stack gives the key it creates: the account's own identities
/// may use it, which is what lets the bucket and the vault encrypt under it.
fn key_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "Default",
            "Effect": "Allow",
            "Principal": {"AWS": {"Ref": "AWS::AccountId"}},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
}

/// One row of the table: the reference stack a Region deploys, and what the rule says the
/// resources it declares must then be in the services that own them.
struct Row {
    case: &'static str,
    /// The Region the row deploys in: every resource is created there, and it is the Region
    /// their ARNs carry.
    region: &'static str,
    /// The bucket the template names, and the versioning state it declares for it.
    bucket: &'static str,
    versioning: &'static str,
    /// The default encryption the bucket declares: the algorithm, and whether the declaration
    /// points it at the key THIS stack created.
    algorithm: &'static str,
    bucket_names_the_key: bool,
    /// The vault's name, or `None` for a template that names none, whose vault carries the
    /// name CloudFormation generated.
    declared_vault: Option<&'static str>,
    /// The plan's name, and the one rule it declares.
    plan_name: &'static str,
    rule_name: &'static str,
    schedule: &'static str,
    /// The rule's schedule timezone, where it states one.
    timezone: Option<&'static str>,
    /// `Lifecycle.DeleteAfterDays`, where the rule states a lifecycle.
    delete_after_days: Option<i64>,
    /// The two backup windows the rule states, where it states them — a rule that states
    /// none is read back with AWS Backup's own defaults.
    windows: Option<(i64, i64)>,
    /// The selection body the template declares, which is the body the read must report.
    selection: fn() -> Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the Region an unspecified bucket location constraint stands for, a named \
                   vault and a tag selection",
            region: "us-east-1",
            bucket: "refarch-bkp-source-east",
            versioning: "Enabled",
            algorithm: "aws:kms",
            bucket_names_the_key: true,
            declared_vault: Some("refarch-bkp-primary"),
            plan_name: "refarch-bkp-primary-plan",
            rule_name: "DailyBackups",
            schedule: "cron(0 5 * * ? *)",
            timezone: None,
            delete_after_days: Some(35),
            windows: None,
            selection: || {
                json!({
                    "SelectionName": "tagged-resources",
                    "IamRoleArn": BACKUP_ROLE_ARN,
                    "ListOfTags": [{
                        "ConditionType": "STRINGEQUALS",
                        "ConditionKey": "backup",
                        "ConditionValue": "daily",
                    }],
                })
            },
        },
        Row {
            case: "another Region of the same partition, a dual-layer bucket default, a vault \
                   CloudFormation names and a listed-resource selection",
            region: "us-west-2",
            bucket: "refarch-bkp-source-west",
            versioning: "Enabled",
            algorithm: "aws:kms:dsse",
            bucket_names_the_key: true,
            declared_vault: None,
            plan_name: "refarch-bkp-cross-region-plan",
            rule_name: "HourlyBackups",
            schedule: "cron(0 * * * ? *)",
            timezone: Some("America/Los_Angeles"),
            delete_after_days: None,
            windows: Some((120, 240)),
            selection: || {
                json!({
                    "SelectionName": "listed-resources",
                    "IamRoleArn": BACKUP_ROLE_ARN,
                    "Resources": ["arn:aws:s3:::refarch-bkp-source-west"],
                    "NotResources": ["arn:aws:s3:::refarch-bkp-logs"],
                })
            },
        },
        Row {
            case: "a Region on another continent, a managed-key bucket default beside a \
                   customer-key vault",
            region: "eu-central-1",
            bucket: "refarch-bkp-source-europe",
            versioning: "Enabled",
            algorithm: "AES256",
            bucket_names_the_key: false,
            declared_vault: Some("refarch_bkp_eu"),
            plan_name: "refarch-bkp-eu-plan",
            rule_name: "WeeklyBackups",
            schedule: "cron(0 5 ? * SUN *)",
            timezone: None,
            delete_after_days: Some(90),
            windows: Some((60, 600)),
            selection: || {
                json!({
                    "SelectionName": "two-condition-resources",
                    "IamRoleArn": BACKUP_ROLE_ARN,
                    "ListOfTags": [
                        {
                            "ConditionType": "STRINGEQUALS",
                            "ConditionKey": "backup",
                            "ConditionValue": "weekly",
                        },
                        {
                            "ConditionType": "STRINGEQUALS",
                            "ConditionKey": "tier",
                            "ConditionValue": "gold",
                        },
                    ],
                })
            },
        },
    ]
}

/// The reference-architecture template the row deploys: the key, the bucket encrypted under
/// it, the vault encrypted under it, the plan whose rule targets that vault, and the
/// selection assigned to that plan.
fn reference_template(row: &Row) -> String {
    let mut encryption_by_default = serde_json::Map::new();
    encryption_by_default.insert("SSEAlgorithm".to_string(), json!(row.algorithm));
    if row.bucket_names_the_key {
        encryption_by_default.insert(
            "KMSMasterKeyID".to_string(),
            json!({"Fn::GetAtt": [KEY_ID, "Arn"]}),
        );
    }

    let mut rule = serde_json::Map::new();
    rule.insert("RuleName".to_string(), json!(row.rule_name));
    rule.insert("TargetBackupVault".to_string(), json!({"Ref": VAULT_ID}));
    rule.insert("ScheduleExpression".to_string(), json!(row.schedule));
    if let Some(timezone) = row.timezone {
        rule.insert("ScheduleExpressionTimezone".to_string(), json!(timezone));
    }
    if let Some(days) = row.delete_after_days {
        rule.insert("Lifecycle".to_string(), json!({"DeleteAfterDays": days}));
    }
    if let Some((start, completion)) = row.windows {
        rule.insert("StartWindowMinutes".to_string(), json!(start));
        rule.insert("CompletionWindowMinutes".to_string(), json!(completion));
    }

    let mut vault_properties = serde_json::Map::new();
    if let Some(name) = row.declared_vault {
        vault_properties.insert("BackupVaultName".to_string(), json!(name));
    }
    vault_properties.insert(
        "EncryptionKeyArn".to_string(),
        json!({"Fn::GetAtt": [KEY_ID, "Arn"]}),
    );

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a backup estate: a key, a versioned bucket, a vault, a plan and a \
                        selection",
        "Resources": {
            KEY_ID: {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the reference estate's backup key",
                    "KeyPolicy": key_policy(),
                },
            },
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": row.bucket,
                    "VersioningConfiguration": {"Status": row.versioning},
                    "BucketEncryption": {
                        "ServerSideEncryptionConfiguration": [{
                            "ServerSideEncryptionByDefault": Value::Object(encryption_by_default),
                        }],
                    },
                },
            },
            VAULT_ID: {
                "Type": "AWS::Backup::BackupVault",
                "Properties": Value::Object(vault_properties),
            },
            PLAN_ID: {
                "Type": "AWS::Backup::BackupPlan",
                "Properties": {
                    "BackupPlan": {
                        "BackupPlanName": row.plan_name,
                        "BackupPlanRule": [Value::Object(rule)],
                    },
                },
            },
            SELECTION_ID: {
                "Type": "AWS::Backup::BackupSelection",
                "Properties": {
                    "BackupPlanId": {"Ref": PLAN_ID},
                    "BackupSelection": (row.selection)(),
                },
            },
        },
        "Outputs": {
            "KeyArn": {"Value": {"Fn::GetAtt": [KEY_ID, "Arn"]}},
            "BucketName": {"Value": {"Ref": BUCKET_ID}},
            "VaultName": {"Value": {"Ref": VAULT_ID}},
            "VaultArn": {"Value": {"Fn::GetAtt": [VAULT_ID, "BackupVaultArn"]}},
            "PlanId": {"Value": {"Ref": PLAN_ID}},
        },
    })
    .to_string()
}

/// Every row: the whole reference estate the stack declares is provisioned in the services
/// that own it, the stack settles `CREATE_COMPLETE`, every handle it published resolves
/// there, and the teardown removes what it created.
#[tokio::test]
async fn the_backup_plan_reference_stack_deploys_and_destroys_in_its_own_region() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let router = build_router();
        let stack = format!("refarch-bkp-{index}");
        let template = reference_template(&row);

        let (code, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", &stack), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} with body {body}"
        );

        let (settled, described) = settled_stack_status(&router, region, &stack).await;
        if settled != CREATE_COMPLETE {
            let events = stack_events_body(&router, region, &stack).await;
            panic!(
                "case {case:?}: the stack must reach {CREATE_COMPLETE}, got {settled:?} in \
                 {described}; the stack recorded {events}"
            );
        }

        let (code, resources) = cloudformation(
            &router,
            region,
            "DescribeStackResources",
            &[("StackName", &stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackResources must answer 200, got {code} with body \
             {resources}"
        );
        let reported = physical_ids_of(&resources);
        let resource_statuses = pairs_of(&resources, "LogicalResourceId", "ResourceStatus");
        for logical in [KEY_ID, BUCKET_ID, VAULT_ID, PLAN_ID, SELECTION_ID] {
            let published = reported.get(logical).map(String::as_str).unwrap_or_default();
            assert!(
                !published.is_empty(),
                "case {case:?}: {logical} must publish the resource it created, got \
                 {published:?} in {resources}"
            );
            let recorded = resource_statuses
                .get(logical)
                .map(String::as_str)
                .unwrap_or_default();
            assert_eq!(
                recorded, CREATE_COMPLETE,
                "case {case:?}: {logical} must be {CREATE_COMPLETE}, got {recorded:?} in \
                 {resources}"
            );
        }
        let physical = |logical: &str| -> String {
            reported
                .get(logical)
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: no physical id for {logical:?}"))
        };
        let outputs: BTreeMap<String, String> = outputs_of(&described);
        let output = |key: &str| -> String { outputs.get(key).cloned().unwrap_or_default() };

        // The KEY: KMS itself resolves the id the stack published, as a usable customer
        // managed key whose ARN is the one the stack's outputs carry.
        let key_id = physical(KEY_ID);
        let (code, key) = kms(
            &router,
            region,
            "DescribeKey",
            &json!({"KeyId": key_id.clone()}),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: KMS must resolve the key id the stack published, got {code} with \
             {key}"
        );
        let key_arn = key["KeyMetadata"]["Arn"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            key["KeyMetadata"]["KeyId"].as_str(),
            Some(key_id.as_str()),
            "case {case:?}: KMS must report the key asked for, got {key}"
        );
        assert_eq!(
            key["KeyMetadata"]["KeyManager"].as_str(),
            Some(KEY_MANAGER_CUSTOMER),
            "case {case:?}: the stack's key must be customer managed, got {key}"
        );
        assert_eq!(
            key["KeyMetadata"]["KeyState"].as_str(),
            Some(KEY_STATE_ENABLED),
            "case {case:?}: the stack's key must be usable, got {key}"
        );
        assert_eq!(
            output("KeyArn"),
            key_arn,
            "case {case:?}: the KeyArn output must be the ARN KMS minted {key_arn:?}, got {:?}",
            output("KeyArn")
        );

        // The BUCKET: Amazon S3 holds it at THAT Region's endpoint, reports that Region as
        // the bucket's own, and serves the two configuration calls the provider made on it
        // after the create — calls a provider addressed at another Region could not have
        // made.
        let bucket = physical(BUCKET_ID);
        assert_eq!(
            bucket, row.bucket,
            "case {case:?}: the stack must report the bucket it created, got {bucket:?}"
        );
        assert_eq!(
            output("BucketName"),
            row.bucket,
            "case {case:?}: the BucketName output must be the declared bucket, got {:?}",
            output("BucketName")
        );
        let held = s3(&router, region, "HEAD", &format!("/{bucket}")).await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold {bucket} at the {region} endpoint, got {} {}",
            held.status, held.body
        );
        assert_eq!(
            held.bucket_region.as_deref(),
            Some(region),
            "case {case:?}: the bucket must be reported in {region}, got {:?}",
            held.bucket_region
        );
        let versioning = s3(&router, region, "GET", &format!("/{bucket}?versioning")).await;
        assert_eq!(
            versioning.status, 200,
            "case {case:?}: GetBucketVersioning must answer 200, got {} {}",
            versioning.status, versioning.body
        );
        assert_eq!(
            opt_element(&versioning.body, "Status").as_deref(),
            Some(row.versioning),
            "case {case:?}: the declared versioning must read back, got {}",
            versioning.body
        );
        let encryption = s3(&router, region, "GET", &format!("/{bucket}?encryption")).await;
        assert_eq!(
            encryption.status, 200,
            "case {case:?}: GetBucketEncryption must answer 200, got {} {}",
            encryption.status, encryption.body
        );
        let (algorithm, bucket_key) = reported_encryption(&encryption.body);
        assert_eq!(
            algorithm.as_deref(),
            Some(row.algorithm),
            "case {case:?}: the bucket must report the declared algorithm, got {}",
            encryption.body
        );
        let expected_bucket_key = row.bucket_names_the_key.then(|| key_arn.clone());
        assert_eq!(
            bucket_key, expected_bucket_key,
            "case {case:?}: the bucket must report {expected_bucket_key:?} as its default key, \
             got {}",
            encryption.body
        );

        // The VAULT: AWS Backup resolves the name the stack published, under the ARN the
        // stack reported for it, encrypted with the key the SAME stack created.
        let vault = physical(VAULT_ID);
        if let Some(declared) = row.declared_vault {
            assert_eq!(
                vault, declared,
                "case {case:?}: the vault's physical id must be the declared name \
                 {declared:?}, got {vault:?}"
            );
        }
        let expected_vault_arn = format!("arn:aws:backup:{region}:{ACCOUNT}:backup-vault:{vault}");
        assert_eq!(
            output("VaultName"),
            vault,
            "case {case:?}: the VaultName output must be the vault name {vault:?}, got {:?}",
            output("VaultName")
        );
        assert_eq!(
            output("VaultArn"),
            expected_vault_arn,
            "case {case:?}: the VaultArn output must be {expected_vault_arn:?}, got {:?}",
            output("VaultArn")
        );
        let (code, described_vault) =
            backup(&router, region, "GET", &format!("/backup-vaults/{vault}")).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeBackupVault must resolve the name the stack published, got \
             {code} with {described_vault}"
        );
        assert_eq!(
            described_vault["BackupVaultArn"].as_str(),
            Some(expected_vault_arn.as_str()),
            "case {case:?}: the vault must report {expected_vault_arn}, got {described_vault}"
        );
        assert_eq!(
            described_vault["EncryptionKeyArn"].as_str(),
            Some(key_arn.as_str()),
            "case {case:?}: the vault must be encrypted with the key the stack created \
             ({key_arn}), got {described_vault}"
        );

        // The PLAN: the physical id is the one AWS Backup MINTED, and that service resolves
        // it to the plan the template declared — with its own defaults where the rule stated
        // no window.
        let plan_id = physical(PLAN_ID);
        assert_eq!(
            output("PlanId"),
            plan_id,
            "case {case:?}: the PlanId output must be the minted plan id {plan_id:?}, got {:?}",
            output("PlanId")
        );
        let (code, plan) = backup(&router, region, "GET", &format!("/backup/plans/{plan_id}")).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetBackupPlan must resolve the id the stack published, got {code} \
             with {plan}"
        );
        assert_eq!(
            plan.pointer("/BackupPlan/BackupPlanName").and_then(Value::as_str),
            Some(row.plan_name),
            "case {case:?}: the plan must carry the declared name, got {plan}"
        );
        let rules = plan
            .pointer("/BackupPlan/Rules")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            rules.len(),
            1,
            "case {case:?}: the plan must carry the one declared rule, got {plan}"
        );
        let read_rule = &rules[0];
        assert_eq!(
            read_rule.get("RuleName").and_then(Value::as_str),
            Some(row.rule_name),
            "case {case:?}: the rule must carry the declared name, got {read_rule}"
        );
        // The one member the type spells differently from the API it reaches:
        // `TargetBackupVault` in a template, `TargetBackupVaultName` on the wire.
        assert_eq!(
            read_rule.get("TargetBackupVaultName").and_then(Value::as_str),
            Some(vault.as_str()),
            "case {case:?}: the rule must target the vault the same stack created \
             ({vault:?}), got {read_rule}"
        );
        assert_eq!(
            read_rule.get("ScheduleExpression").and_then(Value::as_str),
            Some(row.schedule),
            "case {case:?}: the rule must carry the declared schedule, got {read_rule}"
        );
        assert_eq!(
            read_rule
                .get("ScheduleExpressionTimezone")
                .and_then(Value::as_str),
            Some(row.timezone.unwrap_or(DEFAULT_SCHEDULE_TIMEZONE)),
            "case {case:?}: the rule must carry the declared timezone, got {read_rule}"
        );
        let (expected_start, expected_completion) = row.windows.unwrap_or((
            DEFAULT_START_WINDOW_MINUTES,
            DEFAULT_COMPLETION_WINDOW_MINUTES,
        ));
        assert_eq!(
            read_rule.get("StartWindowMinutes").and_then(Value::as_i64),
            Some(expected_start),
            "case {case:?}: the rule must carry StartWindowMinutes {expected_start}, got \
             {read_rule}"
        );
        assert_eq!(
            read_rule
                .get("CompletionWindowMinutes")
                .and_then(Value::as_i64),
            Some(expected_completion),
            "case {case:?}: the rule must carry CompletionWindowMinutes \
             {expected_completion}, got {read_rule}"
        );
        assert_eq!(
            read_rule
                .pointer("/Lifecycle/DeleteAfterDays")
                .and_then(Value::as_i64),
            row.delete_after_days,
            "case {case:?}: the rule must carry the declared lifecycle, got {read_rule}"
        );

        // The SELECTION: the plan lists the selection the stack created, and the body that
        // service reports is the one the template declared.
        let selection_id = physical(SELECTION_ID);
        let (code, listed) = backup(
            &router,
            region,
            "GET",
            &format!("/backup/plans/{plan_id}/selections"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ListBackupSelections must answer 200, got {code} with {listed}"
        );
        let listed_ids: Vec<&str> = listed["BackupSelectionsList"]
            .as_array()
            .map(|members| {
                members
                    .iter()
                    .filter_map(|member| member.get("SelectionId").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            listed_ids,
            vec![selection_id.as_str()],
            "case {case:?}: the plan must list the selection the stack created, got {listed}"
        );
        let (code, answered_selection) = backup(
            &router,
            region,
            "GET",
            &format!("/backup/plans/{plan_id}/selections/{selection_id}"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetBackupSelection must answer 200, got {code} with \
             {answered_selection}"
        );
        for (member, value) in (row.selection)()
            .as_object()
            .expect("a declared selection is an object")
        {
            assert_eq!(
                answered_selection
                    .pointer("/BackupSelection")
                    .and_then(|body| body.get(member)),
                Some(value),
                "case {case:?}: the selection's {member} must be {value}, got \
                 {answered_selection}"
            );
        }

        // Destroying the stack removes what it created, in the services that hold it: the
        // bucket and the backup estate are gone, and the key — which KMS deletes only after
        // its waiting period — is scheduled for deletion.
        let (code, body) =
            cloudformation(&router, region, "DeleteStack", &[("StackName", &stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} with body {body}"
        );
        let giving_up_at = Instant::now() + SETTLE_DEADLINE;
        let mut gone = s3(&router, region, "HEAD", &format!("/{bucket}")).await;
        while gone.status == 200 && Instant::now() < giving_up_at {
            tokio::time::sleep(POLL_INTERVAL).await;
            gone = s3(&router, region, "HEAD", &format!("/{bucket}")).await;
        }
        assert_ne!(
            gone.status, 200,
            "case {case:?}: Amazon S3 must hold no bucket {bucket:?} once the stack deleted \
             it, the read answered {} {}",
            gone.status, gone.body
        );
        let (code, refused) = backup(
            &router,
            region,
            "GET",
            &format!("/backup/plans/{plan_id}/selections/{selection_id}"),
        )
        .await;
        assert_eq!(
            code, 400,
            "case {case:?}: GetBackupSelection must refuse the deleted selection, got {code} \
             with {refused}"
        );
        // The teardown removed the selection AND the plan that held it, and that read
        // resolves the plan first, so the half it cannot resolve is the `BackupPlanId` — the
        // modelled refusal of a parameter value, which is how a client tells a plan it no
        // longer holds from a selection the plan does not hold.
        assert!(
            refused["__type"]
                .as_str()
                .is_some_and(|code| code.ends_with(SELECTION_PLAN_REFUSAL)),
            "case {case:?}: the deleted selection must be refused as \
             {SELECTION_PLAN_REFUSAL}, got {refused}"
        );
        let (code, refused) =
            backup(&router, region, "GET", &format!("/backup/plans/{plan_id}")).await;
        assert_eq!(
            code, 400,
            "case {case:?}: GetBackupPlan must refuse the deleted plan, got {code} with \
             {refused}"
        );
        assert!(
            refused["__type"]
                .as_str()
                .is_some_and(|code| code.ends_with(NOT_FOUND_REFUSAL)),
            "case {case:?}: the deleted plan must be refused as {NOT_FOUND_REFUSAL}, got \
             {refused}"
        );
        let (code, refused) = backup(&router, region, "GET", &format!("/backup-vaults/{vault}")).await;
        assert_ne!(
            code, 200,
            "case {case:?}: AWS Backup must hold no vault {vault:?} once the stack deleted it, \
             the read answered {code} with {refused}"
        );
        let (code, key) = kms(&router, region, "DescribeKey", &json!({"KeyId": key_id})).await;
        assert_eq!(
            code, 200,
            "case {case:?}: KMS must still resolve a key whose deletion is scheduled, got \
             {code} with {key}"
        );
        assert_eq!(
            key["KeyMetadata"]["KeyState"].as_str(),
            Some(KEY_STATE_PENDING_DELETION),
            "case {case:?}: the stack's key must be scheduled for deletion, got {key}"
        );

        // ...and the stack itself reports the teardown it completed: either it settles
        // DELETE_COMPLETE or CloudFormation no longer resolves it by name, which is the
        // refusal a client naming a deleted stack is answered.
        let giving_up_at = Instant::now() + SETTLE_DEADLINE;
        let mut read = described_stack(&router, region, &stack).await;
        while read.0 == 200 && read.1 != DELETE_COMPLETE && Instant::now() < giving_up_at {
            tokio::time::sleep(POLL_INTERVAL).await;
            read = described_stack(&router, region, &stack).await;
        }
        let (code, settled, described) = read;
        assert!(
            (code == 200 && settled == DELETE_COMPLETE) || code == 400,
            "case {case:?}: the stack must settle {DELETE_COMPLETE} or no longer resolve, got \
             {code} reporting {settled:?} in {described}"
        );
    }
}
