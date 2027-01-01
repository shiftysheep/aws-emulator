// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue DataBrew estate a CloudFormation template declares is DEPLOYED: the dataset, the
//! recipe, the ruleset, the project and the profile job are created in DataBrew itself, read back
//! through that service's own reads for the names the stack publishes, and taken away there when
//! the stack is deleted — and a declaration DataBrew refuses fails the RESOURCE, which rolls the
//! stack back.
//!
//! The rule under test: **a CloudFormation resource type's handler calls the owning service's
//! own control-plane API, so a resource the stack reports created exists in that service and is
//! answered for by its own reads, while whatever that service answers short of success fails the
//! resource with the handler's quoted answer and rolls the stack back.** For these six types the
//! handle is the `Name` the declaration states — every DataBrew resource is stored under its
//! name and every call of that service addresses one by it — so `Ref` resolves to that name and
//! the stack's own deletion addresses the resource by it.
//!
//! Two refusals are exercised, one of each class a DataBrew declaration can earn:
//!
//! * a SCHEMA-independent one, which the type's schema admits but the owning operation does not:
//!   `AWS::DataBrew::Job` does not require `OutputLocation` (the property serves recipe jobs
//!   too), so a template omitting it passes template validation and `CreateProfileJob`, whose
//!   `OutputLocation` is `@required`, refuses it;
//! * a STATE-dependent one: creating a project opens an interactive session over its dataset, so
//!   DataBrew fetches that dataset's Amazon S3 object at `CreateProject` time and a key holding
//!   no object makes the fetch fail.
//!
//! Four crates have to agree for the rule to hold (CloudFormation submits the template, computes
//! the identifiers and makes the calls; DataBrew serves them and holds the resources; Amazon S3
//! holds the dataset's object and the job's output location; IAM holds the role the resources are
//! acted upon as), so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! Nothing here asserts on elapsed time: a stack transition becomes due a moment after the call
//! that starts it, and the due instant is pulled into the past instead
//! ([`crate::cloudformation_stack_clock::settle_the_stacks`]) so what is asserted is the
//! emulator's own settling rather than the wall clock.
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_stack_clock::settle_the_stacks;
use crate::query_wire::{authorization, blocks_of, elements, opt_element, outputs_of, query};

/// The Region every stack below deploys in.
const REGION: &str = "us-east-1";

/// AWS Glue DataBrew's signing name, which is also its ARN namespace and endpoint prefix (that
/// model's own `sigv4Name`, `awsService.arnNamespace` and `endpointPrefix`).
const DATABREW: &str = "databrew";

/// CloudFormation's own awsQuery API version.
const CFN_VERSION: &str = "2010-05-15";

/// How many settling rounds a deployment is given to reach a terminal status. A failed update
/// owes its own conclusion and then the rollback that conclusion makes due, so more than one
/// round is needed; the bound is only a safety net so a wait that can never be satisfied still
/// ends.
const SETTLING_ROUNDS: usize = 24;

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The logical ids the templates below declare, and the outputs they publish the identifiers
/// through.
const BUCKET_ID: &str = "Bucket";
const ROLE_ID: &str = "Role";
const DATASET_ID: &str = "Dataset";
const RECIPE_ID: &str = "Recipe";
const PROJECT_ID: &str = "Project";
const JOB_ID: &str = "Job";

/// The key the dataset of every stack below is defined over.
const DATASET_KEY: &str = "drops/turbines.csv";

/// The prefix the profile job writes its output under.
const OUTPUT_PREFIX: &str = "profiles/";

/// The stack-level tag every deployment propagates to the resources it creates.
const STACK_TAG_KEY: &str = "estate";
const STACK_TAG_VALUE: &str = "wind";

/// The three tags CloudFormation records on every resource it provisions.
const STACK_NAME_TAG: &str = "aws:cloudformation:stack-name";
const STACK_ID_TAG: &str = "aws:cloudformation:stack-id";
const LOGICAL_ID_TAG: &str = "aws:cloudformation:logical-id";

/// The emulator with the four services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callbacks CloudFormation makes sign their requests either way (the
/// credential scope is what routes them).
fn build_router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_databrew_awsgluedatabrew::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "cloudformation", REGION, CFN_VERSION, action, members).await
}

