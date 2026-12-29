// SPDX-License-Identifier: CC0-1.0

//! `ExecuteProvisionedProductPlan` over the wire, driven as awsJson1_1 requests through a
//! `MultiServiceRouter` carrying Service Catalog beside the services a plan is computed
//! out of and the ones the resources it plans really live in.
//!
//! The rules under test:
//!
//! * executing a plan "provisions or modifies a product based on the resource changes for
//!   the specified plan": the resource changes the plan lists are CARRIED OUT, so the
//!   resources the product version's template declares exist in the services that own
//!   them once the execution has settled, and the stack behind the provisioned product is
//!   the one the plan's change set belongs to;
//! * the execution is one request operation on that provisioned product, so it mints ONE
//!   record of that operation, answered in the non-terminal status the clock owes the
//!   completion of, every member of which comes from the plan and the provisioned product
//!   it names;
//!   that record carries ONE `RecordType` — the operation carried out on the provisioned
//!   product — and every READ of it reports that same type for that same `RecordId`:
//!   `DescribeRecord` and `ListRecordHistory`, in flight and settled alike. What an execution
//!   ANSWERS is the operation the PLAN asked for, which is not always that one word: a plan
//!   created for a provisioned product this account does not hold provisions it
//!   (`PROVISION_PRODUCT`), while the record of the change that provisioning applies to the
//!   provisioned product the plan registered is kept, and read back, as
//!   `UPDATE_PROVISIONED_PRODUCT`. A repeat of the execution request is answered what that
//!   request was answered;
//! * a plan is executed ONCE: a repeat of the request that executed it replays that
//!   execution's record, and any other execution of it is refused on the status the plan
//!   is now in, as is a plan whose change set was never computed;
//! * a plan id that resolves to no stored plan is refused as a missing plan.
//!
//! The rows differ along what the rules generalise over: how many resources the staged
//! template declares, the product type planned, whether the provisioned product already
//! existed, the tags and the provisioning parameters the plan carries.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    seed_launch_path, call, create_portfolio, create_product_with_info,
    create_template_bucket, emulator_with_template_services, error_code,
    first_provisioning_artifact_id, is_catalog_id, message, s3, stage_template,
    staged_template_url, tag_list, tag_map, ACCOUNT_ID,
};

/// The only `ProvisionedProductPlanType` the model declares
/// (`smithy_query query="shape" shape="ProvisionedProductPlanType"`).
const PLAN_TYPE: &str = "CLOUDFORMATION";

/// `ProvisionedProductPlanStatus`'s terminal value for a plan that was created
/// (`smithy_query query="shape" shape="ProvisionedProductPlanStatus"`:
/// CREATE_IN_PROGRESS, CREATE_SUCCESS, CREATE_FAILED, EXECUTE_IN_PROGRESS,
/// EXECUTE_SUCCESS, EXECUTE_FAILED).
const CREATE_SUCCESS: &str = "CREATE_SUCCESS";

/// `ProvisionedProductPlanStatus`'s terminal value for a plan that could not be created.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// `ProvisionedProductPlanStatus`'s terminal value for a plan whose execution completed.
const EXECUTE_SUCCESS: &str = "EXECUTE_SUCCESS";

/// `RecordStatus`'s non-terminal first value, "the request was created but the operation
/// has not started" (`smithy_query query="shape" shape="RecordStatus"`).
const CREATED: &str = "CREATED";

/// The error code an execution of a plan that is in no state to be executed is refused
/// with: the plan is a parameter of the request, so the state it is in makes that
/// parameter invalid (`smithy_query query="operation"
/// operation="ExecuteProvisionedProductPlan"` models InvalidParametersException,
/// InvalidStateException and ResourceNotFoundException, all at HTTP 400).
const INVALID_PARAMETERS: &str = "InvalidParametersException";

/// The fixed text of that refusal's message, which the status the plan is in follows.
const INVALID_PLAN_STATE_PREFIX: &str = "Cannot execute ProvisionProduct Plan. Plan is in \
                                         Invalid State ";

/// `RecordStatus`'s terminal value for an operation that completed.
const SUCCEEDED: &str = "SUCCEEDED";

/// The `RecordType` of the record of a request that provisions a product
/// (`smithy_query query="doc" shape="RecordDetail" member="RecordType"`:
/// PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT).
const PROVISION_PRODUCT: &str = "PROVISION_PRODUCT";

/// The `RecordType` of the record of a request that modifies an existing provisioned
/// product (`smithy_query query="doc" shape="RecordDetail" member="RecordType"`:
/// PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT).
const UPDATE_PROVISIONED_PRODUCT: &str = "UPDATE_PROVISIONED_PRODUCT";

/// `ProvisionedProductStatus`'s stable value (`smithy_query query="shape"
/// shape="ProvisionedProductStatus"`: AVAILABLE, UNDER_CHANGE, TAINTED, ERROR,
/// PLAN_IN_PROGRESS).
const AVAILABLE: &str = "AVAILABLE";

/// The `OutputKey` Service Catalog reports the stack of a CloudFormation-backed
/// provisioned product under, beside the outputs that stack's own template declares.
const STACK_ARN_OUTPUT: &str = "CloudformationStackARN";

/// How long a poll keeps looking for a condition the emulator's clock owes before it
/// gives up. Far longer than any span this emulator settles on, so a loaded or slow host
/// cannot fail a case a fast one passes: the loop waits for the CONDITION, never for a
/// fixed time.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A staged product template declaring ONE bucket, named by a parameter so the launch the
/// plan plans is the one the plan's own parameters describe.
fn one_bucket_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "A staged product template",
        "Parameters": {"BucketName": {"Type": "String"}},
        "Resources": {
            "Data": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "BucketName"}}
            }
        }
    })
    .to_string()
}

/// A staged template declaring TWO buckets, each named by a parameter, so a plan over it
/// carries out more than one resource change.
fn two_bucket_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {"BucketName": {"Type": "String"}, "ArchiveName": {"Type": "String"}},
        "Resources": {
            "Data": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "BucketName"}}
            },
            "Archive": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "ArchiveName"}}
            }
        }
    })
    .to_string()
}

