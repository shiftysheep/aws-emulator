// SPDX-License-Identifier: CC0-1.0

//! The resource a `CreateResourceMetricsConfiguration` names has to EXIST: what the create
//! resolves, where it resolves it, and what it answers when the owner of that resource holds
//! none.
//!
//! The rule under test: a configuration is written only for a resource the service that OWNS that
//! resource really holds — "If the Amazon Web Services resource that you specify in ResourceArn
//! does not exist, this operation returns a ResourceNotFoundException"
//! (`smithy_query(query="doc",shape="CreateResourceMetricsConfiguration")`) — so a create naming a
//! resource nobody created is refused with the modelled fault instead of leaving a client
//! believing detailed metrics are being collected for a resource that has none.
//!
//! Every resource under test is created with its OWN service's API, mounted beside CloudWatch on
//! one engine, so what the create resolves is the record its owner really answers for rather than
//! anything this suite wrote into a store. The rows span every kind the published catalog covers
//! (`state::DETAILED_METRIC_RESOURCE_TYPES`) — each owned by a different service, each read back
//! through a different API — the Region the resource lives in, and both halves of the rule: the
//! resource that exists and the one of the same kind that was never created.

use crate::harness::{build_router_with_engine, call, call_in_query_mode, error_message};
use crate::resource_metrics_configurations::{read, reported};
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::sync::Arc;

/// The shape id a body names the fault this service's own API declares for a resource it did not
/// find under, in this service's versioned package.
const NOT_FOUND_SHAPE_ID: &str = "com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException";

/// The legacy report of that fault, which is its `awsQueryError` code and the fault side of a
/// refusal the caller caused.
const NOT_FOUND_REPORT: &str = "ResourceNotFoundException;Sender";

/// What a create answers for a resource its owner holds none of.
const RESOURCE_DOES_NOT_EXIST: &str = "Resource does not exist";

/// The node type the replication groups below run on — one of the types Amazon ElastiCache
/// offers, the one its own suites create with.
const CACHE_NODE_TYPE: &str = "cache.t3.micro";

/// A role ARN `CreateCluster` requires of an Amazon EKS cluster: a well-formed role ARN of this
/// account, which nothing in this suite resolves — the cluster's existence is what is under test,
/// not its permissions.
fn cluster_role() -> String {
    format!(
        "arn:aws:iam::{}:role/eksClusterRole",
        engine::emulator_account_id()
    )
}

/// One kind of resource a resource metrics configuration can be created for, as the service that
/// owns it answers for it.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// An Amazon ElastiCache replication group.
    ReplicationGroup,
    /// An Amazon ECS cluster.
    EcsCluster,
    /// An Amazon EKS cluster.
    EksCluster,
}

