// SPDX-License-Identifier: CC0-1.0

//! `ListNetworkMigrationDeployedStacks`, end to end over HTTP, with the service that OWNS
//! CloudFormation stacks mounted beside this one.
//!
//! The rule under test: the stacks a listing reports are the CloudFormation stacks the
//! deployment runs of the ONE execution of the ONE definition the request names had
//! CloudFormation create — one per segment that execution's code generation produced, each
//! naming that segment, the logical name the generated code gives it and the account it was
//! deployed into, and each carrying the status CLOUDFORMATION answers about the stack rather
//! than a status of this service's own. A definition or an execution the account holds no
//! record of is refused with 404 `ResourceNotFoundException` naming what the request
//! addressed, even when another definition of the same account holds that execution;
//! `maxResults` pages the stacks in deployment order, a `nextToken` this operation never
//! issued is refused, and reading changes nothing a later caller sees.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and CloudFormation and Amazon EC2 are
//! MOUNTED beside this service on one engine — what the assembled emulator does — so every
//! reported stack is grounded in a stack CloudFormation holds and in the target network Amazon
//! EC2 stood up for it. The store is reached directly only to carry a stored instant into the
//! past: waiting for one would make the outcome depend on how fast the host runs.
//!
//! The `Migration` harness here is the one harness of this target that mounts CloudFormation;
//! `network_migration_deployment_listing.rs` drives the deployment JOBS the stacks belong to,
//! on this service alone.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::service_state;
use service_com_amazonaws_mgn_applicationmigrationservice::{
    ComAmazonawsMgnApplicationmigrationserviceState as MgnState, EmulatedService,
};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT, REGION};
use crate::network_migration_mapping_start::{job_id_of, uuid_shaped};

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const LIST_EXECUTIONS: &str = "network-migration/ListNetworkMigrationExecutions";
const START_MAPPING: &str = "network-migration/StartNetworkMigrationMapping";
const START_CODE_GENERATION: &str = "network-migration/StartNetworkMigrationCodeGeneration";
const START_DEPLOYMENT: &str = "network-migration/StartNetworkMigrationDeployment";
const LIST_SEGMENTS: &str = "network-migration/ListNetworkMigrationCodeGenerationSegments";
const LIST_DEPLOYED_STACKS: &str = "network-migration/ListNetworkMigrationDeployedStacks";

/// The success statuses the model gives each start (`http.code`).
const START_MAPPING_SUCCESS: u16 = 201;
const START_CODE_GENERATION_SUCCESS: u16 = 201;
const START_DEPLOYMENT_SUCCESS: u16 = 202;

/// The `resourceType` a refusal names an execution with, as this service words it for every
/// network-migration listing.
const EXECUTION_RESOURCE_TYPE: &str = "NetworkMigrationExecution";

/// The `NetworkMigrationDeployedStackStatus` a stack CloudFormation created reports
/// (`smithy_query(query="shape",shape="NetworkMigrationDeployedStackStatus")`).
const STACK_CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `NetworkMigrationDeployedStackStatus` of a stack CloudFormation is still creating: what
/// a caller sees while the services that own the stack's resources are standing them up.
const STACK_CREATE_STARTED: &str = "CREATE_STARTED";

/// How long a stack may take to settle before these cases give up: generously more than the
/// windows the emulator brings a stack's resources up over, so a loaded host still passes.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a stack's status.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The CloudFormation stack status a created stack rests in.
const CFN_CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The resource type the deployed stack declares for a segment's target network.
const TARGET_NETWORK_TYPE: &str = "AWS::EC2::VPC";

/// One emulator with this service, CloudFormation and Amazon EC2 on ONE shared engine — the
/// services a network migration deployment reaches.
struct Migration {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Migration {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// This service's own store, for carrying a stored instant into the past.
    fn store(&self) -> engine::ServiceState<MgnState> {
        service_state(&*self.engine).expect("this service has a store in this engine")
    }

    /// `POST /<operation>` against this service, answering the status and the parsed body.
    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let host = format!("mgn.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/{operation}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLEEXAMPLE/20260101/{REGION}/mgn/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!("{operation} answered a body that is not JSON: {error}")
            })
        };
        (status, parsed)
    }

    /// A CloudFormation client over this emulator's own in-process callback — the transport
    /// every emulated service reaches another through, so nothing outside this process is
    /// addressed.
    fn cloudformation(&self) -> ::aws_sdk_cloudformation::Client {
        let callback = EmbeddedEmulator::from_router(self.router.clone());
        let config = ::aws_sdk_cloudformation::Config::builder()
            .behavior_version(::aws_sdk_cloudformation::config::BehaviorVersion::latest())
            .http_client(callback.http_client())
            .credentials_provider(callback.aws_credentials_provider())
            .region(::aws_sdk_cloudformation::config::Region::new(REGION))
            .endpoint_url(format!("https://cloudformation.{REGION}.amazonaws.com"))
            .retry_config(::aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_cloudformation::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_cloudformation::Client::from_conf(config)
    }
}