/// One row of the execution table.
struct ExecutionCase {
    case: &'static str,
    /// The template the row's product version names.
    template: fn() -> String,
    /// Whether the template declares the second (archive) bucket, which the plan then has
    /// to name a parameter for.
    archives: bool,
    /// The `ProductType` of the product the row plans a provisioning of.
    product_type: &'static str,
    /// Whether this account already holds the provisioned product when the plan is
    /// created: a plan for a name it does not hold PROVISIONS a new one, a plan for one it
    /// holds MODIFIES it.
    provisioned_first: bool,
    tags: &'static [(&'static str, &'static str)],
    /// The `RecordType` the execution's own answer states — and a repeat of that request:
    /// the operation the PLAN asked for.
    answered_record_type: &'static str,
    /// The `RecordType` the record KEEPS, which every read of it reports — `DescribeRecord`
    /// and `ListRecordHistory`: the operation carried out on the provisioned product.
    kept_record_type: &'static str,
}

/// The launch one row plans a provisioning of.
struct Launch {
    product_id: String,
    artifact_id: String,
    portfolio_id: String,
    /// The id minted for the product's one launch path, which a plan names as `PathId`.
    path_id: String,
}

/// Stage `template`, create one product of `product_type` whose only version names it, put
/// that product in one portfolio and answer the launch that makes.
async fn seed_launch(
    router: &MultiServiceRouter,
    slug: &str,
    product_type: &str,
    template: &str,
) -> Launch {
    let key = format!("{slug}/template.json");
    stage_template(router, &key, template).await;
    let product_id = create_product_with_info(
        router,
        &format!("{slug}-product"),
        product_type,
        // The accepted `Info` keys are the model's own:
        // `ProvisioningArtifactProperties$Info` documents
        // "Keys accepted: [ LoadTemplateFromURL, ImportFromPhysicalId ]".
        &json!({"LoadTemplateFromURL": staged_template_url(&key)}),
        slug,
    )
    .await;
    let artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    let portfolio_id = create_portfolio(
        router,
        &format!("{slug}-portfolio"),
        "acme",
        &[],
        &format!("{slug}-portfolio"),
    )
    .await;
    let path_id = seed_launch_path(router, &product_id, &portfolio_id).await;
    Launch {
        product_id,
        artifact_id,
        portfolio_id,
        path_id,
    }
}

/// `parameters` as the modelled `UpdateProvisioningParameters` list a plan carries.
fn plan_parameters(parameters: &[(String, String)]) -> Value {
    Value::Array(
        parameters
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value, "UsePreviousValue": false}))
            .collect(),
    )
}

/// `parameters` as the modelled `ProvisioningParameters` list a provisioning request
/// carries.
fn provisioning_parameters(parameters: &[(String, String)]) -> Value {
    Value::Array(
        parameters
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    )
}

/// Describe one plan.
async fn describe_plan(router: &MultiServiceRouter, plan_id: &str) -> (u16, Value) {
    call(
        router,
        "DescribeProvisionedProductPlan",
        &json!({"PlanId": plan_id}),
    )
    .await
}

