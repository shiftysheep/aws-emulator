// SPDX-License-Identifier: CC0-1.0

//! Whether the service's invoker role can reach the Amazon EKS cluster an input source
//! would discover from — a fact this service RESOLVES rather than holds.
//!
//! A `ResourceConfiguration`'s `eks` member "defines an Amazon EKS cluster and its namespaces
//! as an input source for resource discovery", and discovery runs under the IAM role the
//! service's `permissionModel` names ([`super::invoker_role`]). A cluster that role is not
//! admitted to is a source no discovery could ever read, so `CreateInputSource` is refused —
//! with the modelled `AccessDeniedException` (HTTP 403) naming the cluster — and nothing is
//! written.
//!
//! A cluster is not a resource of this service: it is Amazon EKS's. So what the request names
//! is resolved AGAINST Amazon EKS, over the emulator's in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) — this crate names no other
//! service's crate, no socket is opened and nothing leaves the process — exactly as
//! [`super::discovered_resources`] asks CloudFormation which resources a stack holds. The
//! question asked is Amazon EKS's own reading of whether an IAM principal is admitted to a
//! cluster: the ACCESS ENTRY for that principal (`DescribeAccessEntry`), which EKS answers for
//! neither a cluster it does not hold nor a principal that cluster admits no entry for.
//!
//! The verdict is taken on EVERY call and never cached on a record, for the reason
//! [`super::invoker_role`] takes its own on every call: a cluster is created, deleted and its
//! access entries written outside this service, so admitting the role flips an otherwise
//! identical request from refused to served with no further call here.
//!
//! What is left UNJUDGED, because none of it is evidence about the role's access — a refusal
//! has to be grounded in what Amazon EKS answered rather than assumed from silence:
//!
//! * a configuration naming no cluster at all (the other four `ResourceConfiguration` members
//!   name no cluster) and a service naming no invoker role, since the access judged is that
//!   role's;
//! * a value no Region label and cluster name can be read from, which Amazon EKS cannot be
//!   ASKED about;
//! * every answer that is not Amazon EKS reporting on the pair — no Amazon EKS in this
//!   process, a cluster whose authentication mode keeps no access entries at all, a cluster
//!   this emulator does not manage, an answer that could not be read.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

use crate::ops::types::{AccessDeniedException, ResourceConfiguration};

/// The peer this module asks, as the in-process endpoint names it — Amazon EKS's ARN
/// namespace and endpoint prefix.
const EKS_PEER: &str = "eks";

/// The resource type an Amazon EKS cluster ARN addresses, which is what its resource field
/// names the cluster after (`cluster/<name>`).
const CLUSTER_RESOURCE_TYPE: &str = "cluster";

/// The Amazon EKS error code that answers "this principal is not admitted to that cluster":
/// EKS reports the `(cluster, access entry)` pair it was asked about as not found, which is
/// its answer both for a cluster the account does not have and for a cluster holding no entry
/// for the principal. Either way the role has no access EKS could report.
///
/// Anything else Amazon EKS answers is this emulator failing to ASK rather than EKS reporting
/// on the pair, so it grounds no refusal.
const NO_ACCESS_CODE: &str = "ResourceNotFoundException";

/// The sentence a create naming a cluster the invoker role cannot reach is refused with.
///
/// Fixed text for this error class around ONE variable part: the cluster, named by the
/// `clusterArn` the request's `resourceConfiguration.eks` carried, verbatim.
pub fn cluster_access_denied_message(cluster_arn: &str) -> String {
    format!("The invoker role does not have access to the EKS cluster: {cluster_arn}")
}

/// The cluster `configuration` would discover from, for the one member that names one.
///
/// The union carries exactly one member ("Provide exactly one field"), and only `eks` names a
/// cluster — the same reading of that member [`super::InputSourceRecord::source_type`] takes
/// to report the source's type.
pub fn discovered_cluster_arn(configuration: &ResourceConfiguration) -> Option<&str> {
    match configuration {
        ResourceConfiguration::Eks(source) => Some(source.cluster_arn.as_str()),
        _ => None,
    }
}

/// The refusal a create whose `configuration` names an Amazon EKS cluster the invoker role is
/// not admitted to is answered with, or `None` when nothing of the kind is shown — which
/// covers every unjudged case the module docs list.
///
/// `invoker_role_name` is the service's `permissionModel.invokerRoleName`, read from the
/// stored service before this call so no store guard is held across the hop.
pub async fn cluster_access_refusal<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
    configuration: &ResourceConfiguration,
    invoker_role_name: Option<&str>,
) -> Option<AccessDeniedException> {
    let cluster_arn = discovered_cluster_arn(configuration)?;
    // The access judged is the INVOKER ROLE's, so a service naming none leaves nothing to
    // judge — there is no principal Amazon EKS could be asked about.
    let principal_arn = super::invoker_role_principal_arn(engine, invoker_role_name?);
    reachable_cluster(ctx, cluster_arn, &principal_arn)
        .await
        .is_some_and(|reachable| !reachable)
        .then(|| AccessDeniedException {
            message: cluster_access_denied_message(cluster_arn),
        })
}

