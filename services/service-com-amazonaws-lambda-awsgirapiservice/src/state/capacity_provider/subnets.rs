// SPDX-License-Identifier: CC0-1.0

//! Whether the NETWORK a capacity provider is created with is one Amazon EC2 holds.
//!
//! # The rule
//!
//! `CapacityProviderVpcConfig` is "VPC configuration that specifies the network settings for
//! compute instances managed by the capacity provider", whose `SubnetIds` are "a list of subnet
//! IDs where the capacity provider launches compute instances" and whose `SecurityGroupIds` "a
//! list of security group IDs that control network access for compute instances managed by the
//! capacity provider" (`smithy_query(query="shape", shape="CapacityProviderVpcConfig")`). Both
//! members are REQUIRED, and both name resources of another service: a subnet and a security
//! group are Amazon EC2's, never Lambda's. The provider LAUNCHES its compute in them
//! ([`super::instances`]), so a reference EC2 holds nothing for describes compute that could
//! never come up — and the create is refused before anything is persisted rather than leaving
//! behind a provider that reads healthy and can never hold a machine.
//!
//! The question is put to the service that OWNS those resources, the only way anything resolves
//! one: `ec2:DescribeSubnets` and `ec2:DescribeSecurityGroups` over this emulator's in-process
//! callback (`service_common::network` states that contract, and `kafka`'s
//! `src/state/network.rs` is the worked example of a service that only GATES on existence).
//!
//! NOTHING here opens a socket, resolves a host or reads an ambient credential: the transport is
//! `ctx.callback().http_client()` and the call is signed with the emulator's own credentials,
//! which are never returned or logged. Nothing is cached and nothing is written.
//!
//! # What the caller is told
//!
//! Lambda's OWN relayed sentence — the one its recording pins for a VPC placement whose
//! references Amazon EC2 would not resolve ([`crate::state::vpc_references::relayed_ec2_refusal`],
//! which states the wording and why nothing of it is written here):
//!
//! ```text
//! Error occurred while DescribeSubnets. EC2 Error Code: InvalidSubnetID.NotFound. \
//! EC2 Error Message: The subnet ID 'subnet-00000000000000000' does not exist
//! ```
//!
//! Fixed text apart from the three parts EC2 decides — the read Lambda made, the code EC2
//! answered and EC2's own sentence, whose only variable part is the OFFENDING id, which is the
//! one of the request EC2 reported no resource for. It is answered with the modelled
//! `InvalidParameterValueException` (HTTP 400), which is what makes a reference to a resource the
//! account does not have a permanent input error rather than something a client retries.
//!
//! Both halves come out of EC2's own answer, so nothing of the sentence is invented here and a
//! caller is told what a client calling EC2 directly would be told — which is also why the ids
//! are NAMED on each read rather than filtered for: EC2 refuses a read given an id of a resource
//! the account does not have, and that refusal is the sentence.
//!
//! # Nothing is refused on silence, and nothing is confirmed on it either
//!
//! A refusal is grounded in what EC2 ANSWERED. An emulator with no EC2 mounted to ask, a request
//! whose Region is no Region label and a read that could not be made establish NOTHING, so none
//! of them refuses a create — and none of them CONFIRMS one either
//! ([`PlacementResolution::Unknown`], which is what tells a provider whose compute could not be
//! launched because the inventory was unreachable from one whose placement EC2 confirmed and
//! whose launch still produced nothing). Each is reported at `warn`, because a deployment with
//! no EC2 to ask is one where this gate does not run.
//!
//! The two surfaces resolve the same fact out of the same inventory and so cannot disagree about
//! WHICH subnets the account has; they differ only in what an emulator with no EC2 mounted does,
//! which is the difference `service_common::network` draws between a service that PLACES the
//! resource (and so has nothing to place it in) and one that only GATES on existence.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
use ::smithy_server_runtime::OperationContext;

use crate::ops::types::CapacityProviderVpcConfig;
use crate::state::vpc_references::{
    relayed_ec2_refusal, DESCRIBE_SECURITY_GROUPS, DESCRIBE_SUBNETS,
};

/// The endpoint prefix the in-process channel resolves Amazon EC2 by.
const ENDPOINT_PREFIX: &str = "ec2";

