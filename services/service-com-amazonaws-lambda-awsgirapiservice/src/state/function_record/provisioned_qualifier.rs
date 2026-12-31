// SPDX-License-Identifier: CC0-1.0

//! WHICH qualifier of a function may carry a provisioned concurrency allocation.
//!
//! "Adds a provisioned concurrency configuration to a function's alias or version"
//! (`smithy_query(query="operation",operation="PutProvisionedConcurrencyConfig")`), and what
//! is allocated is "the amount of provisioned concurrency to allocate for the version or
//! alias" — initialised execution environments of ONE version, kept warm for whatever
//! invocation arrives next. So the capacity belongs to the VERSION the qualifier resolves to
//! rather than to the label the call addressed, and two facts about the function follow, each
//! a refusal AWS answers rather than a configuration it stores.
//!
//! # One version carries one allocation
//!
//! An alias is "a pointer to a function version" (`CreateAlias`), so an alias and the version
//! it invokes name the SAME environments: provisioning both would commit (and charge for) the
//! same version's capacity twice, and the reads would then report two allocations for one set
//! of environments. A call that would add the second of the two is refused as the CONFLICT
//! with what that version already carries that it is — the modelled `ResourceConflictException`
//! (409, "the resource already exists, or another operation is in progress") — in AWS's own
//! sentence for the side the call came from: a VERSION an alias already provisions, and an
//! ALIAS to a version that is already provisioned
//! ([`FunctionRecord::overlapping_provisioned_concurrency_refusal`]).
//!
//! # A weighted alias carries none
//!
//! "You can also map an alias to split invocation requests between two versions. Use the
//! `RoutingConfig` parameter to specify a second version and the percentage of invocation
//! requests that it receives" (`CreateAlias`). Such an alias names no single version's
//! environments, so there is no one version whose capacity an allocation on it could keep
//! warm, and AWS refuses the call with the modelled `InvalidParameterValueException` (400) in
//! its own sentence for that configuration ([`WEIGHTED_ALIAS_PROVISIONED_MESSAGE`]) rather than
//! reporting capacity as provisioned for an alias that routes across two versions
//! ([`FunctionRecord::weighted_alias_provisioned_refusal`]).
//!
//! Both are facts about the FUNCTION's own record rather than about any value the request
//! carries, so both are read here, off that record, and the one operation that would store
//! such a configuration asks them. Each sentence is AWS's own fixed text for its error class,
//! carrying nothing of the request: what is refused is the shape of the configuration the
//! function already has rather than any value this call sent.
//!
//! RECORDED behaviour: corpus `simparity-behavioral-aws-v1`, the three units
//! `lambda.provisioned-concurrency-on-a-version-its-alias-already-provisions-rejected`,
//! `lambda.provisioned-concurrency-on-an-alias-to-an-already-provisioned-version-rejected` and
//! `lambda.provisioned-concurrency-on-a-weighted-alias-rejected`, each of which names the
//! error class and the whole sentence AWS answers it with.

use super::FunctionRecord;

impl FunctionRecord {
    /// The refusal a provisioned concurrency configuration on `qualifier` owes because that
    /// qualifier is an alias that SPLITS its invocations between versions, and `None` for
    /// every qualifier that names one version's environments — a version, the unpublished
    /// configuration, an alias with no routing configuration, and a qualifier this function
    /// does not have (which the caller is refused for as the absent resource it is).
    ///
    /// A READ of the record: it decides, and changes nothing.
    #[must_use]
    pub fn weighted_alias_provisioned_refusal(&self, qualifier: &str) -> Option<String> {
        let alias = self.aliases.get(qualifier)?;
        (!alias.additional_version_weights.is_empty())
            .then(|| WEIGHTED_ALIAS_PROVISIONED_MESSAGE.to_string())
    }

    /// The refusal a provisioned concurrency configuration on `qualifier` owes because the
    /// version it resolves to is ALREADY provisioned through another qualifier, and `None`
    /// when that version carries no allocation but this one's.
    ///
    /// The addressed qualifier's own allocation is what this call REPLACES, so it is never the
    /// conflict; every other qualifier that holds one is resolved to the version it names
    /// ([`FunctionRecord::resolved_version`]), and an allocation on the same version is the
    /// overlap. WHICH sentence states it is decided by the side the call came from: an alias
    /// addressed on top of a provisioned version
    /// ([`ALIAS_ON_PROVISIONED_VERSION_MESSAGE`]), and a version an alias already provisions
    /// ([`VERSION_POINTED_BY_PROVISIONED_ALIAS_MESSAGE`]) — which is the only other way one
    /// version is reached twice, since a version is addressed under one label.
    ///
    /// A READ of the record: it decides, and changes nothing.
    #[must_use]
    pub fn overlapping_provisioned_concurrency_refusal(&self, qualifier: &str) -> Option<String> {
        let version = self.resolved_version(qualifier)?;
        let overlaps = self.provisioned_concurrency_configs.keys().any(|held| {
            held.as_str() != qualifier
                && self.resolved_version(held).as_deref() == Some(version.as_str())
        });
        if !overlaps {
            return None;
        }
        Some(
            if self.aliases.contains_key(qualifier) {
                ALIAS_ON_PROVISIONED_VERSION_MESSAGE
            } else {
                VERSION_POINTED_BY_PROVISIONED_ALIAS_MESSAGE
            }
            .to_string(),
        )
    }
}

/// AWS's sentence for a provisioned concurrency configuration on a WEIGHTED alias: that an
/// alias which shifts traffic carries none.
///
/// Fixed text throughout, as AWS words this refusal — the alias the call addressed is the
/// resource the request already names, so nothing of it is quoted back.
pub const WEIGHTED_ALIAS_PROVISIONED_MESSAGE: &str =
    "Alias with weights can not be used with Provisioned Concurrency";

/// AWS's sentence for a provisioned concurrency configuration on an ALIAS whose version is
/// already provisioned: that an alias is not the way to configure a version that already has
/// an allocation.
///
/// Fixed text throughout, as AWS words this refusal.
pub const ALIAS_ON_PROVISIONED_VERSION_MESSAGE: &str = "Alias can't be used for Provisioned \
     Concurrency configuration on an already Provisioned version";

/// AWS's sentence for a provisioned concurrency configuration on a VERSION an alias already
/// provisions: that the version is reached by an alias which holds the allocation.
///
/// Fixed text throughout, as AWS words this refusal.
pub const VERSION_POINTED_BY_PROVISIONED_ALIAS_MESSAGE: &str =
    "Version is pointed by a Provisioned Concurrency alias";