/// Call one AWS Glue DataBrew operation over its restJson1 wire, on the method and URI its own
/// `@http` binding declares.
async fn databrew(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| serde_json::to_vec(body).expect("the request body serializes"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{DATABREW}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(DATABREW, REGION))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One path-style request to the emulator's own Amazon S3 front door.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3", REGION))
        .body(Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Every DataBrew job name the account holds, out of that service's own `ListJobs` — ALL pages,
/// so an assertion over the account's jobs is not bounded by a page size.
async fn listed_jobs(router: &MultiServiceRouter) -> Vec<String> {
    listed_names(router, "/jobs", "Jobs").await
}

/// Every DataBrew project name the account holds, out of that service's own `ListProjects`.
async fn listed_projects(router: &MultiServiceRouter) -> Vec<String> {
    listed_names(router, "/projects", "Projects").await
}

/// The `Name` of every entry of one paginated DataBrew listing, across every page.
async fn listed_names(router: &MultiServiceRouter, collection: &str, member: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let uri = match &token {
            Some(token) => format!("{collection}?nextToken={token}"),
            None => collection.to_string(),
        };
        let (status, answered) = databrew(router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "the listing at {collection} must answer 200, got {status} with {answered}"
        );
        for entry in answered[member].as_array().into_iter().flatten() {
            names.push(entry["Name"].as_str().unwrap_or_default().to_string());
        }
        let next = answered["NextToken"].as_str().unwrap_or_default().to_string();
        token = (!next.is_empty()).then_some(next);
        if token.is_none() {
            names.sort();
            return names;
        }
    }
}

/// The tags one DataBrew read reports, as the key-to-value map a client reads.
fn reported_tags(read: &Value) -> BTreeMap<String, String> {
    read["Tags"]
        .as_object()
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The trust policy a DataBrew data access role carries: the service principal DataBrew assumes
/// the role as.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "databrew.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
}

/// The resources every stack below starts from: the bucket the dataset's object and the job's
/// output live in, the role the resources are acted upon as, the dataset over that bucket's key
/// and — where `with_recipe` — the recipe a project develops.
fn base_resources(names: &Names, with_recipe: bool) -> serde_json::Map<String, Value> {
    let mut resources = serde_json::Map::new();
    resources.insert(
        BUCKET_ID.to_string(),
        json!({
            "Type": "AWS::S3::Bucket",
            "Properties": { "BucketName": names.bucket },
        }),
    );
    resources.insert(
        ROLE_ID.to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "RoleName": names.role,
                "AssumeRolePolicyDocument": trust_policy(),
            },
        }),
    );
    resources.insert(
        DATASET_ID.to_string(),
        json!({
            "Type": "AWS::DataBrew::Dataset",
            "Properties": {
                "Name": names.dataset,
                "Format": "CSV",
                "Input": {
                    "S3InputDefinition": {
                        "Bucket": { "Ref": BUCKET_ID },
                        "Key": DATASET_KEY,
                    },
                },
            },
        }),
    );
    if with_recipe {
        resources.insert(
            RECIPE_ID.to_string(),
            json!({
                "Type": "AWS::DataBrew::Recipe",
                "Properties": {
                    "Name": names.recipe,
                    "Steps": [{
                        "Action": {
                            "Operation": "LOWER_CASE",
                            "Parameters": { "sourceColumn": "turbine" },
                        },
                    }],
                },
            }),
        );
    }
    resources
}

/// The names one deployment's resources carry, so two stacks of one suite run never collide.
struct Names {
    bucket: String,
    role: String,
    dataset: String,
    recipe: String,
    project: String,
    job: String,
}

impl Names {
    fn for_stack(stack: &str) -> Self {
        Self {
            bucket: format!("{stack}-bucket"),
            role: format!("{stack}-role"),
            dataset: format!("{stack}-dataset"),
            recipe: format!("{stack}-recipe"),
            project: format!("{stack}-project"),
            job: format!("{stack}-job"),
        }
    }

    /// The ARN IAM builds around the role name the template states, which is what
    /// `Fn::GetAtt Role.Arn` resolves to and what a refusal naming the role quotes.
    fn role_arn(&self) -> String {
        format!("arn:aws:iam::{ACCOUNT}:role/{}", self.role)
    }
}

/// A template over `resources`, publishing `outputs`.
fn template(resources: serde_json::Map<String, Value>, outputs: Value) -> String {
    json!({
        "Description": "an AWS Glue DataBrew estate over one bucket",
        "Resources": Value::Object(resources),
        "Outputs": outputs,
    })
    .to_string()
}

/// Deploy `body` as `stack_name` and answer the terminal `DescribeStacks` XML.
async fn create_stack(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack_name: &str,
    body: &str,
) -> String {
    let (status, answered) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", body),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            // The templates NAME the role they declare, which is the capability a stack
            // declaring a named IAM resource is refused without.
            ("Capabilities.member.2", "CAPABILITY_NAMED_IAM"),
            ("Tags.member.1.Key", STACK_TAG_KEY),
            ("Tags.member.1.Value", STACK_TAG_VALUE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} with {answered}"
    );
    settled(router, engine, case, stack_name).await
}

/// Update `stack_name` to `body` and answer the terminal `DescribeStacks` XML.
async fn update_stack(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack_name: &str,
    body: &str,
) -> String {
    let (status, answered) = cloudformation(
        router,
        "UpdateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", body),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("Capabilities.member.2", "CAPABILITY_NAMED_IAM"),
            ("Tags.member.1.Key", STACK_TAG_KEY),
            ("Tags.member.1.Value", STACK_TAG_VALUE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack must answer 200, got {status} with {answered}"
    );
    settled(router, engine, case, stack_name).await
}

