// SPDX-License-Identifier: CC0-1.0

//! What an inventory analysis reads out of THIS service's store, taken by value.
//!
//! Every recommendation this service computes from another service's inventory needs two
//! things: what Compute Optimizer itself holds for the account (its enrollment, the
//! recommendation preferences in force for a resource, and the analyses this store was built
//! with) and what the service that OWNS the resource holds for it. The second is read under
//! that service's own lock, so the first is COPIED OUT of this service's store under this
//! service's lock alone and the lock is released before any other store is locked: an analysis
//! takes [`AnalysisInputs`] by reference and can therefore hold no lock of this service's store
//! at all.
//!
//! ## Lock order
//!
//! This service's store is locked, the inputs an analysis reads are TAKEN out of it, and the
//! lock is released before the inventory of the service that owns the resources is locked: the
//! two locks are never held at once, and no other service reaches into this one, so the two
//! cannot deadlock. The same discipline the export of an analysis follows with the object store
//! ([`super::export`]) and the enrollment reader with the organization roster
//! ([`super::organization_membership`]).
//!
//! What is copied is bounded by what this store can hold — at most
//! [`MAX_PREFERENCE_RECORDS`] preference records beside the analyses the store was built
//! with — so the copy behind one read is bounded by a number THIS service states rather than
//! by anything a caller sends.

use super::*;

/// The inputs an inventory analysis reads out of this service's store, copied under this
/// service's lock so the analysis itself holds none ([`AnalysisInputs::snapshot`]).
///
/// Holds the readings an analysis of another service's inventory asks this store for, and
/// nothing a reporting read may write: the account's enrollment (which gates every analysis),
/// the stored recommendation preferences (which decide what a recommendation is generated
/// under), and the analyses this store was built with that a sweep reports beside the live
/// inventory. The records only one of this service's OWN surfaces reads — the export jobs it
/// creates and the member-account enrollment it writes — are no input of an analysis and are
/// not copied.
#[derive(Debug, Clone)]
pub struct AnalysisInputs {
    /// The account's enrollment record: the gate every analysis of this service applies
    /// ([`Enrollment::analysis_visible`]) and the instant every reader reports its refresh
    /// from ([`Enrollment::last_analysis_refresh`]).
    pub enrollment: Enrollment,
    /// Every stored recommendation preference, by key, as
    /// [`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::preferences`] holds them —
    /// the records this service's ONE preference resolution walks.
    preferences: BTreeMap<PreferenceKey, PreferenceRecord>,
    /// The findings-catalog rows this store holds, in catalog order.
    analysed_resources: Vec<AnalysedResource>,
    /// The idle resource analyses this store was built with, in record order.
    idle_recommendations: Vec<IdleResourceAnalysis>,
}

impl AnalysisInputs {
    /// Copy out of `store` what an analysis reads, so the caller can release this service's
    /// lock before it locks the inventory of the service that owns the resources.
    pub fn snapshot(store: &ComAmazonawsComputeoptimizerComputeoptimizerserviceState) -> Self {
        Self {
            enrollment: store.enrollment.clone(),
            preferences: store.preferences.clone(),
            analysed_resources: store.analysed_resources.clone(),
            idle_recommendations: store
                .idle_recommendations
                .iter_in_order()
                .cloned()
                .collect(),
        }
    }

    /// The stored records that apply to one resource of `resource_type` owned by
    /// `account_id`, MOST SPECIFIC FIRST — the resolution the store itself performs
    /// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::records_applying_to_resource`]),
    /// over the records copied out of it.
    pub fn records_applying_to_resource(
        &self,
        resource_arn: &str,
        resource_type: &str,
        account_id: &str,
    ) -> Vec<&PreferenceRecord> {
        records_applying_to_resource_in(&self.preferences, resource_arn, resource_type, account_id)
    }

    /// The stored records that apply to a resource of `resource_type` owned by `account_id`
    /// over the ACCOUNT and ORGANIZATION levels alone, MOST SPECIFIC FIRST
    /// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::records_for_account`]).
    pub fn records_for_account(
        &self,
        resource_type: &str,
        account_id: &str,
    ) -> Vec<&PreferenceRecord> {
        records_for_account_in(&self.preferences, resource_type, account_id)
    }

