// SPDX-License-Identifier: CC0-1.0

//! Whether the RESOURCE a resource metrics configuration is to be created for exists, asked of
//! the service that owns that resource.
//!
//! "If the Amazon Web Services resource that you specify in `ResourceArn` does not exist, this
//! operation returns a `ResourceNotFoundException`. Verify that the resource ARN is correct and
//! that the resource exists before you retry the request."
//! (`smithy_query(query="doc",shape="CreateResourceMetricsConfiguration")`) — so a configuration
//! is written only once the resource it applies to has been resolved, or a client is told metric
//! collection is configured for a resource that has none and never runs its error path.
//!
//! Which resources can hold a configuration at all is the catalog beside this module
//! ([`super::DETAILED_METRIC_RESOURCE_TYPES`]); this one answers, for each kind in it, whether
//! the OWNER of that kind holds the resource the ARN names. The question is put to the owner's
//! own API over the emulator's in-process callback
//! ([`::smithy_server_runtime::OperationContext::callback`]), the way every cross-service
//! pre-condition in this tree is put (`services/common/src/network.rs` states which resolution is
//! which): no service crate is named here, no socket is opened, and the endpoint URL below is
//! addressing for that transport rather than a host this process connects to. It is built from
//! the Region the ARN itself names, because that is the Region the resource lives in — a regional
//! service holds a cluster in one Region only.
//!
//! This gate keeps NOTHING of the resource it resolves: it only decides whether the create is
//! served. So an answer that is not the owner saying "I hold no such resource" — an emulator
//! assembled without that service to ask, an answer that could not be read — establishes nothing
//! and refuses nothing, which is the reading a pure existence gate takes.

use ::smithy_server_runtime::{EmbeddedEmulator, OperationContext};

/// How a create states that the resource its ARN names does not exist: fixed text about the
/// resource, with no variable part.
///
/// The refusal is the modelled `ResourceNotFoundException` (HTTP 404), the error the operation
/// declares for exactly this case (see the module docs). It is worded about the RESOURCE rather
/// than about a configuration, which is what distinguishes it from the sentence a reader of a
/// configuration answers with ([`super::resource_not_found_message`]): a create fails because the
/// resource is not there, a read because no configuration is held for it.
pub const RESOURCE_DOES_NOT_EXIST: &str = "Resource does not exist";

/// One resource whose existence can be resolved: the kind it is of, the id its owner holds it
/// under, and the Region it lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target<'a> {
    /// Which service owns the resource, and so which API answers for it.
    pub owner: Owner,
    /// The id the owner holds the resource under: the ARN's resource id, which for each kind
    /// below is the name or identifier that service's own read takes.
    pub id: &'a str,
    /// The Region the ARN names the resource in, which is the Region its owner is asked in.
    pub region: &'a str,
}

/// The service that owns a resource of a kind this service collects detailed metrics for — one
/// variant per entry of [`super::DETAILED_METRIC_RESOURCE_TYPES`], since each entry names the
/// vendor that holds the resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Amazon ECS, which holds the clusters of its own namespace.
    EcsCluster,
    /// Amazon EKS, which holds the clusters of its own namespace.
    EksCluster,
    /// Amazon ElastiCache, which holds the account's replication groups.
    ElastiCacheReplicationGroup,
}

/// The resource the ARN `value` names, when it is one whose existence this module can resolve.
///
/// `None` — nothing to ask, so nothing is established — for a value that is not a well-formed
/// resource ARN, for one naming a kind outside the catalog, for one whose resource part carries
/// no id, and for one whose Region field is not a Region LABEL an endpoint could be addressed in
/// (`::service_common::arn::region_of`).
#[must_use]
pub fn target_of(value: &str) -> Option<Target<'_>> {
    let arn = ::service_common::arn::parse(value)?;
    let resource_type = ::service_common::arn::resource_type(value)?;
    let owner = match (arn.vendor, resource_type) {
        ("ecs", "cluster") => Owner::EcsCluster,
        ("eks", "cluster") => Owner::EksCluster,
        ("elasticache", "replicationgroup") => Owner::ElastiCacheReplicationGroup,
        _ => return None,
    };
    let id = ::service_common::arn::resource_id_of_type(value, resource_type)
        .filter(|id| !id.is_empty())?;
    let region = ::service_common::arn::region_of(value, arn.vendor)?;
    Some(Target { owner, id, region })
}