/// The stack's `DescribeStacks` XML once it has reached a terminal status — reached on its own
/// clock, pulled into the past rather than waited for.
async fn settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack_name: &str,
) -> String {
    for _ in 0..SETTLING_ROUNDS {
        settle_the_stacks(router, engine, case).await;
        let (_, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if reported.ends_with("_COMPLETE") || reported.ends_with("_FAILED") {
            return described;
        }
    }
    panic!("case {case:?}: the stack never reached a terminal status");
}

/// The status a settled `DescribeStacks` answer reports.
fn stack_status(described: &str) -> String {
    opt_element(described, "StackStatus").unwrap_or_default()
}

/// One `*_FAILED` event row of a stack: the logical id it is about, the status it reports and
/// the reason it carries.
type FailedRow = (String, String, String);

/// Every `*_FAILED` event row of a stack.
async fn failed_rows(router: &MultiServiceRouter, stack_name: &str) -> Vec<FailedRow> {
    let (status, events) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "DescribeStackEvents({stack_name}) must answer 200, got {status} with {events}"
    );
    blocks_of(&events, "member")
        .into_iter()
        .filter_map(|row| {
            let logical_id = elements(row, "LogicalResourceId").into_iter().next()?;
            let status = elements(row, "ResourceStatus").into_iter().next()?;
            if !status.ends_with("_FAILED") {
                return None;
            }
            let reason = elements(row, "ResourceStatusReason")
                .into_iter()
                .next()
                .unwrap_or_default();
            Some((logical_id, status, reason))
        })
        .collect()
}

/// The reason reported for one logical id's failure, or `None` where the stack recorded no
/// `*_FAILED` row for it at all.
async fn failure_reason(
    router: &MultiServiceRouter,
    stack_name: &str,
    logical_id: &str,
) -> Option<String> {
    failed_rows(router, stack_name)
        .await
        .into_iter()
        .find(|(id, _, reason)| id == logical_id && !reason.is_empty())
        .map(|(_, _, reason)| reason)
}

/// Hold a reason to the handler envelope CloudFormation quotes a provider's refusal in: the
/// opener, the owning service's own sentence, the diagnostic its SDK appends and the class the
/// refusal falls in. The request id, the attempt count and the request token are this run's own
/// and are not part of the requirement, so only the fixed text around them is asserted.
fn assert_handler_reason(case: &str, reason: &str, sentence: &str) {
    let opener = format!("Resource handler returned message: \"{sentence} (Service: DataBrew, Status Code: 400, Request ID: ");
    assert!(
        reason.starts_with(&opener),
        "case {case:?}: expected the reason to open with {opener:?}, got {reason:?}"
    );
    assert!(
        reason.contains(") (SDK Attempt Count: "),
        "case {case:?}: expected the SDK's attempt count in the reason, got {reason:?}"
    );
    assert!(
        reason.contains("(RequestToken: "),
        "case {case:?}: expected the resource request's token in the reason, got {reason:?}"
    );
    assert!(
        reason.ends_with("HandlerErrorCode: InvalidRequest)"),
        "case {case:?}: expected the invalid-request class, got {reason:?}"
    );
}