/// The status a plan describe reports.
fn plan_status(case: &str, body: &Value) -> String {
    body["ProvisionedProductPlanDetails"]["Status"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no plan Status in {body}"))
        .to_string()
}

/// Look at the plan until it reports `wanted`, or the generous deadline passes: a plan's
/// status settles on the emulator's clock, so the loop waits for the CONDITION and never
/// for a fixed time.
async fn plan_settles_to(
    router: &MultiServiceRouter,
    case: &str,
    plan_id: &str,
    wanted: &str,
) -> Value {
    let started = std::time::Instant::now();
    loop {
        let (status, body) = describe_plan(router, plan_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected plan {plan_id} to be described, got {status} with {body}"
        );
        let reported = plan_status(case, &body);
        if reported == wanted {
            return body;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected plan {plan_id} to reach {wanted}, last reported \
             {reported:?} with {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at the provisioned product `name` until it reports `wanted`, or the deadline
/// passes, and answer the detail it then reports.
async fn provisioned_product_settles_to(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    wanted: &str,
) -> Value {
    let started = std::time::Instant::now();
    loop {
        let (status, body) = call(router, "DescribeProvisionedProduct", &json!({"Name": name})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected provisioned product {name} to be described, got {status} \
             with {body}"
        );
        let detail = &body["ProvisionedProductDetail"];
        let reported = detail["Status"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no provisioned product Status in {body}"))
            .to_string();
        if reported == wanted {
            return detail.clone();
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected provisioned product {name} to reach {wanted}, last \
             reported {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at the record `record_id` until it reports `wanted`, or the deadline passes, and
/// answer the `RecordDetail` it then carries.
async fn record_settles_to(
    router: &MultiServiceRouter,
    case: &str,
    record_id: &str,
    wanted: &str,
) -> Value {
    let started = std::time::Instant::now();
    loop {
        let (status, body) = call(router, "DescribeRecord", &json!({"Id": record_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected record {record_id} to be described, got {status} with {body}"
        );
        let detail = &body["RecordDetail"];
        let reported = detail["Status"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no record Status in {body}"))
            .to_string();
        if reported == wanted {
            return detail.clone();
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected record {record_id} to reach {wanted}, last reported \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether Amazon S3 holds the bucket `bucket` — the resource the executed template
/// declared, read from the service that OWNS it rather than from anything Service Catalog
/// reported.
async fn bucket_exists(router: &MultiServiceRouter, bucket: &str) -> bool {
    let (status, _) = s3(router, "HEAD", &format!("/{bucket}"), b"").await;
    status == 200
}

/// Look for the bucket `bucket` in Amazon S3 until it is there, or the deadline passes:
/// the resources an execution creates come into existence as the operation settles.
async fn bucket_appears(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let started = std::time::Instant::now();
    loop {
        if bucket_exists(router, bucket).await {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the executed plan to create the bucket {bucket} in \
             Amazon S3, and Amazon S3 holds no such bucket"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The outputs Service Catalog reports for the provisioned product `name`, as
/// `key -> value`.
async fn provisioned_product_outputs(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> BTreeMap<String, String> {
    let (status, body) = call(
        router,
        "GetProvisionedProductOutputs",
        &json!({"ProvisionedProductName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the outputs of {name} to be reported, got {status} with {body}"
    );
    body["Outputs"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Outputs list, got {body}"))
        .iter()
        .map(|output| {
            (
                output["OutputKey"].as_str().unwrap_or_default().to_string(),
                output["OutputValue"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Executing a plan carries the resource changes it lists OUT: the resources the product
/// version's template declares come to exist in the services that own them, the record of
/// the operation says which operation it was, and the plan and the provisioned product
/// report that execution afterwards.
#[tokio::test]
async fn executing_a_plan_carries_the_planned_change_out() {
    let cases = [
        ExecutionCase {
            case: "a plan for a new provisioned product, one declared bucket, no tags",
            template: one_bucket_template,
            archives: false,
            product_type: "CLOUD_FORMATION_TEMPLATE",
            provisioned_first: false,
            tags: &[],
            answered_record_type: PROVISION_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
        ExecutionCase {
            case: "a plan for a new provisioned product, two declared buckets, two tags",
            template: two_bucket_template,
            archives: true,
            product_type: "CLOUD_FORMATION_TEMPLATE",
            provisioned_first: false,
            tags: &[("env", "prod"), ("owner", "platform")],
            answered_record_type: PROVISION_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
        ExecutionCase {
            case: "a plan for a provisioned product this account already holds",
            template: one_bucket_template,
            archives: false,
            product_type: "CLOUD_FORMATION_TEMPLATE",
            provisioned_first: true,
            tags: &[("env", "stage")],
            answered_record_type: UPDATE_PROVISIONED_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
        ExecutionCase {
            case: "a Marketplace product's plan for a new provisioned product",
            template: one_bucket_template,
            archives: false,
            product_type: "MARKETPLACE",
            provisioned_first: false,
            tags: &[("tier", "2")],
            answered_record_type: PROVISION_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
    ];

    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    for (row, case) in cases.iter().enumerate() {
        let slug = format!("exec-{row}");
        let launch = seed_launch(&router, &slug, case.product_type, &(case.template)()).await;
        let provisioned_name = format!("{slug}-pp");
        // The buckets the row's plan declares, named after the row so no two rows share a
        // bucket: the plan's parameters are what name them.
        let mut planned: Vec<(String, String)> =
            vec![("BucketName".to_string(), format!("{slug}-planned"))];
        if case.archives {
            planned.push(("ArchiveName".to_string(), format!("{slug}-archive")));
        }

        // A row whose provisioned product already exists provisions it FIRST, with
        // different bucket names: the plan then plans a change to it rather than its
        // creation.
        if case.provisioned_first {
            let already: Vec<(String, String)> = planned
                .iter()
                .map(|(key, value)| (key.clone(), format!("{value}-before")))
                .collect();
            let (status, provisioned) = call(
                &router,
                "ProvisionProduct",
                &json!({
                    "ProductId": launch.product_id,
                    "ProvisioningArtifactId": launch.artifact_id,
                    "ProvisionedProductName": provisioned_name,
                    "ProvisioningParameters": provisioning_parameters(&already),
                    "ProvisionToken": format!("{slug}-provision"),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected the product to be provisioned first, got {status} with \
                 {provisioned}",
                case.case
            );
            provisioned_product_settles_to(&router, case.case, &provisioned_name, AVAILABLE).await;
        }

        // The plan, and the change set behind it.
        let mut plan_request = json!({
            "PlanName": format!("{slug}-plan"),
            "PlanType": PLAN_TYPE,
            "ProductId": launch.product_id,
            "ProvisionedProductName": provisioned_name,
            "ProvisioningArtifactId": launch.artifact_id,
            "PathId": launch.path_id,
            "ProvisioningParameters": plan_parameters(&planned),
            "IdempotencyToken": format!("{slug}-plan-token"),
        });
        if !case.tags.is_empty() {
            plan_request["Tags"] = tag_list(case.tags);
        }
        let (status, created) = call(&router, "CreateProvisionedProductPlan", &plan_request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the plan to be created, got {status} with {created}",
            case.case
        );
        let plan_id = created["PlanId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no PlanId in {created}", case.case))
            .to_string();
        let provision_product_id = created["ProvisionProductId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no ProvisionProductId in {created}", case.case))
            .to_string();
        let before = plan_settles_to(&router, case.case, &plan_id, CREATE_SUCCESS).await;
        let planned_at = before["ProvisionedProductPlanDetails"]["CreatedTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {:?}: no plan CreatedTime in {before}", case.case));

        // The execution itself: the record it answers is the record of ONE operation on
        // the provisioned product, answered in the non-terminal status.
        let (status, executed) = call(
            &router,
            "ExecuteProvisionedProductPlan",
            &json!({"PlanId": plan_id, "IdempotencyToken": format!("{slug}-exec-token")}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the plan to be executed, got {status} with {executed}",
            case.case
        );
        let detail = &executed["RecordDetail"];
        let record_id = detail["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no RecordId in {executed}", case.case))
            .to_string();
        assert!(
            is_catalog_id("rec", &record_id),
            "case {:?}: expected a minted record id, got {record_id:?}",
            case.case
        );
        assert_eq!(
            detail["Status"].as_str(),
            Some(CREATED),
            "case {:?}: expected the execution to be answered in flight, got {executed}",
            case.case
        );
        assert_eq!(
            detail["RecordType"].as_str(),
            Some(case.answered_record_type),
            "case {:?}: expected the execution to answer the operation the plan asked for, \
             got {executed}",
            case.case
        );
        assert_eq!(
            detail["ProvisionedProductId"].as_str(),
            Some(provision_product_id.as_str()),
            "case {:?}: expected the provisioned product the plan named, got {executed}",
            case.case
        );
        assert_eq!(
            detail["ProvisionedProductName"].as_str(),
            Some(provisioned_name.as_str()),
            "case {:?}: expected the provisioned product's name, got {executed}",
            case.case
        );
        assert_eq!(
            detail["ProductId"].as_str(),
            Some(launch.product_id.as_str()),
            "case {:?}: expected the product the plan provisions, got {executed}",
            case.case
        );
        assert_eq!(
            detail["ProvisioningArtifactId"].as_str(),
            Some(launch.artifact_id.as_str()),
            "case {:?}: expected the product version the plan provisions, got {executed}",
            case.case
        );
        assert_eq!(
            detail["PathId"].as_str(),
            Some(launch.path_id.as_str()),
            "case {:?}: expected the launch path the plan provisions through, got {executed}",
            case.case
        );
        assert_eq!(
            detail["RecordErrors"],
            json!([]),
            "case {:?}: expected no errors on an execution in flight, got {executed}",
            case.case
        );
        let expected_tags: BTreeMap<String, String> = case
            .tags
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        assert_eq!(
            tag_map(case.case, &detail["RecordTags"]),
            expected_tags,
            "case {:?}: expected the tags the plan carried, got {executed}",
            case.case
        );

        // What the execution CARRIED OUT: the record completes, and the buckets the
        // template declares exist in Amazon S3, which is the service that owns them.
        let settled = record_settles_to(&router, case.case, &record_id, SUCCEEDED).await;
        assert_eq!(
            settled["RecordType"].as_str(),
            Some(case.kept_record_type),
            "case {:?}: a read of the record reports the operation carried out on the \
             provisioned product, got {settled}",
            case.case
        );
        // Service Catalog records what it provisioned once it HAS provisioned it, so the
        // settled record of an execution carries the tags recording the graph it went
        // through, naming the version the plan provisioned, beside the plan's own tags
        // (the `record_tags_and_outputs` suite asserts all five of them against the
        // resources the catalogue reports).
        let settled_tags = tag_map(case.case, &settled["RecordTags"]);
        assert_eq!(
            settled_tags
                .get("aws:servicecatalog:provisioningArtifactIdentifier")
                .map(String::as_str),
            Some(launch.artifact_id.as_str()),
            "case {:?}: expected the settled record to name the version the execution \
             provisioned, got {settled_tags:?}",
            case.case
        );
        for (key, value) in &expected_tags {
            assert_eq!(
                settled_tags.get(key),
                Some(value),
                "case {:?}: expected the plan's tag {key}={value} on the settled record, got \
                 {settled_tags:?}",
                case.case
            );
        }
        for (_, bucket) in &planned {
            bucket_appears(&router, case.case, bucket).await;
        }

        // ...and the product's own record HISTORY reports that record the same way the
        // record's own read does: both are reads of the record Service Catalog keeps.
        let (status, listed) = call(
            &router,
            "ListRecordHistory",
            &json!({
                "AccessLevelFilter": {"Key": "Account", "Value": "self"},
                "SearchFilter": {"Key": "provisionedproduct", "Value": provision_product_id},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the product's record history to be listed, got {status} with \
             {listed}",
            case.case
        );
        let history: Vec<(String, String)> = listed["RecordDetails"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a RecordDetails list, got {listed}",
                    case.case
                )
            })
            .iter()
            .map(|detail| {
                (
                    detail["RecordId"].as_str().unwrap_or_default().to_string(),
                    detail["RecordType"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert!(
            history.contains(&(record_id.clone(), case.kept_record_type.to_string())),
            "case {:?}: expected the history to carry the execution's own record as a \
             {} record, got {history:?}",
            case.case,
            case.kept_record_type
        );

        // The provisioned product the execution provisioned or modified: settled, carrying
        // this execution's record as its last and its last successful provisioning, and
        // the product version the plan named.
        let provisioned =
            provisioned_product_settles_to(&router, case.case, &provisioned_name, AVAILABLE).await;
        assert_eq!(
            provisioned["LastRecordId"].as_str(),
            Some(record_id.as_str()),
            "case {:?}: expected the execution's record to be the last one, got {provisioned}",
            case.case
        );
        assert_eq!(
            provisioned["LastProvisioningRecordId"].as_str(),
            Some(record_id.as_str()),
            "case {:?}: expected the execution to be the last provisioning request, got \
             {provisioned}",
            case.case
        );
        assert_eq!(
            provisioned["LastSuccessfulProvisioningRecordId"].as_str(),
            Some(record_id.as_str()),
            "case {:?}: expected the execution to be the last successful provisioning, got \
             {provisioned}",
            case.case
        );
        assert_eq!(
            provisioned["ProvisioningArtifactId"].as_str(),
            Some(launch.artifact_id.as_str()),
            "case {:?}: expected the product version the plan provisioned, got {provisioned}",
            case.case
        );

        // The stack the executed change set belongs to IS the resource behind the
        // provisioned product, which is what its outputs report.
        let outputs = provisioned_product_outputs(&router, case.case, &provisioned_name).await;
        let stack_arn = outputs.get(STACK_ARN_OUTPUT).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the stack of the executed plan to be reported as \
                 {STACK_ARN_OUTPUT}, got {outputs:?}",
                case.case
            )
        });
        // The execution LEFT that deployment standing, so the record of it reports its
        // outputs too — "information about the product created as the result of a request"
        // is what stands after the request, and a change to a provisioned product leaves
        // what it changed standing.
        let (status, described) = call(&router, "DescribeRecord", &json!({"Id": record_id})).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the settled record to be described, got {status} with \
             {described}",
            case.case
        );
        let reported: BTreeMap<String, String> = described["RecordOutputs"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: no RecordOutputs list in {described}",
                    case.case
                )
            })
            .iter()
            .map(|output| {
                (
                    output["OutputKey"].as_str().unwrap_or_default().to_string(),
                    output["OutputValue"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        assert_eq!(
            reported.get(STACK_ARN_OUTPUT),
            Some(stack_arn),
            "case {:?}: expected the record of the execution to report the deployment it \
             left standing, got {described}",
            case.case
        );
        // AWS names the stack of a provisioned product `SC-<account id>-<provisioned
        // product id>`, and a stack's id is its ARN
        // (`arn:aws:cloudformation:<region>:<account>:stack/<name>/<id>`).
        assert!(
            stack_arn.contains(&format!(
                "stack/SC-{ACCOUNT_ID}-{provision_product_id}/"
            )),
            "case {:?}: expected the stack of this provisioned product, got {stack_arn:?}",
            case.case
        );

        // And the plan itself reports the execution: its terminal execution status, and an
        // update instant no earlier than its creation.
        let after = plan_settles_to(&router, case.case, &plan_id, EXECUTE_SUCCESS).await;
        let details = &after["ProvisionedProductPlanDetails"];
        assert_eq!(
            details.get("StatusMessage"),
            None,
            "case {:?}: expected no status message on an execution that succeeded, got {after}",
            case.case
        );
        let updated_at = details["UpdatedTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {:?}: no plan UpdatedTime in {after}", case.case));
        assert!(
            updated_at >= planned_at,
            "case {:?}: expected the executed plan's update instant to be no earlier than \
             its creation ({planned_at}), got {updated_at}",
            case.case
        );
        assert_eq!(
            details["PlanId"].as_str(),
            Some(plan_id.as_str()),
            "case {:?}: expected the executed plan to still be addressable, got {after}",
            case.case
        );
    }
}

/// A plan is executed ONCE: a repeat of the request that executed it replays that
/// execution's record, and any other execution of it is refused on the status the plan is
/// now in.
#[tokio::test]
async fn a_plan_is_executed_once() {
    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    let launch = seed_launch(
        &router,
        "once",
        "CLOUD_FORMATION_TEMPLATE",
        &one_bucket_template(),
    )
    .await;

    let (status, created) = call(
        &router,
        "CreateProvisionedProductPlan",
        &json!({
            "PlanName": "once-plan",
            "PlanType": PLAN_TYPE,
            "ProductId": launch.product_id,
            "ProvisionedProductName": "once-pp",
            "ProvisioningArtifactId": launch.artifact_id,
            "ProvisioningParameters": plan_parameters(&[(
                "BucketName".to_string(),
                "once-planned".to_string(),
            )]),
            "IdempotencyToken": "once-plan-token",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the plan to be created, got {status} with {created}"
    );
    let plan_id = created["PlanId"]
        .as_str()
        .unwrap_or_else(|| panic!("no PlanId in {created}"))
        .to_string();
    plan_settles_to(&router, "one execution", &plan_id, CREATE_SUCCESS).await;

    let execute = |token: &'static str| {
        let request = json!({"PlanId": plan_id.clone(), "IdempotencyToken": token});
        let router = &router;
        async move { call(router, "ExecuteProvisionedProductPlan", &request).await }
    };

    let (status, executed) = execute("once-exec-token").await;
    assert_eq!(
        status, 200,
        "expected the plan to be executed, got {status} with {executed}"
    );

    // The SAME request again: `IdempotencyToken` is `@idempotencyToken`, so it answers
    // the execution it already made rather than carrying the change out twice.
    let (status, again) = execute("once-exec-token").await;
    assert_eq!(
        status, 200,
        "expected the repeated request to be answered, got {status} with {again}"
    );
    assert_eq!(
        again["RecordDetail"]["RecordId"], executed["RecordDetail"]["RecordId"],
        "expected the repeat to replay the execution's own record, got {again}"
    );
    // ...and to answer it as the request it repeats was answered: the provisioning the plan
    // asked for, which the execution held on to.
    assert_record_type_of_state(
        "one execution",
        "the repeated execution request",
        &again["RecordDetail"],
        PROVISION_PRODUCT,
    );

    // Any OTHER execution of that plan is refused on the status the plan is now in, which
    // is the status of its execution.
    plan_settles_to(&router, "one execution", &plan_id, EXECUTE_SUCCESS).await;
    let (status, refused) = execute("once-exec-token-two").await;
    assert_eq!(
        status, 400,
        "expected a second execution to be refused, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        INVALID_PARAMETERS,
        "expected the parameter error for a plan that cannot be executed, got {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("{INVALID_PLAN_STATE_PREFIX}{EXECUTE_SUCCESS}"),
        "expected the refusal to name the state the plan is in, got {refused}"
    );
}

/// A plan whose change set was never computed lists no settled resource changes, so it
/// cannot be executed either — the refusal names the status it is in.
#[tokio::test]
async fn a_plan_that_was_not_created_cannot_be_executed() {
    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    // A product version naming the physical id of a stack that does not exist addresses a
    // template nothing can read, so CloudFormation cannot plan the change at all.
    let product_id = create_product_with_info(
        &router,
        "unplanned-product",
        "CLOUD_FORMATION_TEMPLATE",
        &json!({"ImportFromPhysicalId": "SC-000000000000-absent"}),
        "unplanned",
    )
    .await;
    let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
    let portfolio_id =
        create_portfolio(&router, "unplanned-portfolio", "acme", &[], "unplanned-pf").await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;

    let (status, created) = call(
        &router,
        "CreateProvisionedProductPlan",
        &json!({
            "PlanName": "unplanned-plan",
            "PlanType": PLAN_TYPE,
            "ProductId": product_id,
            "ProvisionedProductName": "unplanned-pp",
            "ProvisioningArtifactId": artifact_id,
            "IdempotencyToken": "unplanned-plan-token",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the plan to be created, got {status} with {created}"
    );
    let plan_id = created["PlanId"]
        .as_str()
        .unwrap_or_else(|| panic!("no PlanId in {created}"))
        .to_string();
    plan_settles_to(&router, "an uncomputed plan", &plan_id, CREATE_FAILED).await;

    let (status, refused) = call(
        &router,
        "ExecuteProvisionedProductPlan",
        &json!({"PlanId": plan_id, "IdempotencyToken": "unplanned-exec-token"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected the execution to be refused, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        INVALID_PARAMETERS,
        "expected the parameter error for a plan that was not created, got {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("{INVALID_PLAN_STATE_PREFIX}{CREATE_FAILED}"),
        "expected the refusal to name the state the plan is in, got {refused}"
    );

    // Nothing was provisioned for it: the provisioned product the plan created is still
    // the one the model documents for a plan nothing has executed.
    let (status, provisioned) = call(
        &router,
        "DescribeProvisionedProduct",
        &json!({"Name": "unplanned-pp"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the planned provisioned product to exist, got {status} with {provisioned}"
    );
    assert_eq!(
        provisioned["ProvisionedProductDetail"].get("LastRecordId"),
        None,
        "expected a refused execution to record nothing, got {provisioned}"
    );
}

/// A plan id that resolves to no stored plan is refused as a missing plan, whatever shape
/// the identifier has.
#[tokio::test]
async fn an_unknown_plan_cannot_be_executed() {
    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    let launch = seed_launch(
        &router,
        "unknown",
        "CLOUD_FORMATION_TEMPLATE",
        &one_bucket_template(),
    )
    .await;

    // Each row is an identifier the modelled `Id` pattern admits that addresses no plan:
    // one of this service's own minted shapes, an identifier of ANOTHER kind of resource,
    // and a bare word.
    let cases = [
        ("a plan id nothing minted", "plan-000000000000".to_string()),
        ("a portfolio id", launch.portfolio_id.clone()),
        ("a product id", launch.product_id.clone()),
        ("a bare word", "nope".to_string()),
    ];
    for (case, plan_id) in cases {
        let (status, refused) = call(
            &router,
            "ExecuteProvisionedProductPlan",
            &json!({"PlanId": plan_id, "IdempotencyToken": "unknown-exec-token"}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the execution to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the not-found error, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("No plan with ID {plan_id} exists."),
            "case {case:?}: expected the sentence a missing plan is refused with, got {refused}"
        );
    }
}

/// How the provisioned product the row's plan names came to be held — if it was held at
/// all — by the time that plan is created: what the execution of the plan then carries out
/// is the one thing the record type discriminates on.
#[derive(Clone, Copy, Debug)]
enum AlreadyHeld {
    /// Nothing holds the name, so the plan registers the provisioned product itself and
    /// executing it provisions the product.
    Nothing,
    /// A `ProvisionProduct` launch provisioned it, so the plan plans a change to it.
    AProvisionedProduct,
    /// An EARLIER plan's execution provisioned it, so this plan plans a change to it too:
    /// the row that proves the type follows what is provisioned NOW rather than how the
    /// provisioned product was first registered.
    AnEarlierPlansExecution,
}

/// One row of the reported-record-type table.
struct RecordTypeCase {
    case: &'static str,
    /// The `ProductType` of the product the row plans a provisioning of.
    product_type: &'static str,
    /// How this account came to hold the provisioned product the plan names, if it holds
    /// it at all when the plan is created.
    already_held: AlreadyHeld,
    /// The `RecordType` the execution's own answer states, and the answer its repeat is
    /// given: the operation the PLAN asked for.
    answered_record_type: &'static str,
    /// The `RecordType` the record KEEPS, which both of its readers report — whatever state
    /// the reader finds it in.
    kept_record_type: &'static str,
}

/// Assert that `detail` — one reader's `RecordDetail` of a plan execution's record —
/// reports it under `record_type`.
///
/// The state the reader found the record in is reported in the failure message, which is
/// what keeps this independent of how fast the host runs.
fn assert_record_type_of_state(case: &str, reader: &str, detail: &Value, record_type: &str) {
    let status = detail["Status"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no record Status in {detail}"));
    assert!(
        matches!(status, CREATED | SUCCEEDED),
        "case {case:?}: {reader} reported the record in status {status:?}, got {detail}"
    );
    assert_eq!(
        detail["RecordType"].as_str(),
        Some(record_type),
        "case {case:?}: expected {reader} to report the record — in status {status} — as \
         {record_type}, got {detail}"
    );
}

/// The `RecordDetail` the record history of `provisioned_product_id` carries for the
/// record `record_id`.
async fn record_history_detail(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
    record_id: &str,
) -> Value {
    let (status, listed) = call(
        router,
        "ListRecordHistory",
        &json!({
            "AccessLevelFilter": {"Key": "Account", "Value": "self"},
            "SearchFilter": {"Key": "provisionedproduct", "Value": provisioned_product_id},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the record history to be listed, got {status} with {listed}"
    );
    listed["RecordDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a RecordDetails list, got {listed}"))
        .iter()
        .find(|detail| detail["RecordId"].as_str() == Some(record_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the history to carry {record_id}, got {listed}")
        })
        .clone()
}

/// Create a plan over `launch` for the provisioned product `provisioned_name`, naming the
/// bucket its template declares `bucket`, and answer `(PlanId, ProvisionProductId)` once
/// the plan has settled at `CREATE_SUCCESS`.
///
/// `token` distinguishes one plan of a row from the next, so a row can plan twice over the
/// same provisioned product.
async fn plan_a_change(
    router: &MultiServiceRouter,
    case: &str,
    launch: &Launch,
    provisioned_name: &str,
    bucket: &str,
    token: &str,
) -> (String, String) {
    let planned = vec![("BucketName".to_string(), bucket.to_string())];
    let (status, created) = call(
        router,
        "CreateProvisionedProductPlan",
        &json!({
            "PlanName": format!("{token}-plan"),
            "PlanType": PLAN_TYPE,
            "ProductId": launch.product_id,
            "ProvisionedProductName": provisioned_name,
            "ProvisioningArtifactId": launch.artifact_id,
            "PathId": launch.path_id,
            "ProvisioningParameters": plan_parameters(&planned),
            "IdempotencyToken": format!("{token}-plan-token"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the plan to be created, got {status} with {created}"
    );
    let plan_id = created["PlanId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no PlanId in {created}"))
        .to_string();
    let provision_product_id = created["ProvisionProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisionProductId in {created}"))
        .to_string();
    plan_settles_to(router, case, &plan_id, CREATE_SUCCESS).await;
    (plan_id, provision_product_id)
}

/// A plan's execution ANSWERS for the operation the plan asked for — the provisioning of a
/// product this account did not hold, or the change to one it did — while the record it opens
/// KEEPS the operation carried out on the provisioned product, which is the change the plan
/// computed. Every READ of that record reports that kept type for that same `RecordId`:
/// `DescribeRecord` and `ListRecordHistory`, in flight and once it has settled alike; a repeat
/// of the execution request is answered what that request was answered.
#[tokio::test]
async fn a_plan_execution_s_record_is_answered_and_read_as_its_own_operation() {
    // The rows differ along what the ANSWERED type keys on — whether this account already
    // holds the provisioned product the plan names, and, where it does, whether a launch or an
    // earlier plan's execution provisioned it — and, so the rule is not read off one product
    // shape, along the product type planned.
    let cases = [
        RecordTypeCase {
            case: "a plan for a provisioned product this account does not hold",
            product_type: "CLOUD_FORMATION_TEMPLATE",
            already_held: AlreadyHeld::Nothing,
            answered_record_type: PROVISION_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
        RecordTypeCase {
            case: "a plan for a provisioned product a launch provisioned",
            product_type: "CLOUD_FORMATION_TEMPLATE",
            already_held: AlreadyHeld::AProvisionedProduct,
            answered_record_type: UPDATE_PROVISIONED_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
        RecordTypeCase {
            case: "a plan for a provisioned product an earlier plan's execution provisioned",
            product_type: "CLOUD_FORMATION_TEMPLATE",
            already_held: AlreadyHeld::AnEarlierPlansExecution,
            answered_record_type: UPDATE_PROVISIONED_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
        RecordTypeCase {
            case: "a Marketplace product's plan for a provisioned product it does not hold",
            product_type: "MARKETPLACE",
            already_held: AlreadyHeld::Nothing,
            answered_record_type: PROVISION_PRODUCT,
            kept_record_type: UPDATE_PROVISIONED_PRODUCT,
        },
    ];

    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    for (row, case) in cases.iter().enumerate() {
        let slug = format!("rectype-{row}");
        let launch = seed_launch(&router, &slug, case.product_type, &one_bucket_template()).await;
        let provisioned_name = format!("{slug}-pp");

        match case.already_held {
            AlreadyHeld::Nothing => {}
            AlreadyHeld::AProvisionedProduct => {
                let already = vec![("BucketName".to_string(), format!("{slug}-before"))];
                let (status, provisioned) = call(
                    &router,
                    "ProvisionProduct",
                    &json!({
                        "ProductId": launch.product_id,
                        "ProvisioningArtifactId": launch.artifact_id,
                        "ProvisionedProductName": provisioned_name,
                        "ProvisioningParameters": provisioning_parameters(&already),
                        "ProvisionToken": format!("{slug}-provision"),
                    }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the product to be provisioned first, got {status} \
                     with {provisioned}",
                    case.case
                );
                provisioned_product_settles_to(&router, case.case, &provisioned_name, AVAILABLE)
                    .await;
            }
            AlreadyHeld::AnEarlierPlansExecution => {
                let (earlier_plan, _) = plan_a_change(
                    &router,
                    case.case,
                    &launch,
                    &provisioned_name,
                    &format!("{slug}-before"),
                    &format!("{slug}-first"),
                )
                .await;
                let (status, executed) = call(
                    &router,
                    "ExecuteProvisionedProductPlan",
                    &json!({
                        "PlanId": earlier_plan,
                        "IdempotencyToken": format!("{slug}-first-exec-token"),
                    }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the earlier plan to be executed, got {status} with \
                     {executed}",
                    case.case
                );
                provisioned_product_settles_to(&router, case.case, &provisioned_name, AVAILABLE)
                    .await;
                // "You can create one plan for each provisioned product", so the plan whose
                // execution provisioned it is deleted before the row plans a change to it.
                let (status, deleted) = call(
                    &router,
                    "DeleteProvisionedProductPlan",
                    &json!({"PlanId": earlier_plan}),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the executed plan to be deleted, got {status} with \
                     {deleted}",
                    case.case
                );
            }
        }

        let (plan_id, provision_product_id) = plan_a_change(
            &router,
            case.case,
            &launch,
            &provisioned_name,
            &format!("{slug}-planned"),
            &slug,
        )
        .await;

        let execution = json!({
            "PlanId": plan_id,
            "IdempotencyToken": format!("{slug}-exec-token"),
        });
        let (status, executed) = call(&router, "ExecuteProvisionedProductPlan", &execution).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the plan to be executed, got {status} with {executed}",
            case.case
        );
        let record_id = executed["RecordDetail"]["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no RecordId in {executed}", case.case))
            .to_string();
        assert_record_type_of_state(
            case.case,
            "the execution's own answer",
            &executed["RecordDetail"],
            case.answered_record_type,
        );

        // The record Service Catalog KEEPS, as its two readers serve it — and the answer a
        // repeat of the execution request is given, which is the answer that request got.
        let (status, described) =
            call(&router, "DescribeRecord", &json!({"Id": record_id})).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the record to be described, got {status} with {described}",
            case.case
        );
        assert_record_type_of_state(
            case.case,
            "DescribeRecord",
            &described["RecordDetail"],
            case.kept_record_type,
        );
        let listed =
            record_history_detail(&router, case.case, &provision_product_id, &record_id).await;
        assert_record_type_of_state(
            case.case,
            "ListRecordHistory",
            &listed,
            case.kept_record_type,
        );
        let (status, again) = call(&router, "ExecuteProvisionedProductPlan", &execution).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the repeated request to be answered, got {status} with {again}",
            case.case
        );
        assert_eq!(
            again["RecordDetail"]["RecordId"].as_str(),
            Some(record_id.as_str()),
            "case {:?}: expected the repeat to replay the execution's own record, got {again}",
            case.case
        );
        assert_record_type_of_state(
            case.case,
            "the repeated execution request",
            &again["RecordDetail"],
            case.answered_record_type,
        );

        // ...and once the change the execution carries out HAS been carried out, both reads
        // of that record still report the one type the record keeps.
        let settled = record_settles_to(&router, case.case, &record_id, SUCCEEDED).await;
        assert_eq!(
            settled["RecordType"].as_str(),
            Some(case.kept_record_type),
            "case {:?}: expected the settled record to report the one type it keeps, got \
             {settled}",
            case.case
        );
        let listed =
            record_history_detail(&router, case.case, &provision_product_id, &record_id).await;
        assert_eq!(
            listed["RecordType"].as_str(),
            Some(case.kept_record_type),
            "case {:?}: expected the history to report the settled record the same way \
             DescribeRecord does, got {listed}",
            case.case
        );
    }
}

/// Create one plan for `provisioned_name`, wait for its change set, execute it and answer
/// the record id the execution opened, the `RecordType` it reported and the provisioned
/// product the plan named. The plan is DELETED afterwards, because "you can create one plan
/// for each provisioned product".
async fn plan_and_execute(
    router: &MultiServiceRouter,
    case: &str,
    slug: &str,
    launch: &Launch,
    provisioned_name: &str,
    round: usize,
) -> (String, String, String) {
    // Each round names a different bucket, so the change the round's plan carries out is a
    // real one rather than the previous round's.
    let planned = vec![("BucketName".to_string(), format!("{slug}-{round}"))];
    let (status, created) = call(
        router,
        "CreateProvisionedProductPlan",
        &json!({
            "PlanName": format!("{slug}-plan-{round}"),
            "PlanType": PLAN_TYPE,
            "ProductId": launch.product_id,
            "ProvisionedProductName": provisioned_name,
            "ProvisioningArtifactId": launch.artifact_id,
            "PathId": launch.path_id,
            "ProvisioningParameters": plan_parameters(&planned),
            "IdempotencyToken": format!("{slug}-plan-token-{round}"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected plan {round} to be created, got {status} with {created}"
    );
    let plan_id = created["PlanId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no PlanId in {created}"))
        .to_string();
    let provision_product_id = created["ProvisionProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisionProductId in {created}"))
        .to_string();
    plan_settles_to(router, case, &plan_id, CREATE_SUCCESS).await;

    let (status, executed) = call(
        router,
        "ExecuteProvisionedProductPlan",
        &json!({
            "PlanId": plan_id,
            "IdempotencyToken": format!("{slug}-exec-token-{round}"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected plan {round} to be executed, got {status} with {executed}"
    );
    let detail = &executed["RecordDetail"];
    let record_id = detail["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RecordId in {executed}"))
        .to_string();
    let record_type = detail["RecordType"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RecordType in {executed}"))
        .to_string();
    // The record this round opened has to settle before the next plan can be created: "to
    // create a plan for an existing provisioned product, the product status must be
    // AVAILABLE or TAINTED".
    record_settles_to(router, case, &record_id, SUCCEEDED).await;
    provisioned_product_settles_to(router, case, provisioned_name, AVAILABLE).await;
    let (status, deleted) = call(
        router,
        "DeleteProvisionedProductPlan",
        &json!({"PlanId": plan_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected plan {round} to be deleted, got {status} with {deleted}"
    );
    (record_id, record_type, provision_product_id)
}

/// The change a plan's execution applies and the change a LATER plan's execution applies to
/// the same provisioned product are two operations, so they are two records: each keeps its
/// own `RecordId` and the operation carried out on the provisioned product, and the
/// provisioned product's history carries both — which is what lets a caller find each
/// execution's record beside the other.
#[tokio::test]
async fn a_product_s_history_keeps_the_plan_s_change_beside_a_later_plan_s_change() {
    let case = "a product provisioned through one plan and changed through a second";
    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    let slug = "exec-rounds";
    let launch = seed_launch(
        &router,
        slug,
        "CLOUD_FORMATION_TEMPLATE",
        &one_bucket_template(),
    )
    .await;
    let provisioned_name = format!("{slug}-pp");

    // The first plan is created for a name this account does not hold, so its creation
    // registers that provisioned product and executing it ANSWERS the provisioning the plan
    // asked for; the second is created for the provisioned product the first execution left
    // behind, so executing it answers the change. The record each one opens keeps the change
    // it applies, which is what the history below reports.
    let mut opened: Vec<String> = Vec::new();
    let mut provisioned_product_id = String::new();
    for (round, answered) in [PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT]
        .into_iter()
        .enumerate()
    {
        let (record_id, record_type, provision_product_id) =
            plan_and_execute(&router, case, slug, &launch, &provisioned_name, round).await;
        assert_eq!(
            record_type, answered,
            "case {case:?}: expected round {round}'s execution to answer the operation the \
             plan asked for, got {record_type:?}"
        );
        provisioned_product_id = provision_product_id;
        opened.push(record_id);
    }

    // Every record the two executions opened is in the provisioned product's history, under
    // its own id and the type the record keeps.
    let history: Vec<(String, String)> = {
        let (status, listed) = call(
            &router,
            "ListRecordHistory",
            &json!({
                "SearchFilter": {"Key": "provisionedproduct", "Value": provisioned_product_id},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the record history to be listed, got {status} with {listed}"
        );
        listed["RecordDetails"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a RecordDetails list, got {listed}"))
            .iter()
            .map(|detail| {
                (
                    detail["RecordId"].as_str().unwrap_or_default().to_string(),
                    detail["RecordType"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    };
    for record_id in &opened {
        assert!(
            history.contains(&(record_id.clone(), UPDATE_PROVISIONED_PRODUCT.to_string())),
            "case {case:?}: expected the history to carry {record_id} as a \
             {UPDATE_PROVISIONED_PRODUCT} record, got {history:?}"
        );
    }
    // A caller that keeps only the plan executions — as one reconciling what each plan
    // changed does — finds both records, one per execution.
    let changes: Vec<&String> = history
        .iter()
        .filter(|(_, record_type)| record_type == UPDATE_PROVISIONED_PRODUCT)
        .map(|(record_id, _)| record_id)
        .collect();
    let mut expected: Vec<&String> = opened.iter().collect();
    expected.sort();
    let mut answered = changes.clone();
    answered.sort();
    assert_eq!(
        answered, expected,
        "case {case:?}: expected the two records the executions opened, got {history:?}"
    );
}