/// The prefix of every EC2 error code that says a value names no subnet of the account:
/// `InvalidSubnetID.NotFound` for an id no subnet carries and `InvalidSubnetID.Malformed` for a
/// value that is no subnet id at all. Both say the same thing about a placement, and any OTHER
/// code is this emulator failing to ask rather than EC2 answering about the id.
const SUBNET_REFUSAL_PREFIX: &str = "InvalidSubnetID.";

/// The same for a security group: `InvalidGroup.NotFound` for an id no group carries and
/// `InvalidGroupId.Malformed` for a value that is no group id at all.
const SECURITY_GROUP_REFUSAL_PREFIX: &str = "InvalidGroup";

/// What Amazon EC2 answered about the network a capacity provider is created with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementResolution {
    /// EC2 reported a resource for every id the request named, so the provider's compute has
    /// somewhere to be launched.
    Resolved,
    /// EC2 holds none under at least one of them: Lambda refuses the create, in its own
    /// sentence.
    Refused(String),
    /// EC2 could not be asked at all, so nothing about the placement is known — the standing of
    /// a fact nobody answered, which grounds no refusal and confirms nothing.
    Unknown,
}

/// Resolve the VPC configuration `vpc_config` against the account's own Amazon EC2 inventory.
///
/// Asked in EC2's own order: the subnets the compute is launched IN before the groups that
/// compute comes up behind. The ids are taken as the DISTINCT ones each member names, bounded by
/// that member's own published ceiling, so neither the calls this makes nor the work under them
/// is sized by the body the request arrived in
/// ([`crate::state::vpc_interfaces::distinct_subnet_ids`]).
///
/// A READ: it decides, and changes nothing. The caller refuses with the modelled
/// `InvalidParameterValueException` and persists nothing, which is what makes the refusal and the
/// provider the only two outcomes of such a request. No store guard is held across the calls.
pub async fn resolve_capacity_provider_vpc_config(
    ctx: &OperationContext<'_>,
    region: &str,
    vpc_config: &CapacityProviderVpcConfig,
) -> PlacementResolution {
    let subnet_ids = crate::state::vpc_interfaces::distinct_subnet_ids(&vpc_config.subnet_ids);
    let group_ids =
        crate::state::vpc_interfaces::distinct_security_group_ids(&vpc_config.security_group_ids);
    if subnet_ids.is_empty() && group_ids.is_empty() {
        return PlacementResolution::Resolved;
    }
    let Some(endpoint) = peer_endpoint(region) else {
        return PlacementResolution::Unknown;
    };
    let client = client(ctx, region, &endpoint);
    if !subnet_ids.is_empty() {
        let answer = client
            .describe_subnets()
            .set_subnet_ids(Some(subnet_ids))
            .send()
            .await;
        match resolution_of(answer.err(), DESCRIBE_SUBNETS, SUBNET_REFUSAL_PREFIX) {
            PlacementResolution::Resolved => {}
            answered => return answered,
        }
    }
    if !group_ids.is_empty() {
        let answer = client
            .describe_security_groups()
            .set_group_ids(Some(group_ids))
            .send()
            .await;
        match resolution_of(
            answer.err(),
            DESCRIBE_SECURITY_GROUPS,
            SECURITY_GROUP_REFUSAL_PREFIX,
        ) {
            PlacementResolution::Resolved => {}
            answered => return answered,
        }
    }
    PlacementResolution::Resolved
}

/// What the error `error` that the EC2 read `call` answered with establishes about the ids the
/// request named.
///
/// Only EC2's own refusal of the id's KIND — a code starting with `prefix` — grounds a refusal,
/// and the sentence is then Lambda's relay of that answer; a read EC2 answered without an error
/// resolved every id it was given, because an EC2 describe that is given an id of a resource the
/// account does not have refuses the whole read. Every other answer, an unreachable EC2
/// included, is this emulator failing to ask.
fn resolution_of<E>(
    error: Option<
        ::aws_smithy_runtime_api::client::result::SdkError<
            E,
            ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
        >,
    >,
    call: &str,
    prefix: &str,
) -> PlacementResolution
where
    E: ::std::error::Error + ProvideErrorMetadata + ::std::fmt::Debug + 'static,
{
    let Some(error) = error else {
        return PlacementResolution::Resolved;
    };
    let service_error = error.as_service_error();
    let code = service_error
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    let message = service_error
        .and_then(ProvideErrorMetadata::message)
        .filter(|message| !message.is_empty());
    match message.filter(|_| code.starts_with(prefix)) {
        Some(message) => {
            PlacementResolution::Refused(relayed_ec2_refusal(call, code, message))
        }
        // Worth a warning for the reason the module docs give: a deployment with no EC2 to ask is
        // one where this gate does not run, and a create is refused on what EC2 answered rather
        // than on a read that failed.
        None => {
            ::tracing::warn!(
                call,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the network a capacity provider was created with could not be resolved against \
                 EC2"
            );
            PlacementResolution::Unknown
        }
    }
}