/// RULE: every DataBrew resource a stack declares is created in DataBrew itself, so the names the
/// stack publishes are answered for by that service's own listings and reads — with the tags
/// CloudFormation propagates — a changed declaration is applied to the resource that exists
/// rather than replacing it, and deleting the stack takes the resources away there.
#[tokio::test]
async fn a_declared_databrew_estate_is_created_in_databrew() {
    let case = "the deployed estate";
    let stack = "brewestate";
    let names = Names::for_stack(stack);
    let (router, engine) = build_router();

    // The base stack: the bucket, the role, the dataset over that bucket's key and the recipe.
    let base = template(
        base_resources(&names, true),
        json!({
            "BucketRef": { "Value": { "Ref": BUCKET_ID } },
            "RoleArn": { "Value": { "Fn::GetAtt": [ROLE_ID, "Arn"] } },
            "DatasetRef": { "Value": { "Ref": DATASET_ID } },
        }),
    );
    let described = create_stack(&router, &engine, case, stack, &base).await;
    assert_eq!(
        stack_status(&described),
        "CREATE_COMPLETE",
        "case {case:?}: expected the base stack to be created, got {described} with failures {:?}",
        failed_rows(&router, stack).await
    );
    let outputs = outputs_of(&described);
    assert_eq!(
        outputs.get("BucketRef").map(String::as_str),
        Some(names.bucket.as_str()),
        "case {case:?}: expected the bucket's Ref to be its name, got {outputs:?}"
    );
    assert_eq!(
        outputs.get("RoleArn").map(String::as_str),
        Some(names.role_arn().as_str()),
        "case {case:?}: expected the role's ARN attribute, got {outputs:?}"
    );

    // The dataset the stack created is DataBrew's own, with the templated input and the tags
    // CloudFormation propagated.
    let (status, dataset) =
        databrew(&router, "GET", &format!("/datasets/{}", names.dataset), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeDataset to answer 200, got {status} with {dataset}"
    );
    assert_eq!(
        dataset["Input"]["S3InputDefinition"]["Bucket"]
            .as_str()
            .unwrap_or_default(),
        names.bucket,
        "case {case:?}: expected the templated bucket, got {dataset}"
    );
    assert_eq!(
        dataset["Input"]["S3InputDefinition"]["Key"]
            .as_str()
            .unwrap_or_default(),
        DATASET_KEY,
        "case {case:?}: expected the templated key, got {dataset}"
    );
    let tags = reported_tags(&dataset);
    assert_eq!(
        tags.get(STACK_TAG_KEY).map(String::as_str),
        Some(STACK_TAG_VALUE),
        "case {case:?}: expected the stack-level tag on the dataset, got {tags:?}"
    );
    assert_eq!(
        tags.get(STACK_NAME_TAG).map(String::as_str),
        Some(stack),
        "case {case:?}: expected the stack-name tag on the dataset, got {tags:?}"
    );
    assert_eq!(
        tags.get(LOGICAL_ID_TAG).map(String::as_str),
        Some(DATASET_ID),
        "case {case:?}: expected the logical-id tag on the dataset, got {tags:?}"
    );
    assert!(
        tags.contains_key(STACK_ID_TAG),
        "case {case:?}: expected the stack-id tag on the dataset, got {tags:?}"
    );

    // The object the dataset is defined over, staged before the project opens a session on it.
    let (status, answered) = s3(
        &router,
        "PUT",
        &format!("/{}/{DATASET_KEY}", names.bucket),
        b"turbine,output\nt-1,42\n",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutObject must store the dataset's object, got {status} with {answered}"
    );

    // The update adds the profile job and the project.
    let mut resources = base_resources(&names, true);
    resources.insert(JOB_ID.to_string(), profile_job(&names, 30));
    resources.insert(PROJECT_ID.to_string(), project(&names));
    let deployed = template(
        resources,
        json!({
            "BucketRef": { "Value": { "Ref": BUCKET_ID } },
            "RoleArn": { "Value": { "Fn::GetAtt": [ROLE_ID, "Arn"] } },
            "JobRef": { "Value": { "Ref": JOB_ID } },
            "ProjectRef": { "Value": { "Ref": PROJECT_ID } },
        }),
    );
    let described = update_stack(&router, &engine, case, stack, &deployed).await;
    assert_eq!(
        stack_status(&described),
        "UPDATE_COMPLETE",
        "case {case:?}: expected the update to complete, got {described} with failures {:?}",
        failed_rows(&router, stack).await
    );
    let outputs = outputs_of(&described);
    assert_eq!(
        outputs.get("JobRef").map(String::as_str),
        Some(names.job.as_str()),
        "case {case:?}: expected the job's Ref to be its name, got {outputs:?}"
    );
    assert_eq!(
        outputs.get("ProjectRef").map(String::as_str),
        Some(names.project.as_str()),
        "case {case:?}: expected the project's Ref to be its name, got {outputs:?}"
    );

    // The job and the project the stack reported created are DataBrew's own.
    assert_eq!(
        listed_jobs(&router).await,
        vec![names.job.clone()],
        "case {case:?}: expected ListJobs to report the stack's job"
    );
    assert_eq!(
        listed_projects(&router).await,
        vec![names.project.clone()],
        "case {case:?}: expected ListProjects to report the stack's project"
    );
    let (status, job) = databrew(&router, "GET", &format!("/jobs/{}", names.job), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeJob to answer 200, got {status} with {job}"
    );
    // (the member, what the declaration asked for)
    let templated: &[(&str, Value)] = &[
        ("Type", json!("PROFILE")),
        ("DatasetName", json!(names.dataset)),
        ("RoleArn", json!(names.role_arn())),
        ("EncryptionMode", json!("SSE-S3")),
        ("LogSubscription", json!("DISABLE")),
        ("MaxCapacity", json!(2)),
        ("MaxRetries", json!(0)),
        ("Timeout", json!(30)),
        ("JobSample", json!({ "Mode": "CUSTOM_ROWS", "Size": 3 })),
    ];
    for (member, expected) in templated {
        assert_eq!(
            &job[*member], expected,
            "case {case:?}: expected the templated {member} to read back as {expected}, got {job}"
        );
    }
    assert_eq!(
        job["Outputs"][0]["Location"]["Bucket"]
            .as_str()
            .unwrap_or_default(),
        names.bucket,
        "case {case:?}: expected the job's output in the stack's bucket, got {job}"
    );
    assert_eq!(
        job["Outputs"][0]["Location"]["Key"]
            .as_str()
            .unwrap_or_default(),
        OUTPUT_PREFIX,
        "case {case:?}: expected the templated output prefix, got {job}"
    );
    let job_tags = reported_tags(&job);
    assert_eq!(
        job_tags.get(STACK_TAG_KEY).map(String::as_str),
        Some(STACK_TAG_VALUE),
        "case {case:?}: expected the stack-level tag on the job, got {job_tags:?}"
    );
    let created_date = job["CreateDate"].clone();
    assert!(
        !created_date.is_null(),
        "case {case:?}: expected the job to report a CreateDate, got {job}"
    );

    let (status, described_project) =
        databrew(&router, "GET", &format!("/projects/{}", names.project), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeProject to answer 200, got {status} with \
         {described_project}"
    );
    for (member, expected) in [
        ("DatasetName", names.dataset.as_str()),
        ("RecipeName", names.recipe.as_str()),
    ] {
        assert_eq!(
            described_project[member].as_str().unwrap_or_default(),
            expected,
            "case {case:?}: expected the project to bind {member} to {expected:?}, got \
             {described_project}"
        );
    }
    assert_eq!(
        described_project["RoleArn"].as_str().unwrap_or_default(),
        names.role_arn(),
        "case {case:?}: expected the project to bind the templated role, got {described_project}"
    );

    // A changed declaration is applied to the job that EXISTS: its timeout changes and the
    // `CreateDate` DataBrew recorded when it was created is kept.
    let mut resources = base_resources(&names, true);
    resources.insert(JOB_ID.to_string(), profile_job(&names, 60));
    resources.insert(PROJECT_ID.to_string(), project(&names));
    let retimed = template(
        resources,
        json!({ "JobRef": { "Value": { "Ref": JOB_ID } } }),
    );
    let described = update_stack(&router, &engine, case, stack, &retimed).await;
    assert_eq!(
        stack_status(&described),
        "UPDATE_COMPLETE",
        "case {case:?}: expected the retiming update to complete, got {described} with failures \
         {:?}",
        failed_rows(&router, stack).await
    );
    let (status, job) = databrew(&router, "GET", &format!("/jobs/{}", names.job), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeJob to answer 200 after the update, got {status} with \
         {job}"
    );
    assert_eq!(
        job["Timeout"],
        json!(60),
        "case {case:?}: expected the changed timeout, got {job}"
    );
    assert_eq!(
        job["CreateDate"], created_date,
        "case {case:?}: expected the job to keep the CreateDate of its creation, got {job}"
    );

    // Deleting the stack takes every one of them away in DataBrew. The object the case staged is
    // removed first, since Amazon S3 refuses to delete a bucket that still holds one.
    let (status, answered) = s3(
        &router,
        "DELETE",
        &format!("/{}/{DATASET_KEY}", names.bucket),
        b"",
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: the staged object must be removable, got {status} with {answered}"
    );
    let (status, answered) = cloudformation(&router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack must answer 200, got {status} with {answered}"
    );
    for _ in 0..SETTLING_ROUNDS {
        settle_the_stacks(&router, &engine, case).await;
    }
    assert!(
        listed_jobs(&router).await.is_empty(),
        "case {case:?}: expected the stack's deletion to take the job away in DataBrew, \
         ListJobs still reports {:?}",
        listed_jobs(&router).await
    );
    assert!(
        listed_projects(&router).await.is_empty(),
        "case {case:?}: expected the stack's deletion to take the project away in DataBrew, \
         ListProjects still reports {:?}",
        listed_projects(&router).await
    );
    let (status, answered) =
        databrew(&router, "GET", &format!("/datasets/{}", names.dataset), None).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the deleted dataset to resolve to nothing, got {status} with \
         {answered}"
    );
}