/// An instant whose owed work is already due, so nothing has to be waited for.
fn settled() -> SystemTime {
    SystemTime::now() - Duration::from_secs(1)
}

/// Carry the execution's own owed completion into the past, so the stage it is at counts as
/// finished for the start that reads it.
fn settle_execution(migration: &Migration, execution_id: &str) {
    let store = migration.store();
    let mut guard = store.lock();
    if let Some(execution) = guard.network_migration_executions.get_mut(execution_id) {
        execution.work_due_at = Some(settled());
    }
}

/// A `CreateNetworkMigrationDefinition` body naming `sources` source configurations and
/// `mappings` CIDR mappings: the plan a migration of that many network constructs is of.
fn definition_request(name: &str, sources: usize, mappings: &[(&str, &str)]) -> Value {
    let source_configurations: Vec<Value> = (0..sources)
        .map(|place| {
            json!({
                // One of the model's own `SourceEnvironment` values
                // (`smithy_query(query="shape",shape="SourceEnvironment")`).
                "sourceEnvironment": "NSX",
                "sourceS3Configuration": {
                    "s3Bucket": "migration-sources",
                    "s3BucketOwner": EMULATOR_ACCOUNT,
                    "s3Key": format!("plan/source-{place}.json"),
                },
            })
        })
        .collect();
    let cidr_mappings: Vec<Value> = mappings
        .iter()
        .map(|(original, updated)| json!({"originalCidr": original, "updatedCidr": updated}))
        .collect();
    let mut request = json!({
        "name": name,
        "targetS3Configuration": {
            "s3Bucket": "migration-artifacts",
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {"topology": "ISOLATED_VPC"},
        "sourceConfigurations": source_configurations,
    });
    if !cidr_mappings.is_empty() {
        // A plan that maps its own blocks is a plan onto an existing VPC: this service refuses
        // `cidrMappings` under any other `vpcProvisioningStrategy`.
        request["vpcProvisioningStrategy"] = json!("USE_EXISTING");
        request["cidrMappings"] = json!(cidr_mappings);
    }
    request
}

/// A definition of that plan, answering its `networkMigrationDefinitionID`.
async fn create_definition(
    migration: &Migration,
    case: &str,
    name: &str,
    sources: usize,
    mappings: &[(&str, &str)],
) -> String {
    let (status, created) = migration
        .call(CREATE_DEFINITION, &definition_request(name, sources, mappings))
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
         {created:?}"
    );
    created["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no networkMigrationDefinitionID in {created:?}"))
        .to_string()
}

/// The one execution a created definition is staged with.
async fn staged_execution(migration: &Migration, case: &str, definition_id: &str) -> String {
    let (status, listed) = migration
        .call(
            LIST_EXECUTIONS,
            &json!({"networkMigrationDefinitionID": definition_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationExecutions expected 200, got {status} with {listed:?}"
    );
    listed["items"][0]["networkMigrationExecutionID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no staged execution in {listed:?}"))
        .to_string()
}

/// The execution of `definition_id` whose mapping and code-generation stages have both
/// completed, so a deployment has templates to build from. Answers its id.
async fn generated_execution(migration: &Migration, case: &str, definition_id: &str) -> String {
    let execution_id = staged_execution(migration, case, definition_id).await;

    let (status, started) = migration
        .call(
            START_MAPPING,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got \
         {status} with {started:?}"
    );
    let mapping_job = job_id_of(case, &started);
    {
        let store = migration.store();
        let mut guard = store.lock();
        guard
            .network_migration_mapping_jobs
            .get_mut(&mapping_job)
            .expect("the started mapping job is in the store")
            .completes_at = settled();
    }
    settle_execution(migration, &execution_id);

    let (status, generated) = migration
        .call(
            START_CODE_GENERATION,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
                "codeGenerationOutputFormatTypes": ["LZA"],
            }),
        )
        .await;
    assert_eq!(
        status, START_CODE_GENERATION_SUCCESS,
        "case {case:?}: StartNetworkMigrationCodeGeneration expected \
         {START_CODE_GENERATION_SUCCESS}, got {status} with {generated:?}"
    );
    let code_generation_job = job_id_of(case, &generated);
    {
        let store = migration.store();
        let mut guard = store.lock();
        guard
            .network_migration_code_generation_jobs
            .get_mut(&code_generation_job)
            .expect("the started code-generation run is in the store")
            .completes_at = settled();
    }
    settle_execution(migration, &execution_id);
    execution_id
}