/// Whether the service that owns the resource the ARN `resource_arn` names ANSWERED that it
/// holds no such resource.
///
/// `false` for every other answer, including every value [`target_of`] resolves nothing for: a
/// refusal has to be grounded in what the owning service said (see the module docs). Call it with
/// NO state guard held — it awaits.
pub async fn target_is_absent(ctx: &OperationContext<'_>, resource_arn: &str) -> bool {
    let Some(target) = target_of(resource_arn) else {
        return false;
    };
    match target.owner {
        Owner::EcsCluster => ecs_cluster_is_absent(ctx.callback(), target.region, target.id).await,
        Owner::EksCluster => eks_cluster_is_absent(ctx.callback(), target.region, target.id).await,
        Owner::ElastiCacheReplicationGroup => {
            replication_group_is_absent(ctx.callback(), target.region, target.id).await
        }
    }
}

/// Whether Amazon ECS answered that `region` holds no cluster named `name`.
///
/// `DescribeClusters` reports the clusters it was asked about and a failure for each one it
/// holds none of ("Any failures associated with the call",
/// `smithy_query(query="operation",operation="DescribeClusters")`), so the cluster is absent
/// exactly when that read reports no cluster for it. A cluster it reports in any status — an
/// `INACTIVE` one included — is a cluster that exists.
async fn ecs_cluster_is_absent(callback: &EmbeddedEmulator, region: &str, name: &str) -> bool {
    let client = ecs_client(callback, region);
    match client.describe_clusters().clusters(name).send().await {
        Ok(answer) => answer.clusters().is_empty(),
        Err(error) => {
            unresolved("an Amazon ECS cluster", name, &error);
            false
        }
    }
}

/// Whether Amazon EKS answered that `region` holds no cluster named `name`, which is its own
/// `ResourceNotFoundException` ("The specified resource could not be found").
async fn eks_cluster_is_absent(callback: &EmbeddedEmulator, region: &str, name: &str) -> bool {
    let client = eks_client(callback, region);
    match client.describe_cluster().name(name).send().await {
        Ok(_) => false,
        Err(error)
            if error.as_service_error().is_some_and(
                ::aws_sdk_eks::operation::describe_cluster::DescribeClusterError
                    ::is_resource_not_found_exception,
            ) =>
        {
            true
        }
        Err(error) => {
            unresolved("an Amazon EKS cluster", name, &error);
            false
        }
    }
}

/// Whether Amazon ElastiCache answered that `region` holds no replication group under `id`,
/// which is its own `ReplicationGroupNotFoundFault` ("The specified replication group does not
/// exist").
async fn replication_group_is_absent(
    callback: &EmbeddedEmulator,
    region: &str,
    id: &str,
) -> bool {
    let client = elasticache_client(callback, region);
    match client
        .describe_replication_groups()
        .replication_group_id(id)
        .send()
        .await
    {
        Ok(_) => false,
        Err(error)
            if error.as_service_error().is_some_and(
                ::aws_sdk_elasticache::operation::describe_replication_groups
                    ::DescribeReplicationGroupsError::is_replication_group_not_found_fault,
            ) =>
        {
            true
        }
        Err(error) => {
            unresolved("an Amazon ElastiCache replication group", id, &error);
            false
        }
    }
}

