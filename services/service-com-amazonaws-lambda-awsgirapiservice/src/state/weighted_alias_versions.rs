// SPDX-License-Identifier: CC0-1.0

//! The routing configuration an alias SPLITS its invocations by: the rules its own shape is
//! read under, and what the two versions it spans have to agree on.
//!
//! "You can also map an alias to split invocation requests between two versions. Use the
//! `RoutingConfig` parameter to specify a second version and the percentage of invocation
//! requests that it receives" (`CreateAlias`). The alias is ONE identity to the clients that
//! invoke it, so a setting that decides how an invocation is CARRIED OUT — which principal
//! the run acts as, where a failed asynchronous event is written — cannot differ between the
//! two versions: an invocation would otherwise be carried out one way or the other depending
//! on how the draw happened to fall, which is a difference the caller of the alias can
//! neither see nor control.
//!
//! So the versions a routing configuration spans are held to AWS's documented criteria for a
//! weighted alias: both are published versions, and they carry the same execution role and
//! the same dead-letter configuration — a target on one side and none on the other being a
//! difference like any other. Each criterion is one sentence of fixed text, because what the
//! caller has to do about it is the same whatever the two versions carried.
//!
//! Two of those criteria are decided by the configuration ALONE — the version the alias
//! invokes, and how many second versions the weights name — so they need no version resolved
//! against the function and are read ahead of every one that does
//! ([`routing_configuration_refusal`]); the rest compare the two versions' stored
//! configurations ([`weighted_versions_refusal`]).
//!
//! The reading is shared by every operation that takes a `RoutingConfig` (`CreateAlias`,
//! `UpdateAlias`), so one condition has one wording wherever it is reached.

use super::FunctionRecord;

/// The sentence refusing a routing configuration that is not one an alias could route
/// invocations by WHATEVER the function holds — `None` for one that has to be read against
/// the function's versions before anything more can be said about it.
///
/// `primary` is the version the alias invokes once the call is applied and
/// `additional_versions` is how many second versions its weights name, which are the only two
/// values these criteria are about: an alias that splits nothing is unconstrained by either,
/// an alias that invokes the unpublished version may split nothing at all (its code and
/// configuration keep changing under the weights), and an alias that splits its invocations
/// does so between the version it invokes and ONE other.
///
/// The two are read in that order, so a configuration breaking both is refused for the
/// version it invokes rather than for the length of its weight list: a caller that shortens
/// the list would otherwise be refused again for the rule it was never told about.
#[must_use]
pub fn routing_configuration_refusal(primary: &str, additional_versions: usize) -> Option<String> {
    if additional_versions == 0 {
        return None;
    }
    if primary == super::VERSION_LATEST {
        return Some(super::WEIGHTED_ALIAS_ON_UNPUBLISHED_MESSAGE.to_string());
    }
    if additional_versions > super::MAX_ALIAS_ADDITIONAL_VERSIONS {
        return Some(super::TOO_MANY_ADDITIONAL_VERSIONS_MESSAGE.to_string());
    }
    None
}

/// The refusal a `RoutingConfig` whose versions do not share one execution role gets.
///
/// Fixed text as AWS words it: the versions the request specified, and the requirement they
/// broke.
pub const WEIGHTED_ALIAS_ROLE_MISMATCH_MESSAGE: &str =
    "Specified versions must be associated with the same execution role";

/// The refusal a `RoutingConfig` whose versions do not share one dead-letter configuration
/// gets.
///
/// Fixed text as AWS words it, in the shape of its sibling above and for the same reason: one
/// routing configuration is judged against several criteria, each of them about the PAIR of
/// versions the request named, and the caller acts on any of them by making the two agree — so
/// nothing of either value belongs in the sentence. What the sentence NAMES is the dead-letter
/// TARGET (`DeadLetterConfig$TargetArn`, "The Amazon Resource Name (ARN) of an Amazon SQS queue
/// or Amazon SNS topic"), because that is the part of the configuration the two versions have
/// to agree on.
pub const WEIGHTED_ALIAS_DEAD_LETTER_MISMATCH_MESSAGE: &str =
    "Specified versions must be configured with the same DLQ target";

/// The sentence refusing an alias that would split its invocations between `primary` and
/// `additional` — `None` when the two versions agree on everything such an alias requires,
/// and for a version this store holds no configuration for, which the caller has already
/// refused as a version the function does not have.
///
/// The criteria are read in the order they are stated, so a pair differing in more than one
/// of them is refused on the first: each sentence names one requirement, and a caller that
/// fixes it asks again.
#[must_use]
pub fn weighted_versions_refusal(
    record: &FunctionRecord,
    primary: &str,
    additional: &str,
) -> Option<String> {
    let primary_config = record.config_of(primary)?;
    let additional_config = record.config_of(additional)?;
    // A function RUNS AS the execution role its configuration names
    // (`FunctionConfiguration$Role`), so two versions under one alias that name different
    // roles would give that one identifier two sets of permissions, chosen by how an
    // invocation happened to be routed.
    if primary_config.role != additional_config.role {
        return Some(WEIGHTED_ALIAS_ROLE_MISMATCH_MESSAGE.to_string());
    }
    // The dead-letter configuration is where an asynchronous invocation's event goes when
    // every attempt at it failed ("the queue or topic where Lambda sends asynchronous events
    // when they fail processing"), so two versions naming different targets — or one naming a
    // target and the other none — would send one alias's failed events to two places.
    if dead_letter_target(primary_config) != dead_letter_target(additional_config) {
        return Some(WEIGHTED_ALIAS_DEAD_LETTER_MISMATCH_MESSAGE.to_string());
    }
    None
}

/// The dead-letter target one version is configured with, as the comparison above reads it:
/// the ARN the configuration names, and nothing for a version carrying no configuration or
/// an empty target — the one `TargetArn` value that names no resource, which is how a
/// configuration is CLEARED, so a version cleared of its target and one that never had one
/// are the same configuration.
fn dead_letter_target(config: &super::FunctionConfig) -> Option<&str> {
    config
        .dead_letter_config
        .as_ref()
        .and_then(|dead_letter| dead_letter.target_arn.as_deref())
        .filter(|target| !target.is_empty())
}