/// Every DataBrew dataset name the account holds, out of that service's own `ListDatasets`.
async fn listed_datasets(router: &MultiServiceRouter) -> Vec<String> {
    listed_names(router, "/datasets", "Datasets").await
}

/// Every DataBrew ruleset name the account holds, out of that service's own `ListRulesets`.
async fn listed_rulesets(router: &MultiServiceRouter) -> Vec<String> {
    listed_names(router, "/rulesets", "Rulesets").await
}

/// RULE: a collection one of these types states as a LIST of entries naming a map key in one
/// member and carrying its value in another reaches the owning create as the MAP that member is
/// — so the resource DataBrew holds carries the substitution values and the path parameters the
/// declaration asked for, and a declaration already stating the map itself reaches it the same
/// way.
///
/// The rows differ along what the rule generalises over: which member the collection is (a
/// rule's substitution values, whose map values are text, and a dataset's path parameters, whose
/// map values are structures), and which of the two spellings the declaration uses.
#[tokio::test]
async fn a_declared_entry_list_reaches_databrew_as_the_map_it_is() {
    let case = "the deployed rulesets";
    let stack = "brewrules";
    let names = Names::for_stack(stack);
    let (router, engine) = build_router();

    // (the logical id, the output, the rule's name, the check expression, the substitution
    //  values as the declaration states them, the map the owning API is to hold)
    let rows: &[(&str, &str, &str, &str, Value, Value)] = &[
        (
            "EntryRuleset",
            "EntryRulesetRef",
            "few duplicates",
            "AGG(DUPLICATE_ROWS_COUNT) < :val",
            json!([{ "ValueReference": ":val", "Value": "100" }]),
            json!({ ":val": "100" }),
        ),
        (
            "MapRuleset",
            "MapRulesetRef",
            "short enough",
            "AGG(MAX_LENGTH) < :max",
            json!({ ":max": "64" }),
            json!({ ":max": "64" }),
        ),
    ];

    // The dataset states its path parameters as the entry list the type publishes, and every
    // ruleset targets that dataset by the ARN DataBrew holds it under.
    let mut resources = serde_json::Map::new();
    resources.insert(
        BUCKET_ID.to_string(),
        json!({
            "Type": "AWS::S3::Bucket",
            "Properties": { "BucketName": names.bucket },
        }),
    );
    resources.insert(
        DATASET_ID.to_string(),
        json!({
            "Type": "AWS::DataBrew::Dataset",
            "Properties": {
                "Name": names.dataset,
                "Format": "CSV",
                "Input": {
                    "S3InputDefinition": {
                        "Bucket": { "Ref": BUCKET_ID },
                        "Key": "drops/{day}/turbines.csv",
                    },
                },
                "PathOptions": {
                    "FilesLimit": { "MaxFiles": "3" },
                    "Parameters": [{
                        "PathParameterName": "day",
                        "DatasetParameter": {
                            "Name": "day",
                            "Type": "String",
                            "CreateColumn": "true",
                        },
                    }],
                },
            },
        }),
    );
    let target_arn = format!(
        "arn:aws:databrew:{REGION}:{ACCOUNT}:dataset/{}",
        names.dataset
    );
    // The target names the dataset the stack declares, which is what orders the ruleset after
    // it: a ruleset is created over a dataset DataBrew already holds.
    let declared_target = json!({
        "Fn::Sub": format!(
            "arn:aws:databrew:${{AWS::Region}}:${{AWS::AccountId}}:dataset/${{{DATASET_ID}}}"
        ),
    });
    let mut outputs = serde_json::Map::new();
    outputs.insert(
        "DatasetRef".to_string(),
        json!({ "Value": { "Ref": DATASET_ID } }),
    );
    for (logical_id, output, rule, expression, declared, _) in rows {
        resources.insert(
            (*logical_id).to_string(),
            json!({
                "Type": "AWS::DataBrew::Ruleset",
                "Properties": {
                    "Name": format!("{stack}-{}", logical_id.to_lowercase()),
                    "TargetArn": declared_target,
                    "Rules": [{
                        "Name": rule,
                        "CheckExpression": expression,
                        "SubstitutionMap": declared,
                    }],
                },
            }),
        );
        outputs.insert(
            (*output).to_string(),
            json!({ "Value": { "Ref": logical_id } }),
        );
    }

    let deployed = template(resources, Value::Object(outputs));
    let described = create_stack(&router, &engine, case, stack, &deployed).await;
    assert_eq!(
        stack_status(&described),
        "CREATE_COMPLETE",
        "case {case:?}: expected the stack to be created, got {described} with failures {:?}",
        failed_rows(&router, stack).await
    );
    let outputs = outputs_of(&described);

    // The dataset the stack created holds its path parameters as the MAP that member is, with
    // the parameter's own definition under the name the entry gave it.
    assert_eq!(
        listed_datasets(&router).await,
        vec![names.dataset.clone()],
        "case {case:?}: expected ListDatasets to report the stack's dataset"
    );
    let (status, dataset) =
        databrew(&router, "GET", &format!("/datasets/{}", names.dataset), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeDataset to answer 200, got {status} with {dataset}"
    );
    assert_eq!(
        dataset["PathOptions"]["Parameters"],
        json!({ "day": { "Name": "day", "Type": "String", "CreateColumn": true } }),
        "case {case:?}: expected the declared path parameter as the map that member is, got \
         {dataset}"
    );
    assert_eq!(
        dataset["PathOptions"]["FilesLimit"]["MaxFiles"],
        json!(3),
        "case {case:?}: expected the declared files limit, got {dataset}"
    );

    // ...and every ruleset holds the substitution values of its rule as that map, whichever of
    // the two spellings the declaration used.
    let mut expected_names: Vec<String> = Vec::new();
    for (logical_id, output, rule, expression, _, expected) in rows {
        let ruleset = format!("{stack}-{}", logical_id.to_lowercase());
        expected_names.push(ruleset.clone());
        assert_eq!(
            outputs.get(*output).map(String::as_str),
            Some(ruleset.as_str()),
            "case {case:?}/{logical_id}: expected the ruleset's Ref to be its name, got \
             {outputs:?}"
        );
        let (status, held) = databrew(&router, "GET", &format!("/rulesets/{ruleset}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}/{logical_id}: expected DescribeRuleset to answer 200, got {status} \
             with {held}"
        );
        assert_eq!(
            held["TargetArn"].as_str().unwrap_or_default(),
            target_arn,
            "case {case:?}/{logical_id}: expected the templated target, got {held}"
        );
        assert_eq!(
            held["Rules"][0]["Name"].as_str().unwrap_or_default(),
            *rule,
            "case {case:?}/{logical_id}: expected the declared rule, got {held}"
        );
        assert_eq!(
            held["Rules"][0]["CheckExpression"].as_str().unwrap_or_default(),
            *expression,
            "case {case:?}/{logical_id}: expected the declared check expression, got {held}"
        );
        assert_eq!(
            held["Rules"][0]["SubstitutionMap"], *expected,
            "case {case:?}/{logical_id}: expected the substitution values as the map that member \
             is, got {held}"
        );
        let tags = reported_tags(&held);
        assert_eq!(
            tags.get(STACK_TAG_KEY).map(String::as_str),
            Some(STACK_TAG_VALUE),
            "case {case:?}/{logical_id}: expected the stack-level tag on the ruleset, got {tags:?}"
        );
    }
    expected_names.sort();
    assert_eq!(
        listed_rulesets(&router).await,
        expected_names,
        "case {case:?}: expected ListRulesets to report every ruleset the stack created"
    );

    // Deleting the stack takes them away in DataBrew.
    let (status, answered) = cloudformation(&router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack must answer 200, got {status} with {answered}"
    );
    for _ in 0..SETTLING_ROUNDS {
        settle_the_stacks(&router, &engine, case).await;
    }
    assert!(
        listed_rulesets(&router).await.is_empty(),
        "case {case:?}: expected the stack's deletion to take the rulesets away in DataBrew, \
         ListRulesets still reports {:?}",
        listed_rulesets(&router).await
    );
    assert!(
        listed_datasets(&router).await.is_empty(),
        "case {case:?}: expected the stack's deletion to take the dataset away in DataBrew, \
         ListDatasets still reports {:?}",
        listed_datasets(&router).await
    );
}

/// The `AWS::DataBrew::Job` declaration one row deploys: a PROFILE job over the stack's dataset,
/// writing under the templated output prefix, with the timeout the row states.
fn profile_job(names: &Names, timeout: u32) -> Value {
    json!({
        "Type": "AWS::DataBrew::Job",
        "Properties": {
            "Name": names.job,
            "Type": "PROFILE",
            "DatasetName": { "Ref": DATASET_ID },
            "RoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
            "OutputLocation": { "Bucket": { "Ref": BUCKET_ID }, "Key": OUTPUT_PREFIX },
            "JobSample": { "Mode": "CUSTOM_ROWS", "Size": 3 },
            "EncryptionMode": "SSE-S3",
            "LogSubscription": "DISABLE",
            "MaxCapacity": 2,
            "MaxRetries": 0,
            "Timeout": timeout,
        },
    })
}

/// The `AWS::DataBrew::Project` declaration, binding the stack's dataset, recipe and role.
fn project(names: &Names) -> Value {
    json!({
        "Type": "AWS::DataBrew::Project",
        "Properties": {
            "Name": names.project,
            "DatasetName": { "Ref": DATASET_ID },
            "RecipeName": { "Ref": RECIPE_ID },
            "RoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
        },
    })
}

/// RULE: a declaration the owning operation refuses fails the RESOURCE — the stack rolls back
/// with the handler's quoted answer under the invalid-request class, and nothing is created.
///
/// The declaration here is one the TYPE's schema admits: `OutputLocation` is not a required
/// property of `AWS::DataBrew::Job` (it serves recipe jobs too), so the template passes
/// validation with no early-validation row and the refusal is `CreateProfileJob`'s own, whose
/// `OutputLocation` is `@required`.
#[tokio::test]
async fn a_profile_job_with_no_output_location_fails_the_resource() {
    let case = "a profile job with no output location";
    let stack = "brewnoout";
    let names = Names::for_stack(stack);
    let (router, engine) = build_router();

    let base = template(
        base_resources(&names, false),
        json!({ "BucketRef": { "Value": { "Ref": BUCKET_ID } } }),
    );
    let described = create_stack(&router, &engine, case, stack, &base).await;
    assert_eq!(
        stack_status(&described),
        "CREATE_COMPLETE",
        "case {case:?}: expected the base stack to be created, got {described} with failures {:?}",
        failed_rows(&router, stack).await
    );
    let (status, answered) = s3(
        &router,
        "PUT",
        &format!("/{}/{DATASET_KEY}", names.bucket),
        b"turbine,output\nt-1,42\n",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutObject must store the dataset's object, got {status} with {answered}"
    );

    let mut resources = base_resources(&names, false);
    resources.insert(
        JOB_ID.to_string(),
        json!({
            "Type": "AWS::DataBrew::Job",
            "Properties": {
                "Name": names.job,
                "Type": "PROFILE",
                "DatasetName": { "Ref": DATASET_ID },
                "RoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                "LogSubscription": "DISABLE",
            },
        }),
    );
    let invalid = template(resources, json!({ "JobRef": { "Value": { "Ref": JOB_ID } } }));
    let described = update_stack(&router, &engine, case, stack, &invalid).await;
    assert_eq!(
        stack_status(&described),
        "UPDATE_ROLLBACK_COMPLETE",
        "case {case:?}: expected the stack to roll back, got {described} with failures {:?}",
        failed_rows(&router, stack).await
    );
    let reason = failure_reason(&router, stack, JOB_ID)
        .await
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a failed event row for {JOB_ID}, got {:?}",
                "none"
            )
        });
    assert_handler_reason(
        case,
        &reason,
        "1 validation error detected: Value null at 'outputLocation' failed to satisfy \
         constraint: Member must not be null",
    );
    // ...and no job exists in DataBrew for the resource the stack could not create.
    let (status, answered) = databrew(&router, "GET", &format!("/jobs/{}", names.job), None).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the refused job to resolve to nothing, got {status} with \
         {answered}"
    );
    assert!(
        listed_jobs(&router).await.is_empty(),
        "case {case:?}: expected ListJobs to report no job, got {:?}",
        listed_jobs(&router).await
    );
}