/// Whether Amazon EKS admits `principal_arn` to the cluster `cluster_arn` names, and `None`
/// where Amazon EKS was not ASKED or did not report on the pair.
///
/// The cluster is asked about in the Region its OWN ARN names: a cluster name identifies a
/// cluster within one Region, and the ARN is the cluster's address, so that is the endpoint
/// that can answer for it. The Region is read as a Region LABEL by the tree's one reading of
/// an ARN, because it comes from a caller-supplied value and ends up in an endpoint URL's
/// authority.
async fn reachable_cluster(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    cluster_arn: &str,
    principal_arn: &str,
) -> Option<bool> {
    let (Some(region), Some(name)) = (
        ::service_common::arn::region_of(cluster_arn, EKS_PEER),
        ::service_common::arn::resource_id_of_type(cluster_arn, CLUSTER_RESOURCE_TYPE),
    ) else {
        ::tracing::warn!(
            "the cluster an input source named carries no Region label and cluster name, so \
             Amazon EKS cannot be asked"
        );
        return None;
    };
    if name.is_empty() {
        return None;
    }

    let error = match eks_client(ctx, region)
        .describe_access_entry()
        .cluster_name(name)
        .principal_arn(principal_arn)
        .send()
        .await
    {
        // Amazon EKS reported the access entry: the cluster is one the account has and the
        // invoker role is admitted to it.
        Ok(_) => return Some(true),
        Err(error) => error,
    };

    let service_error = error.as_service_error();
    let code = service_error
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    if code == NO_ACCESS_CODE {
        return Some(false);
    }
    // Anything else is this emulator failing to ask, or Amazon EKS reporting on something
    // other than whether the role is admitted (a cluster keeping no access entries at all,
    // one it does not manage) — neither of which says the role has no access.
    ::tracing::warn!(
        %region,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
        "whether the invoker role reaches the cluster an input source named could not be \
         resolved against Amazon EKS"
    );
    None
}

/// An Amazon EKS client for `region` over the in-process callback into this same emulator.
///
/// NOTHING here opens a socket or leaves the host: the transport is the callback, the
/// framework's seam into this same emulator, so the read is served by the router that serves a
/// client's own call and the host in `endpoint_url` is only how the SDK addresses it. The
/// credentials are the emulator's own, so the caller's `Authorization` header is never
/// forwarded. The transport is in-process, so retries, timeouts, stalled-stream protection and
/// identity caching — each of which needs a sleep implementation this client is not given —
/// are disabled.
fn eks_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_eks::Client {
    let config = ::aws_sdk_eks::Config::builder()
        .behavior_version(::aws_sdk_eks::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_eks::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://{EKS_PEER}.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_eks::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_eks::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_eks::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_eks::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_eks::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{EksSource, ResourceTag};

    /// RULE: the refusal's sentence is fixed text around the `clusterArn` the request sent,
    /// whichever partition, Region, account and cluster name that ARN carries.
    #[test]
    fn the_refusal_names_the_cluster_the_request_sent() {
        for (case, cluster_arn) in [
            (
                "a cluster of this emulator's account",
                "arn:aws:eks:us-east-1:000000000000:cluster/checkout",
            ),
            (
                "another Region and account",
                "arn:aws:eks:eu-central-1:123456789012:cluster/orders",
            ),
            (
                "another partition",
                "arn:aws-us-gov:eks:us-gov-west-1:210987654321:cluster/tier-1",
            ),
        ] {
            let message = cluster_access_denied_message(cluster_arn);
            assert_eq!(
                message,
                format!(
                    "The invoker role does not have access to the EKS cluster: {cluster_arn}"
                ),
                "case {case:?}: unexpected wording {message:?}"
            );
        }
    }

    /// RULE: exactly the `eks` member of a `ResourceConfiguration` names a cluster; every
    /// other member names resources no cluster is asked about.
    #[test]
    fn only_the_eks_member_names_a_cluster() {
        let cluster_arn = "arn:aws:eks:us-west-2:000000000000:cluster/orders";
        let rows: [(&str, ResourceConfiguration, Option<&str>); 5] = [
            (
                "an EKS source",
                ResourceConfiguration::Eks(EksSource {
                    cluster_arn: cluster_arn.to_string(),
                    namespaces: vec!["default".to_string()],
                    label_selector: None,
                }),
                Some(cluster_arn),
            ),
            (
                "a CloudFormation stack",
                ResourceConfiguration::cfnStackArn(
                    "arn:aws:cloudformation:us-west-2:000000000000:stack/checkout/1".to_string(),
                ),
                None,
            ),
            (
                "resource tags",
                ResourceConfiguration::resourceTags(vec![ResourceTag {
                    key: "tier".to_string(),
                    values: vec!["web".to_string()],
                }]),
                None,
            ),
            (
                "a Terraform state file",
                ResourceConfiguration::tfStateFileUrl(
                    "s3://states/checkout.tfstate".to_string(),
                ),
                None,
            ),
            (
                "a design file",
                ResourceConfiguration::designFileS3Url("s3://designs/checkout.json".to_string()),
                None,
            ),
        ];
        for (case, configuration, expected) in rows {
            let named = discovered_cluster_arn(&configuration);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