/// Note that the owner of `kind` did not state whether it holds the resource `id`, and so that
/// the create is not refused on an existence nobody confirmed.
///
/// Worth a line to an operator, because a deployment with that service not mounted is one where
/// this pre-condition does not run at all. The caller's own value is rendered in its escaped
/// `Debug` form, so an id carrying a newline cannot forge a log line.
fn unresolved<E: ::std::error::Error + 'static, R: ::std::fmt::Debug>(
    kind: &str,
    id: &str,
    failure: &::aws_smithy_runtime_api::client::result::SdkError<E, R>,
) {
    ::tracing::warn!(
        resource = ?id,
        detail = %::aws_smithy_types::error::display::DisplayErrorContext(failure),
        "{kind} a resource metrics configuration names could not be resolved in this emulator"
    );
}

/// An Amazon ECS client over the in-process callback into this same emulator, addressed in
/// `region`.
///
/// The transport is in-process, so there is nothing to retry, time out or watch for a stalled
/// stream — each would need a sleep implementation this client is not given — and the credentials
/// the callback hands over are the emulator's own, used directly rather than cached.
fn ecs_client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_ecs::Client {
    let config = ::aws_sdk_ecs::Config::builder()
        .behavior_version(::aws_sdk_ecs::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_ecs::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ecs.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_ecs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ecs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ecs::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ecs::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ecs::Client::from_conf(config)
}

/// An Amazon EKS client over the same seam, addressed in `region`.
fn eks_client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_eks::Client {
    let config = ::aws_sdk_eks::Config::builder()
        .behavior_version(::aws_sdk_eks::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_eks::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://eks.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_eks::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_eks::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_eks::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_eks::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_eks::Client::from_conf(config)
}

/// An Amazon ElastiCache client over the same seam, addressed in `region`.
fn elasticache_client(
    callback: &EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_elasticache::Client {
    let config = ::aws_sdk_elasticache::Config::builder()
        .behavior_version(::aws_sdk_elasticache::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_elasticache::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://elasticache.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_elasticache::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_elasticache::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_elasticache::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_elasticache::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_elasticache::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The account id the ARNs below are written in, as this emulator mints them
    /// (`::engine::emulator_account_id`).
    fn account() -> &'static str {
        ::engine::emulator_account_id()
    }

    /// EVERY kind the published catalog covers has an owner this module can ask, so no kind can
    /// be added to that catalog and silently keep going unresolved.
    #[test]
    fn every_covered_kind_has_an_owner_to_ask() {
        for &(vendor, resource_type) in &super::super::DETAILED_METRIC_RESOURCE_TYPES {
            let case = format!("{vendor} {resource_type}");
            let value = format!(
                "arn:aws:{vendor}:us-east-1:{}:{resource_type}/a-resource",
                account()
            );
            let resolved = target_of(&value);
            assert!(
                resolved.is_some(),
                "case {case:?}: a covered kind must name a service this module can ask, got \
                 {resolved:?}"
            );
            let target = resolved.expect("the target was just asserted to resolve");
            assert_eq!(
                (target.id, target.region),
                ("a-resource", "us-east-1"),
                "case {case:?}: the resource must be asked for under the id and Region its ARN \
                 names, got {target:?}"
            );
        }
    }

    /// A value that names no resource this module could ask about resolves to nothing, so the
    /// create it gates is never refused on an existence nobody was asked about.
    #[test]
    fn a_value_with_nothing_to_ask_resolves_to_nothing() {
        let account = account();
        let cases = [
            ("not an ARN at all", "a-cluster".to_string()),
            (
                "a kind outside the catalog",
                format!("arn:aws:sqs:us-east-1:{account}:queue/orders"),
            ),
            (
                "a covered type with no id",
                format!("arn:aws:ecs:us-east-1:{account}:cluster/"),
            ),
            (
                "a covered type with no Region to ask in",
                format!("arn:aws:ecs::{account}:cluster/orders"),
            ),
            (
                "a Region field that is no Region label",
                format!("arn:aws:ecs:us east 1:{account}:cluster/orders"),
            ),
        ];
        for (case, value) in cases {
            let resolved = target_of(&value);
            assert!(
                resolved.is_none(),
                "case {case:?}: there is nothing to ask, so nothing must resolve, got {resolved:?}"
            );
        }
    }
}