/// RULE: the same contract holds for a STATE-dependent refusal — creating a project opens a
/// session over its dataset, so a dataset whose object does not exist makes `CreateProject` fail
/// and the stack rolls back with that sentence, naming the role and the `s3://` address.
#[tokio::test]
async fn a_project_over_a_missing_dataset_object_fails_the_resource() {
    let case = "a project over a missing dataset object";
    let stack = "brewnoobj";
    let names = Names::for_stack(stack);
    let (router, engine) = build_router();

    let base = template(
        base_resources(&names, true),
        json!({ "BucketRef": { "Value": { "Ref": BUCKET_ID } } }),
    );
    let described = create_stack(&router, &engine, case, stack, &base).await;
    assert_eq!(
        stack_status(&described),
        "CREATE_COMPLETE",
        "case {case:?}: expected the base stack to be created, got {described} with failures {:?}",
        failed_rows(&router, stack).await
    );

    // The dataset's key holds NO object: nothing was staged at it.
    let mut resources = base_resources(&names, true);
    resources.insert(PROJECT_ID.to_string(), project(&names));
    let over_nothing = template(
        resources,
        json!({ "ProjectRef": { "Value": { "Ref": PROJECT_ID } } }),
    );
    let described = update_stack(&router, &engine, case, stack, &over_nothing).await;
    assert_eq!(
        stack_status(&described),
        "UPDATE_ROLLBACK_COMPLETE",
        "case {case:?}: expected the stack to roll back, got {described} with failures {:?}",
        failed_rows(&router, stack).await
    );
    let reason = failure_reason(&router, stack, PROJECT_ID)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: expected a failed event row for {PROJECT_ID}"));
    assert_handler_reason(
        case,
        &reason,
        &format!(
            "{} received an error when calling s3:GetObject for location s3://{}/{DATASET_KEY}. \
             Error: Not Found",
            names.role_arn(),
            names.bucket,
        ),
    );
    let (status, answered) =
        databrew(&router, "GET", &format!("/projects/{}", names.project), None).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the refused project to resolve to nothing, got {status} with \
         {answered}"
    );

    // ...and the identical update, once the object is staged, reaches `UPDATE_COMPLETE` and
    // creates the project: the refusal was about the object, not about the template.
    let (status, answered) = s3(
        &router,
        "PUT",
        &format!("/{}/{DATASET_KEY}", names.bucket),
        b"turbine,output\nt-1,42\n",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutObject must store the dataset's object, got {status} with {answered}"
    );
    let described = update_stack(&router, &engine, case, stack, &over_nothing).await;
    assert_eq!(
        stack_status(&described),
        "UPDATE_COMPLETE",
        "case {case:?}: expected the identical update to complete once the object is staged, got \
         {described} with failures {:?}",
        failed_rows(&router, stack).await
    );
    assert_eq!(
        listed_projects(&router).await,
        vec![names.project.clone()],
        "case {case:?}: expected ListProjects to report the stack's project"
    );
}