/// CloudWatch mounted on one engine with the services that own the resources above, so a
/// configuration's target is resolved where its owner holds it. Amazon EC2 is mounted with them
/// because an Amazon EKS cluster is placed in the subnets EC2 owns.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = build_router_with_engine();
    router.register_service(
        service_com_amazonaws_elasticache_amazonelasticachev9::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// The in-process callback this router routes on — the same seam the create resolves a resource
/// over, so a resource this suite creates is created exactly where the create looks for it. No
/// socket is opened and the endpoint URLs below are only what that transport routes by.
fn callback(router: &MultiServiceRouter) -> EmbeddedEmulator {
    EmbeddedEmulator::from_router(router.clone())
}

/// An Amazon ElastiCache client for `region` over that seam.
fn elasticache(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_elasticache::Client {
    let callback = callback(router);
    let config = ::aws_sdk_elasticache::Config::builder()
        .behavior_version(::aws_sdk_elasticache::config::BehaviorVersion::latest())
        .region(::aws_sdk_elasticache::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://elasticache.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_elasticache::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_elasticache::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_elasticache::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_elasticache::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_elasticache::Client::from_conf(config)
}

/// An Amazon ECS client for `region` over the same seam.
fn ecs(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_ecs::Client {
    let callback = callback(router);
    let config = ::aws_sdk_ecs::Config::builder()
        .behavior_version(::aws_sdk_ecs::config::BehaviorVersion::latest())
        .region(::aws_sdk_ecs::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ecs.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ecs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ecs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ecs::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ecs::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ecs::Client::from_conf(config)
}

/// An Amazon EKS client for `region` over the same seam.
fn eks(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_eks::Client {
    let callback = callback(router);
    let config = ::aws_sdk_eks::Config::builder()
        .behavior_version(::aws_sdk_eks::config::BehaviorVersion::latest())
        .region(::aws_sdk_eks::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://eks.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_eks::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_eks::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_eks::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_eks::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_eks::Client::from_conf(config)
}

/// An Amazon EC2 client for `region` over the same seam: the owner of subnets, asked for the ones
/// the account has.
fn ec2(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_ec2::Client {
    let callback = callback(router);
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// Two subnets the account has in `region`, as Amazon EC2 reports them: "You must specify at
/// least two subnets that are in different Availability Zones"
/// (`smithy_query(query="shape",shape="VpcConfigRequest",member="subnetIds")`), so the cluster is
/// placed in subnets their owner really holds rather than in ids written out here.
async fn account_subnets(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let described = ec2(router, region)
        .describe_subnets()
        .send()
        .await
        .expect("Amazon EC2 must report the account's subnets");
    let mut reported: Vec<(String, String)> = described
        .subnets()
        .iter()
        .filter_map(|subnet| {
            Some((
                subnet.availability_zone()?.to_string(),
                subnet.subnet_id()?.to_string(),
            ))
        })
        .collect();
    reported.sort();
    assert!(
        reported.len() >= 2,
        "the account must have at least two subnets in {region}, got {reported:?}"
    );
    reported
        .into_iter()
        .take(2)
        .map(|(_, subnet_id)| subnet_id)
        .collect()
}

/// Create one resource of `kind` named `id` in `region` through the API of the service that owns
/// it, and answer the ARN that service reports for it — never one written out here.
async fn given_resource(
    router: &MultiServiceRouter,
    kind: Kind,
    region: &str,
    id: &str,
) -> String {
    match kind {
        Kind::ReplicationGroup => elasticache(router, region)
            .create_replication_group()
            .replication_group_id(id)
            .replication_group_description("a replication group a configuration is created for")
            .engine("redis")
            .cache_node_type(CACHE_NODE_TYPE)
            .send()
            .await
            .unwrap_or_else(|error| panic!("ElastiCache must create {id:?}: {error:?}"))
            .replication_group()
            .and_then(::aws_sdk_elasticache::types::ReplicationGroup::arn)
            .expect("ElastiCache must report the replication group's ARN")
            .to_string(),
        Kind::EcsCluster => ecs(router, region)
            .create_cluster()
            .cluster_name(id)
            .send()
            .await
            .unwrap_or_else(|error| panic!("Amazon ECS must create {id:?}: {error:?}"))
            .cluster()
            .and_then(::aws_sdk_ecs::types::Cluster::cluster_arn)
            .expect("Amazon ECS must report the cluster's ARN")
            .to_string(),
        Kind::EksCluster => {
            let subnets = account_subnets(router, region).await;
            eks(router, region)
                .create_cluster()
                .name(id)
                .role_arn(cluster_role())
                .resources_vpc_config(
                    ::aws_sdk_eks::types::VpcConfigRequest::builder()
                        .set_subnet_ids(Some(subnets))
                        .build(),
                )
                .send()
                .await
                .unwrap_or_else(|error| panic!("Amazon EKS must create {id:?}: {error:?}"))
                .cluster()
                .and_then(::aws_sdk_eks::types::Cluster::arn)
                .expect("Amazon EKS must report the cluster's ARN")
                .to_string()
        }
    }
}

/// Whether the service that owns a resource of `kind` answers that `region` holds one under `id` —
/// read from that owner, so each case states what the owner really holds rather than what this
/// suite assumes.
async fn owner_holds(router: &MultiServiceRouter, kind: Kind, region: &str, id: &str) -> bool {
    match kind {
        Kind::ReplicationGroup => elasticache(router, region)
            .describe_replication_groups()
            .replication_group_id(id)
            .send()
            .await
            .is_ok(),
        Kind::EcsCluster => ecs(router, region)
            .describe_clusters()
            .clusters(id)
            .send()
            .await
            .is_ok_and(|answer| !answer.clusters().is_empty()),
        Kind::EksCluster => eks(router, region)
            .describe_cluster()
            .name(id)
            .send()
            .await
            .is_ok(),
    }
}

/// Create the configuration of `resource_arn` and answer the HTTP status and body.
async fn create(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    call(
        router,
        "CreateResourceMetricsConfiguration",
        &json!({"ResourceArn": resource_arn, "MetricSelections": [{"IncludeMetrics": ["CpuUtilized"]}]}),
    )
    .await
}

/// The ARNs the store holds a configuration for, which is what a refused create must leave
/// exactly as it found it.
fn held_configurations(engine: &engine::InMemoryEngine) -> Vec<String> {
    let state = cloudwatch::service_state(engine).expect("the service store is reachable");
    let store = state.lock();
    let mut arns: Vec<String> = store.resource_metrics_configurations.keys().cloned().collect();
    arns.sort();
    arns
}

/// The ARN of a resource of the same kind and Region as `created_arn`, under an id nobody
/// created: the FORM comes from the owner's own answer, only the id names a resource that does
/// not exist.
fn sibling_arn(created_arn: &str, created_id: &str, absent_id: &str) -> String {
    created_arn.replace(created_id, absent_id)
}

/// A create for a resource its owner really holds records the configuration and reads back, and a
/// create for a resource of the same kind that was never created is refused as the resource that
/// does not exist — for every kind the published catalog covers.
#[tokio::test]
async fn a_configuration_is_created_only_for_a_resource_its_owner_holds() {
    assert_eq!(
        cloudwatch::DETAILED_METRIC_RESOURCE_TYPES.len(),
        3,
        "case \"the published catalog\": every covered kind needs a row below, so a kind added to \
         the catalog has to be given one"
    );

    // The rows span the owning service (and so the API the resource is created and resolved
    // through) and the Region the resource lives in.
    let cases: [(&str, Kind, &str, &str, &str); 3] = [
        (
            "a cache fleet",
            Kind::ReplicationGroup,
            "us-east-1",
            "sessions-group",
            "no-such-group",
        ),
        (
            "a container cluster",
            Kind::EcsCluster,
            "eu-west-1",
            "orders-production",
            "no-such-cluster",
        ),
        (
            "a cluster of the other container service",
            Kind::EksCluster,
            "us-west-2",
            "analytics-cluster",
            "no-such-cluster",
        ),
    ];

    for (case, kind, region, created_id, absent_id) in cases {
        let (router, engine) = emulator();
        let created_arn = given_resource(&router, kind, region, created_id).await;
        assert!(
            owner_holds(&router, kind, region, created_id).await,
            "case {case:?}: the owner must hold the resource it just created"
        );

        let (status, body) = create(&router, &created_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a configuration for a resource its owner holds must be created, got \
             {status} with body {body}"
        );
        let (status, read_back) = read(&router, &created_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the created configuration must be readable, got {status} with body \
             {read_back}"
        );
        assert_eq!(
            reported(&read_back),
            reported(&body),
            "case {case:?}: the reader must report exactly the configuration the create did"
        );

        let absent_arn = sibling_arn(&created_arn, created_id, absent_id);
        assert!(
            !owner_holds(&router, kind, region, absent_id).await,
            "case {case:?}: the owner must hold no resource under {absent_id:?}, which is what \
             makes this row the absent half of the rule"
        );
        let (status, headers, body) = call_in_query_mode(
            &router,
            "CreateResourceMetricsConfiguration",
            &json!({"ResourceArn": absent_arn}),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a create for a resource that does not exist must be refused with HTTP \
             404, got {status} with body {body}"
        );
        assert_eq!(
            body.get("__type").and_then(Value::as_str),
            Some(NOT_FOUND_SHAPE_ID),
            "case {case:?}: the refusal must name the fault the API declares in full, got {body}"
        );
        let reported_code = headers
            .get("x-amzn-query-error")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported_code, NOT_FOUND_REPORT,
            "case {case:?}: the refusal must report the legacy code a query client branches on, \
             got {reported_code:?} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            RESOURCE_DOES_NOT_EXIST,
            "case {case:?}: the refusal must say the resource does not exist, got {body}"
        );
        assert_eq!(
            held_configurations(&engine),
            vec![created_arn.clone()],
            "case {case:?}: the refused create must write nothing beside the configuration of the \
             resource that does exist"
        );
    }
}

/// The resource is resolved where its OWNER holds it, which is a Region: a resource of one Region
/// does not make the same id exist in another, so a create naming it there is refused.
#[tokio::test]
async fn the_resource_is_resolved_in_the_region_its_arn_names() {
    let (router, engine) = emulator();
    let name = "orders-production";
    let created_arn = given_resource(&router, Kind::EcsCluster, "us-east-1", name).await;
    let (status, body) = create(&router, &created_arn).await;
    assert_eq!(
        status, 200,
        "case \"the cluster's own Region\": the create must be served, got {status} with body \
         {body}"
    );

    // The same cluster name in another Region, where Amazon ECS holds no cluster at all.
    let elsewhere = created_arn.replace("us-east-1", "eu-central-1");
    assert!(
        !owner_holds(&router, Kind::EcsCluster, "eu-central-1", name).await,
        "case \"another Region\": Amazon ECS must hold no cluster of that name there"
    );
    let (status, body) = create(&router, &elsewhere).await;
    assert_eq!(
        status, 404,
        "case \"another Region\": a resource another Region holds does not exist here, got \
         {status} with body {body}"
    );
    assert_eq!(
        error_message(&body),
        RESOURCE_DOES_NOT_EXIST,
        "case \"another Region\": the refusal must say the resource does not exist, got {body}"
    );
    assert_eq!(
        held_configurations(&engine),
        vec![created_arn],
        "case \"after the calls\": only the configuration of the resource that exists may be held"
    );
}