    /// The preferences in force for one resource of `resource_type` owned by `account_id`:
    /// this service's ONE resolution
    /// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::effective_preferences_for`]),
    /// so what an analysis is generated under is what a read of the same resource's
    /// preferences reports.
    pub fn effective_preferences_for(
        &self,
        resource_arn: &str,
        resource_type: &str,
        account_id: &str,
    ) -> EffectivePreferences {
        effective_preferences_in(&self.preferences, resource_arn, resource_type, account_id)
    }

    /// The look-back period in force for one resource — the resource `resource_arn` names, of
    /// `resource_type`, owned by `account_id`
    /// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::effective_look_back_period`],
    /// the same reading of the ONE resolution).
    pub fn effective_look_back_period(
        &self,
        resource_arn: &str,
        resource_type: &str,
        account_id: &str,
    ) -> String {
        self.effective_preferences_for(resource_arn, resource_type, account_id)
            .look_back_period
    }

    /// Whether the savings members net of Savings Plans and Reserved Instances discounts are
    /// reported for one resource
    /// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::reports_savings_after_discounts`]).
    pub fn reports_savings_after_discounts(
        &self,
        resource_arn: &str,
        resource_type: &str,
        account_id: &str,
    ) -> bool {
        self.effective_preferences_for(resource_arn, resource_type, account_id)
            .after_discounts()
    }

    /// The findings-catalog rows a caller can read, in catalog order
    /// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::visible_analysed_resources`],
    /// the same gate).
    pub fn visible_analysed_resources(&self) -> impl Iterator<Item = &AnalysedResource> {
        visible_if(self.enrollment.analysis_visible(), &self.analysed_resources).iter()
    }

    /// The idle resource analyses this store was built with that a caller can read, in record
    /// order
    /// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::visible_idle_recommendations`],
    /// the same gate).
    pub fn visible_idle_recommendations(&self) -> impl Iterator<Item = &IdleResourceAnalysis> {
        visible_if(
            self.enrollment.analysis_visible(),
            &self.idle_recommendations,
        )
        .iter()
    }
}

/// The analyses a caller can read out of `held`: all of them once the analysis this account's
/// enrollment started is due, and none before.
///
/// Compute Optimizer reports recommendations for an ENROLLED account only, and only once the
/// analysis that enrollment starts is due ([`ANALYSIS_DELAY`]), so an account that never opted
/// in, one that opted out and one that has just opted in all read the empty set rather than an
/// analysis nothing has produced yet. Stated once here so the store and the copy taken out of it
/// cannot drift on it.
pub(super) fn visible_if<T>(analysis_visible: bool, held: &[T]) -> &[T] {
    if analysis_visible {
        held
    } else {
        &[]
    }
}

/// The records of `preferences` that apply to one resource of `resource_type` owned by
/// `account_id`, MOST SPECIFIC FIRST, so a caller resolving an effective value takes the first
/// record that sets the field it wants.
///
/// The ONE walk of the stored preferences in this crate: the store performs it over the records
/// it holds and an analysis over the records copied out of it
/// ([`AnalysisInputs::records_applying_to_resource`]), so the two cannot disagree about the
/// precedence a preference resolves by.
pub(super) fn records_applying_to_resource_in<'a>(
    preferences: &'a BTreeMap<PreferenceKey, PreferenceRecord>,
    resource_arn: &str,
    resource_type: &str,
    account_id: &str,
) -> Vec<&'a PreferenceRecord> {
    let mut applicable: Vec<(u8, &PreferenceRecord)> = preferences
        .iter()
        .filter(|(key, _)| key.resource_type == resource_type)
        .filter_map(|(key, record)| {
            scope_precedence(key, resource_arn, account_id).map(|rank| (rank, record))
        })
        .collect();
    applicable.sort_by_key(|(rank, _)| *rank);
    applicable.into_iter().map(|(_, record)| record).collect()
}

/// The records of `preferences` that apply to a resource of `resource_type` owned by
/// `account_id` over the ACCOUNT and ORGANIZATION levels alone, MOST SPECIFIC FIRST — the walk
/// [`records_applying_to_resource_in`] performs for a preference whose own documentation names
/// no resource level (see [`account_scope_precedence`]).
pub(super) fn records_for_account_in<'a>(
    preferences: &'a BTreeMap<PreferenceKey, PreferenceRecord>,
    resource_type: &str,
    account_id: &str,
) -> Vec<&'a PreferenceRecord> {
    let mut applicable: Vec<(u8, &PreferenceRecord)> = preferences
        .iter()
        .filter(|(key, _)| key.resource_type == resource_type)
        .filter_map(|(key, record)| {
            account_scope_precedence(key, account_id).map(|rank| (rank, record))
        })
        .collect();
    applicable.sort_by_key(|(rank, _)| *rank);
    applicable.into_iter().map(|(_, record)| record).collect()
}