/// The endpoint the in-process callback reaches Amazon EC2 in `region` at, or `None` when
/// `region` is not a Region LABEL.
///
/// The Region a request is signed for is CALLER-SUPPLIED text, and here it ends up in an endpoint
/// URL's authority rather than in a response, so it is read as a Region label
/// (`service_common::arn::region_label`, the one place this tree states that grammar) instead of
/// being interpolated as given: a value carrying a host or path delimiter would name an authority
/// the caller chose rather than the peer service this emulator asks.
fn peer_endpoint(region: &str) -> Option<String> {
    let Some(region) = ::service_common::arn::region_label(region) else {
        ::tracing::warn!(
            "the request names no Region label, so EC2 cannot be asked about the network a \
             capacity provider was created with"
        );
        return None;
    };
    Some(format!("https://{ENDPOINT_PREFIX}.{region}.amazonaws.com"))
}

/// The Amazon EC2 client this service reads that service through: the AWS SDK driven over the
/// emulator's own in-process transport, signing in the emulator's name.
fn client(ctx: &OperationContext<'_>, region: &str, endpoint: &str) -> ::aws_sdk_ec2::Client {
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(endpoint)
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is not
        // given. The same goes for caching the identity: the credentials are handed over
        // directly.
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a read EC2 answered with no error resolved every id it was given; only EC2's own
    /// refusal of the id's kind refuses the create, and every other answer establishes nothing.
    #[test]
    fn only_ec2s_own_refusal_of_the_ids_kind_refuses_the_create() {
        /// The SDK error an EC2 answer of `code` and `message` arrives as.
        fn answered(
            code: &str,
            message: &str,
        ) -> Option<
            ::aws_smithy_runtime_api::client::result::SdkError<
                ::aws_sdk_ec2::operation::describe_subnets::DescribeSubnetsError,
                ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
            >,
        > {
            let metadata = ::aws_smithy_types::error::ErrorMetadata::builder()
                .code(code)
                .message(message)
                .build();
            Some(::aws_smithy_runtime_api::client::result::SdkError::service_error(
                ::aws_sdk_ec2::operation::describe_subnets::DescribeSubnetsError::generic(
                    metadata,
                ),
                ::aws_smithy_runtime_api::client::orchestrator::HttpResponse::new(
                    400.try_into().expect("a status code"),
                    ::aws_smithy_types::body::SdkBody::empty(),
                ),
            ))
        }

        let sentence = "The subnet ID 'subnet-00000000000000001' does not exist";
        // (case, what EC2 answered, what it establishes)
        let rows: Vec<(&str, _, PlacementResolution)> = vec![
            (
                "no error at all, so every id resolved",
                None,
                PlacementResolution::Resolved,
            ),
            (
                "EC2's own refusal of an id no subnet carries",
                answered("InvalidSubnetID.NotFound", sentence),
                PlacementResolution::Refused(relayed_ec2_refusal(
                    DESCRIBE_SUBNETS,
                    "InvalidSubnetID.NotFound",
                    sentence,
                )),
            ),
            (
                "EC2's own refusal of a value that is no subnet id",
                answered("InvalidSubnetID.Malformed", "Invalid id: \"nope\""),
                PlacementResolution::Refused(relayed_ec2_refusal(
                    DESCRIBE_SUBNETS,
                    "InvalidSubnetID.Malformed",
                    "Invalid id: \"nope\"",
                )),
            ),
            (
                "an answer about something else entirely",
                answered("RequestLimitExceeded", "Request limit exceeded."),
                PlacementResolution::Unknown,
            ),
            (
                "a refusal of the right kind carrying no sentence",
                answered("InvalidSubnetID.NotFound", ""),
                PlacementResolution::Unknown,
            ),
        ];
        for (case, error, expected) in rows {
            let resolved = resolution_of(error, DESCRIBE_SUBNETS, SUBNET_REFUSAL_PREFIX);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }
}