/// Every segment `ListNetworkMigrationCodeGenerationSegments` reports for one pair: the
/// segments the deployment is to stand a stack up for.
async fn generated_segments(
    migration: &Migration,
    case: &str,
    definition_id: &str,
    execution_id: &str,
) -> Vec<Value> {
    let (status, listed) = migration
        .call(
            LIST_SEGMENTS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationCodeGenerationSegments expected 200, got {status} \
         with {listed:?}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {listed:?}"))
        .clone()
}

/// `StartNetworkMigrationDeployment` for one pair, answering the status and the body.
async fn start_deployment(
    migration: &Migration,
    definition_id: &str,
    execution_id: &str,
) -> (u16, Value) {
    migration
        .call(
            START_DEPLOYMENT,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await
}

/// `ListNetworkMigrationDeployedStacks` for one pair, with whatever members `extra` carries
/// beyond the two required ids.
async fn list_stacks(
    migration: &Migration,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> (u16, Value) {
    let mut request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    migration.call(LIST_DEPLOYED_STACKS, &request).await
}

/// The stacks a listing that must succeed reports, in the order it reports them.
async fn listed_stacks(
    migration: &Migration,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> Vec<Value> {
    let (status, body) = list_stacks(migration, definition_id, execution_id, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationDeployedStacks expected 200, got {status} with \
         {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

/// A migration whose execution has been deployed once: the definition id, the execution id and
/// the stacks the listing reports for it.
async fn deployed_migration(
    migration: &Migration,
    case: &str,
    name: &str,
    sources: usize,
    mappings: &[(&str, &str)],
) -> (String, String, Vec<Value>) {
    let definition_id = create_definition(migration, case, name, sources, mappings).await;
    let execution_id = generated_execution(migration, case, &definition_id).await;
    let (status, started) = start_deployment(migration, &definition_id, &execution_id).await;
    assert_eq!(
        status, START_DEPLOYMENT_SUCCESS,
        "case {case:?}: StartNetworkMigrationDeployment expected {START_DEPLOYMENT_SUCCESS}, got \
         {status} with {started:?}"
    );
    let stacks = listed_stacks(migration, case, &definition_id, &execution_id, json!({})).await;
    (definition_id, execution_id, stacks)
}

/// The stacks of one pair once none of them is being created any more: looked at again until
/// CloudFormation has carried every one of them to a status its creation rests in, or
/// [`SETTLE_DEADLINE`] passes.
///
/// A stack's resources are stood up by the services that own them, each over its own coming-up
/// window, so what settles the stack is a CONDITION to look for rather than a span to wait
/// out.
async fn settled_stacks(
    migration: &Migration,
    case: &str,
    definition_id: &str,
    execution_id: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let stacks = listed_stacks(migration, case, definition_id, execution_id, json!({})).await;
        let creating = stacks
            .iter()
            .any(|stack| stack["status"].as_str() == Some(STACK_CREATE_STARTED));
        if !creating {
            return stacks;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the deployed stacks were still being created at the deadline: \
             {stacks:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The deployment stands one CloudFormation stack up per segment the execution generated, and
/// the listing reports each one as CloudFormation holds it: the stack id CloudFormation minted,
/// the segment it was deployed for, the logical name the generated code gives it, the account
/// it was deployed into, and the status CloudFormation answers about the stack.
#[tokio::test]
async fn every_reported_stack_is_one_cloudformation_holds_for_one_generated_segment() {
    // The rows span what the rule generalises over: a plan of one construct addressed by the
    // block the definition maps for it, and a plan of two, of which only the first is mapped —
    // the second takes the block the service provisioned for the migration's own subnets.
    for (case, name, sources, mappings) in [
        (
            "one construct, on the block the plan maps",
            "deployed-stacks-one",
            1usize,
            &[("192.168.0.0/16", "10.20.0.0/16")][..],
        ),
        (
            "two constructs, one of them mapped",
            "deployed-stacks-two",
            2,
            &[("192.168.0.0/16", "10.30.0.0/16")][..],
        ),
    ] {
        let migration = Migration::new();
        let (definition_id, execution_id, started) =
            deployed_migration(&migration, case, name, sources, mappings).await;
        // Every stack the deployment asked for is reported from the moment it asked, carrying
        // the status CloudFormation gives it then; the rows below read them once their
        // creation has come to rest.
        assert_eq!(
            started.len(),
            sources,
            "case {case:?}: expected one stack per construct from the start, got {started:?}"
        );
        let stacks = settled_stacks(&migration, case, &definition_id, &execution_id).await;
        let segments = generated_segments(&migration, case, &definition_id, &execution_id).await;
        assert_eq!(
            (stacks.len(), segments.len()),
            (sources, sources),
            "case {case:?}: expected one stack per generated segment, got {stacks:?} for \
             {segments:?}"
        );

        for (place, (stack, segment)) in stacks.iter().zip(segments.iter()).enumerate() {
            assert_eq!(
                (
                    stack["segmentID"].as_str(),
                    stack["stackLogicalID"].as_str(),
                    stack["targetAccount"].as_str(),
                    stack["status"].as_str(),
                ),
                (
                    segment["segmentID"].as_str(),
                    segment["logicalID"].as_str(),
                    Some(EMULATOR_ACCOUNT),
                    Some(STACK_CREATE_COMPLETE),
                ),
                "case {case:?}: stack {place} must report the segment it was deployed for, got \
                 {stack:?} for {segment:?}"
            );
            assert!(
                stack["failedResources"].is_null(),
                "case {case:?}: stack {place} failed nothing, so it reports no failed \
                 resources, got {stack:?}"
            );

            // The stack is CLOUDFORMATION's, so the service that owns stacks has to answer
            // about the very id this service reported — and the target network the stack
            // declared has to be a resource an owning service created, which is what a
            // physical resource id on it says.
            let physical_id = stack["stackPhysicalID"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no stackPhysicalID in {stack:?}"));
            let described = migration
                .cloudformation()
                .describe_stacks()
                .stack_name(physical_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: CloudFormation holds no {physical_id}: {error}")
                });
            let held = described
                .stacks()
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: CloudFormation answered no stack"));
            assert_eq!(
                (
                    held.stack_id(),
                    held.stack_status().map(|status| status.as_str()),
                ),
                (Some(physical_id), Some(CFN_CREATE_COMPLETE)),
                "case {case:?}: expected CloudFormation's own record of {physical_id}, got \
                 {held:?}"
            );

            let resources = migration
                .cloudformation()
                .describe_stack_resources()
                .stack_name(physical_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the resources of {physical_id} are not readable: {error}")
                });
            let declared: Vec<(Option<&str>, bool)> = resources
                .stack_resources()
                .iter()
                .map(|resource| {
                    (
                        resource.resource_type(),
                        resource
                            .physical_resource_id()
                            .is_some_and(|id| !id.is_empty()),
                    )
                })
                .collect();
            assert_eq!(
                declared,
                vec![(Some(TARGET_NETWORK_TYPE), true)],
                "case {case:?}: expected the stack to hold the segment's target network, each \
                 created by the service that owns it, got {declared:?}"
            );
        }

        // Reading records nothing: the same request again answers the same page.
        let again = listed_stacks(&migration, case, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            again, stacks,
            "case {case:?}: a second listing must answer the same page, got {again:?}"
        );
    }
}

/// The stacks are an execution's and the execution is a definition's, so a pair the account
/// holds no record of is refused rather than answered with an empty page — including an
/// execution that exists, but under ANOTHER definition of the same account. A definition whose
/// plan names no construct has no segment to deploy, so its listing is the empty page.
#[tokio::test]
async fn a_pair_the_account_does_not_hold_is_refused_and_an_empty_plan_deploys_nothing() {
    let case = "two migrations of one account";
    let migration = Migration::new();
    let (first, first_execution, _) =
        deployed_migration(&migration, case, "deployed-stacks-refusals-first", 1, &[]).await;
    let (second, second_execution, _) =
        deployed_migration(&migration, case, "deployed-stacks-refusals-second", 1, &[]).await;
    let unknown_definition = "nmd-00000000000000000";
    let unknown_execution = uuid_shaped(0x51e1);

    for (row, definition_id, execution_id, resource_type, resource_id) in [
        (
            "an execution no definition holds",
            first.as_str(),
            unknown_execution.as_str(),
            EXECUTION_RESOURCE_TYPE,
            unknown_execution.as_str(),
        ),
        (
            "the other definition's execution",
            first.as_str(),
            second_execution.as_str(),
            EXECUTION_RESOURCE_TYPE,
            second_execution.as_str(),
        ),
        (
            "this definition's execution under the other definition",
            second.as_str(),
            first_execution.as_str(),
            EXECUTION_RESOURCE_TYPE,
            first_execution.as_str(),
        ),
        (
            "a definition no account holds",
            unknown_definition,
            first_execution.as_str(),
            "NetworkMigrationDefinition",
            unknown_definition,
        ),
    ] {
        let (status, body) = list_stacks(&migration, definition_id, execution_id, json!({})).await;
        assert_eq!(
            (
                status,
                error_code(&body),
                body["resourceType"].as_str().unwrap_or_default(),
                body["resourceId"].as_str().unwrap_or_default(),
            ),
            (404, "ResourceNotFoundException", resource_type, resource_id),
            "case {row:?}: expected a 404 naming the resource the request addressed, got \
             {status} with {body:?}"
        );
    }

    // A plan with no construct in it has no segment, so its deployment stands nothing up and
    // the listing is the empty page rather than a refusal.
    let empty = create_definition(&migration, case, "deployed-stacks-empty-plan", 0, &[]).await;
    let empty_execution = generated_execution(&migration, case, &empty).await;
    let (status, started) = start_deployment(&migration, &empty, &empty_execution).await;
    assert_eq!(
        status, START_DEPLOYMENT_SUCCESS,
        "case {case:?}: the deployment of an empty plan expected {START_DEPLOYMENT_SUCCESS}, got \
         {status} with {started:?}"
    );
    let listed = listed_stacks(&migration, case, &empty, &empty_execution, json!({})).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: a plan with no construct deploys no stack, got {listed:?}"
    );

    // The refusals recorded nothing: the pairs that do exist still report what they did.
    for (row, definition_id, execution_id) in [
        ("the first migration", &first, &first_execution),
        ("the second migration", &second, &second_execution),
    ] {
        let listed = listed_stacks(&migration, row, definition_id, execution_id, json!({})).await;
        assert_eq!(
            listed.len(),
            1,
            "case {row:?}: expected the one stack it deployed, unchanged by the refusals, got \
             {listed:?}"
        );
    }
}

/// `maxResults` pages the stacks in deployment order, every `nextToken` this operation issued
/// resumes where the previous page stopped, and a token it never issued is refused.
#[tokio::test]
async fn the_listing_pages_the_stacks_and_refuses_a_token_it_never_issued() {
    let case = "three constructs deployed";
    let migration = Migration::new();
    let (definition_id, execution_id, stacks) = deployed_migration(
        &migration,
        case,
        "deployed-stacks-paging",
        3,
        &[("192.168.0.0/16", "10.40.0.0/16")],
    )
    .await;
    let deployed: Vec<String> = stacks
        .iter()
        .map(|stack| stack["stackPhysicalID"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        deployed.len(),
        3,
        "case {case:?}: expected a stack per construct, got {stacks:?}"
    );

    for (row, page_size, expected_pages) in [
        ("one stack a page", 1usize, vec![1usize, 1, 1]),
        ("two stacks a page", 2, vec![2, 1]),
        ("every stack in one page", 3, vec![3]),
        ("a page larger than the selection", 10, vec![3]),
    ] {
        let mut collected: Vec<String> = Vec::new();
        let mut pages: Vec<usize> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut extra = json!({"maxResults": page_size});
            if let Some(cursor) = token.as_ref() {
                extra["nextToken"] = json!(cursor);
            }
            let (status, body) = list_stacks(&migration, &definition_id, &execution_id, extra).await;
            assert_eq!(
                status, 200,
                "case {row:?}: a page expected 200, got {status} with {body:?}"
            );
            let page: Vec<String> = body["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {row:?}: no items array in {body:?}"))
                .iter()
                .map(|stack| stack["stackPhysicalID"].as_str().unwrap_or_default().to_string())
                .collect();
            pages.push(page.len());
            collected.extend(page);
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            (pages.clone(), collected.clone()),
            (expected_pages.clone(), deployed.clone()),
            "case {row:?}: expected pages {expected_pages:?} covering {deployed:?}, got {pages:?} \
             with {collected:?}"
        );
    }

    // A cursor this operation never issued names no place in the selection, so it is refused
    // rather than served as some other page.
    for (row, token) in [
        (
            "a string of this service's other cursors",
            "mgn-network-migration-deployments-x".to_string(),
        ),
        ("an opaque string", "not-a-token".to_string()),
        (
            "this operation's marker with an unknown anchor",
            format!("mgn-network-migration-deployed-stacks-{}", uuid_shaped(0xb0b)),
        ),
    ] {
        let (status, body) = list_stacks(
            &migration,
            &definition_id,
            &execution_id,
            json!({"nextToken": token}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {row:?}: expected a 400 ValidationException for a token this operation never \
             issued, got {status} with {body:?}"
        );
    }
}