/// The preferences in force for one resource of `resource_type` owned by `account_id`, resolved
/// over `preferences`: the value from the most specific scope that sets each field, and the
/// service's documented default for every field no record sets — "considers all applicable
/// preferences that you might have set at the resource, account, and organization level", each
/// field independently, so a resource-level record that sets one preference still inherits the
/// rest.
///
/// A field whose own documentation names a NARROWER set of scope levels is resolved over those
/// levels only: `externalMetricsPreference` considers "the account and organization level", so
/// no `ResourceArn`-scoped record sets it.
///
/// The ONE resolution in this service, performed HERE: the store resolves it over the records it
/// holds ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::effective_preferences_for`])
/// and an analysis over the records copied out of it
/// ([`AnalysisInputs::effective_preferences_for`]), so `GetEffectiveRecommendationPreferences`
/// and every recommendation reader state the same preferences for one resource.
pub(super) fn effective_preferences_in(
    preferences: &BTreeMap<PreferenceKey, PreferenceRecord>,
    resource_arn: &str,
    resource_type: &str,
    account_id: &str,
) -> EffectivePreferences {
    let applicable =
        records_applying_to_resource_in(preferences, resource_arn, resource_type, account_id);
    let effective =
        |field: fn(&PreferenceRecord) -> bool| applicable.iter().copied().find(|record| field(record));
    // The records a preference whose own documentation names only the ACCOUNT and
    // ORGANIZATION levels resolves over, with no resource level in the walk at all
    // ([`records_for_account_in`]); the scope levels a preference considers are the ones that
    // preference's own documentation names, not the operation's.
    let account_and_organization = records_for_account_in(preferences, resource_type, account_id);
    let effective_account_level = |field: fn(&PreferenceRecord) -> bool| {
        account_and_organization
            .iter()
            .copied()
            .find(|record| field(record))
    };
    EffectivePreferences {
        enhanced_infrastructure_metrics: effective(|record| {
            record.enhanced_infrastructure_metrics.is_some()
        })
        .and_then(|record| record.enhanced_infrastructure_metrics.clone())
        .unwrap_or_else(|| DEFAULT_ENHANCED_INFRASTRUCTURE_METRICS.to_string()),
        inferred_workload_types: effective(|record| record.inferred_workload_types.is_some())
            .and_then(|record| record.inferred_workload_types.clone())
            .unwrap_or_else(|| INFERRED_WORKLOAD_TYPES_ACTIVE.to_string()),
        // "Considers all applicable preferences that you might have set at the account
        // and organization level" — the one preference of this resolution whose own
        // documentation leaves the resource level OUT, so a `ResourceArn`-scoped record
        // takes no part in resolving it and, where no account-level or
        // organization-level record sets it, nothing is in force to report ("if the
        // preference isn't applied to the recommendations already, then this object
        // doesn't appear in the response").
        external_metrics_preference: effective_account_level(|record| {
            record.external_metrics_preference.is_some()
        })
        .and_then(|record| record.external_metrics_preference.clone()),
        look_back_period: effective(|record| record.look_back_period.is_some())
            .and_then(|record| record.look_back_period.clone())
            .unwrap_or_else(|| DEFAULT_LOOK_BACK_PERIOD.to_string()),
        // "You can only set CPU and memory utilization preferences for the Amazon EC2
        // instance resource type", so for any other resource type there is no default
        // to report and the list is empty.
        utilization_preferences: effective(|record| !record.utilization_preferences.is_empty())
            .map(|record| record.utilization_preferences.clone())
            .unwrap_or_else(|| {
                if resource_type == RESOURCE_TYPE_EC2_INSTANCE {
                    default_utilization_preferences()
                } else {
                    Vec::new()
                }
            }),
        preferred_resources: effective(|record| !record.preferred_resources.is_empty())
            .map(|record| record.preferred_resources.clone())
            .unwrap_or_else(default_preferred_resources),
        savings_estimation_mode: effective(|record| record.savings_estimation_mode.is_some())
            .and_then(|record| record.savings_estimation_mode.clone()),
    }
}
