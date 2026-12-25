// SPDX-License-Identifier: CC0-1.0

//! The hub V2 subscription: the "service resource" the V2 API family is enabled,
//! described and opted into features through.
//!
//! Security Hub's V2 API family is subscribed per account **and** Region, exactly as
//! the CSPM hub of [`super::Hub`] is: `EnableSecurityHubV2` "enables the service in
//! account for the current Amazon Web Services Region", `DescribeSecurityHubV2`
//! "returns details about the service resource in your account" and every V2
//! operation that needs a subscription answers the ARN of that one resource
//! (`smithy_query(query="operation",
//! operation="EnableSecurityHubV2,DescribeSecurityHubV2")`). The record below is
//! therefore keyed on the same [`super::HubKey`] the CSPM hub is, and holds what a
//! read of the subscription reports: the ARN, the instant it was created, the tags it
//! was created with, and the status of each opt-in feature.

use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::ops::types::{FeatureDetail, FEATURE_NAME_VALUES};

/// `SecurityHubPlan$SECURITYHUB`: "The standard Security Hub plan"
/// (`smithy_query(query="shape", shape="SecurityHubPlan")`).
pub const SECURITY_HUB_PLAN_STANDARD: &str = "SECURITYHUB";

/// `SecurityHubPlan$SECURITYHUB_ESSENTIALS`: "The Security Hub Essentials plan, which
/// includes opt-in capabilities you can use, such as network scanning
/// (`NETWORK_SCANNING`), that aren't available with the `SECURITYHUB` plan"
/// (`smithy_query(query="shape", shape="SecurityHubPlan")`).
pub const SECURITY_HUB_PLAN_ESSENTIALS: &str = "SECURITYHUB_ESSENTIALS";

/// The plan a subscription is created with when `EnableSecurityHubV2` names none: "If you
/// omit this parameter, the default is `SECURITYHUB_ESSENTIALS`"
/// (`smithy_query(query="doc", shape="EnableSecurityHubV2Request",
/// member="SecurityHubPlan")`).
pub const DEFAULT_SECURITY_HUB_PLAN: &str = SECURITY_HUB_PLAN_ESSENTIALS;

/// Whether `feature_name` is an opt-in capability the Essentials plan carries and the
/// standard plan does not.
///
/// The split is the model's own: the Essentials plan "includes opt-in capabilities you can
/// use, such as network scanning (`NETWORK_SCANNING`), that aren't available with the
/// `SECURITYHUB` plan" (`smithy_query(query="shape", shape="SecurityHubPlan")`), and
/// `FeatureName` — the set of opt-in features this service publishes — is exactly that
/// capability set (`smithy_query(query="shape", shape="FeatureName")`). So every published
/// opt-in feature needs the Essentials plan, and this answers off the published set rather
/// than off a second list written here.
#[must_use]
pub fn needs_the_essentials_plan(feature_name: &str) -> bool {
    FEATURE_NAME_VALUES.contains(&feature_name)
}

/// The resource part of a hub V2 ARN.
///
/// The ARN's resource TYPE is `hubv2`: the one place an Amazon Web Services document
/// in this checkout spells a Security Hub V2 resource ARN spells it that way —
/// "For Security Hub, use `arn:aws:securityhub:us-east-1:111122223333:hubv2/*`"
/// (`PutDeliverySource`'s `resourceArn`, `smithy_query(query="doc",
/// shape="PutDeliverySourceRequest", member="resourceArn",
/// model_path="services/service-com-amazonaws-cloudwatchlogs-logs-20140328/smithy-model/com-amazonaws-cloudwatchlogs-logs-20140328.json")`).
/// The name part is `default`, as the CSPM hub's [`super::HUB_RESOURCE`] is: the
/// account holds exactly one such resource per Region, so nothing distinguishes one
/// from another.
pub const HUB_V2_RESOURCE: &str = "hubv2/default";

/// `FeatureStatus$ENABLED`: the feature is turned on for the account in this Region
/// (`smithy_query(query="shape", shape="FeatureStatus")`).
pub const FEATURE_STATUS_ENABLED: &str = "ENABLED";

/// `FeatureStatus$DISABLED`: the feature is turned off — the status of every opt-in
/// feature nobody has opted into yet (`smithy_query(query="shape",
/// shape="FeatureStatus")`).
pub const FEATURE_STATUS_DISABLED: &str = "DISABLED";

/// One opt-in feature's current state, as the modelled `FeatureDetail` reports it.
#[derive(Debug, Clone)]
pub struct FeatureRecord {
    /// A `FeatureStatus`: whether the account has opted into the feature.
    pub feature_status: String,
    /// `FeatureDetail$UpdatedAt`: "The date and time when the feature status was last
    /// updated" — the instant the subscription was created until an opt-in operation
    /// moves the status.
    pub updated_at: ::aws_smithy_types::DateTime,
}

/// The hub V2 resource `EnableSecurityHubV2` creates and `DescribeSecurityHubV2`
/// reports.
#[derive(Debug, Clone)]
pub struct HubV2 {
    /// The ARN this subscription answers to, [`hub_v2_arn`] of its key.
    pub hub_v2_arn: String,
    /// `DescribeSecurityHubV2Response$SubscribedAt`, an `IsoString`: when the service
    /// was enabled in the account. Stable for the subscription's lifetime.
    pub subscribed_at: String,
    /// The tags `EnableSecurityHubV2`'s `Tags` carried.
    pub tags: HashMap<String, String>,
    /// `DescribeSecurityHubV2Response$SecurityHubPlan`: the Security Hub plan the account
    /// uses in this Region — the plan `EnableSecurityHubV2` subscribed it on until
    /// `UpdateSecurityHubV2` changes it.
    pub security_hub_plan: String,
    /// Every opt-in feature the model publishes, with the status it currently has for
    /// this account and Region. Ordered so one read never reports the map in a
    /// different order than the next.
    pub features: BTreeMap<String, FeatureRecord>,
}

/// `arn:aws:securityhub:<region>:<account>:hubv2/default` for a hub key.
pub fn hub_v2_arn(key: &HubKey) -> String {
    // `emulator_arn` stamps the canonical emulator account id; the key's account is
    // that same id, so the two cannot drift.
    ::engine::emulator_arn(ARN_NAMESPACE, &key.1, HUB_V2_RESOURCE)
}

/// The subscription `EnableSecurityHubV2` creates for `key` with `tags`, on `plan`.
///
/// Every opt-in feature the model declares (`FeatureName`, whose values the generated
/// [`FEATURE_NAME_VALUES`] carries) starts `DISABLED`: a feature is opt-in, so until
/// `EnableSecurityHubFeatureV2` turns one on its status was last set when the
/// subscription itself was created.
pub fn new_hub_v2(key: &HubKey, tags: HashMap<String, String>, plan: &str) -> HubV2 {
    let created = now_date_time();
    HubV2 {
        hub_v2_arn: hub_v2_arn(key),
        subscribed_at: created
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default(),
        tags,
        security_hub_plan: plan.to_string(),
        features: FEATURE_NAME_VALUES
            .iter()
            .map(|name| {
                (
                    (*name).to_string(),
                    FeatureRecord {
                        feature_status: FEATURE_STATUS_DISABLED.to_string(),
                        updated_at: created,
                    },
                )
            })
            .collect(),
    }
}

/// The one projection a read reports the subscription's features with, so every
/// operation that reports them describes the same stored state identically.
pub fn features_view(hub: &HubV2) -> HashMap<String, FeatureDetail> {
    hub.features
        .iter()
        .map(|(name, record)| {
            (
                name.clone(),
                FeatureDetail {
                    feature_status: Some(record.feature_status.clone()),
                    updated_at: Some(record.updated_at),
                },
            )
        })
        .collect()
}

/// Move `hub` onto `plan`, answering whether that CHANGED anything.
///
/// `UpdateSecurityHubV2` "is idempotent: if the account already uses the plan that you
/// specify, no change is made" (`smithy_query(query="doc",
/// shape="UpdateSecurityHubV2")`), so a call naming the plan the subscription already has
/// leaves the record exactly where it is — feature statuses and their `UpdatedAt`
/// included.
///
/// Moving ONTO the standard plan gives up the opt-in capabilities only the Essentials plan
/// carries, so the features that need it are turned off as part of the change: "When you
/// change the plan to `SECURITYHUB`, Security Hub disables these features first"
/// (`smithy_query(query="doc", shape="UpdateSecurityHubV2")`). The statuses are moved
/// through [`set_feature_status`], so a feature already off keeps the `UpdatedAt` it had.
pub fn set_security_hub_plan(hub: &mut HubV2, plan: &str) -> bool {
    if hub.security_hub_plan == plan {
        return false;
    }
    hub.security_hub_plan = plan.to_string();
    if plan == SECURITY_HUB_PLAN_STANDARD {
        let essentials_only: Vec<String> = hub
            .features
            .keys()
            .filter(|name| needs_the_essentials_plan(name))
            .cloned()
            .collect();
        for name in essentials_only {
            set_feature_status(hub, &name, FEATURE_STATUS_DISABLED);
        }
    }
    true
}

/// Set `feature_name`'s status on `hub` to `status`, answering whether that CHANGED
/// anything.
///
/// Both opt-in operations are documented idempotent — "The operation is idempotent.
/// If the feature is already enabled, no changes are made" (`smithy_query(query="doc",
/// shape="EnableSecurityHubFeatureV2")`, and the same sentence for the disable) — so a
/// call that asks for the status the feature already has leaves its `UpdatedAt` where
/// it is: that member reports when the status last changed, not when it was last
/// asked for.
pub fn set_feature_status(hub: &mut HubV2, feature_name: &str, status: &str) -> bool {
    let record = hub
        .features
        .entry(feature_name.to_string())
        .or_insert_with(|| FeatureRecord {
            feature_status: FEATURE_STATUS_DISABLED.to_string(),
            updated_at: now_date_time(),
        });
    if record.feature_status == status {
        return false;
    }
    record.feature_status = status.to_string();
    record.updated_at = now_date_time();
    true
}

/// How many distinct Regions this store holds a hub V2 subscription for.
///
/// The Region a subscription is filed under comes from the request's own SigV4
/// credential scope, which the caller chooses and nothing authenticates, so the
/// per-Region singleton above bounds this map only together with a cap on how many
/// Regions it holds subscriptions in at all. CHOSEN, not published: Amazon Web
/// Services operates on the order of thirty-odd commercial Regions, so a caller
/// enabling the service everywhere it exists stays far below this, while a caller
/// signing for invented Region names cannot grow the store without end.
pub const MAX_HUB_V2_REGIONS: usize = 64;

// The cap is a small finite figure and stays one: this fails to COMPILE otherwise, so a
// later edit cannot turn the bound into one a caller can fill the store under.
const _: () = assert!(MAX_HUB_V2_REGIONS <= 64);

/// The message `EnableSecurityHubV2` refuses a subscription with when it would be the
/// first in a Region past [`MAX_HUB_V2_REGIONS`]: the bound this emulator holds and
/// the Region that asked for one more.
pub fn hub_v2_region_ceiling_message(region: &str) -> String {
    format!(
        "this emulator holds hub V2 subscriptions in at most {MAX_HUB_V2_REGIONS} Regions at \
         once, and {region} would be one more"
    )
}

/// Whether a subscription for `key` would take this store past
/// [`MAX_HUB_V2_REGIONS`] — the one comparison the create makes before it inserts.
///
/// A Region the store already holds a subscription in needs no room for a further
/// one, so a repeated enable is never refused here. The account is the single
/// emulator account, so the number of subscriptions IS the number of Regions held.
pub fn hub_v2_region_ceiling_reached(
    store: &ComAmazonawsSecurityhubSecurityhubapiserviceState,
    key: &HubKey,
) -> bool {
    !store.hubs_v2.contains_key(key) && store.hubs_v2.len() >= MAX_HUB_V2_REGIONS
}

/// The message an operation whose own resource IS the subscription refuses a caller with
/// when the account holds none in the request's Region — the resource those operations
/// address, so its absence is the modelled `ResourceNotFoundException`, "The request was
/// rejected because we can't find the specified resource" (`smithy_query(query="operation",
/// operation="DescribeSecurityHubV2")`).
///
/// The `/hubv2` family alone: a read of the subscription, the plan update and the feature
/// opt-ins. An operation that addresses a resource INSIDE the subscription reads
/// [`hub_v2_not_enabled_message`] instead, because the resource it named is not what is
/// absent.
///
/// FIXED TEXT, with no variable part at all: the service states only the precondition
/// that failed, naming the resource those operations address. Neither the account nor
/// the Region is interpolated — Security Hub answers through per-Region endpoints, so the
/// Region a refusal is about is the endpoint the caller dialled rather than anything the
/// request stated, and the account is the one the request is signed for.
pub const HUB_V2_NOT_FOUND_MESSAGE: &str = "You are not subscribed to HubV2";

/// The message an operation that addresses a resource INSIDE the subscription refuses a
/// caller with when the account holds none in the request's Region: the operation is admitted
/// and the subscription its resource would live in is simply not there, which is "conflict
/// with the current state of the service resource" (`smithy_query(query="shape",
/// shape="ConflictException")`) rather than the absence of the resource the request named.
///
/// The account id is the one variable part, read from the request's own credentials as the
/// not-found sentence's is. The Region is NOT interpolated, for the reason stated on
/// [`HUB_V2_NOT_FOUND_MESSAGE`]: Security Hub answers through per-Region endpoints, so the
/// Region a refusal is about is the endpoint the caller dialled rather than anything the
/// request stated.
pub fn hub_v2_not_enabled_message(account_id: &str) -> String {
    format!("Security Hub V2 is not enabled for {account_id}")
}

/// The message `EnableSecurityHubV2` refuses a caller with when the account is already
/// subscribed in the request's Region on a plan other than the one the request names.
///
/// The documented rule is the sentence this states: "If Security Hub is already enabled
/// with a different plan, the request fails with a `ConflictException`. To change the plan
/// of an enabled account, use `UpdateSecurityHubV2`" (`smithy_query(query="doc",
/// shape="EnableSecurityHubV2Request", member="SecurityHubPlan")`). The variable parts are
/// the account the call is signed for and the plan the subscription actually holds — read
/// from the request and from the stored subscription, never from one recorded run.
pub fn hub_v2_plan_conflict_message(account_id: &str, enabled_plan: &str) -> String {
    format!(
        "Security Hub is already enabled with the {enabled_plan} plan for {account_id}. To \
         change the plan of an enabled account, use UpdateSecurityHubV2"
    )
}

/// The message a feature opt-in operation refuses an unknown `FeatureName` with: the
/// value the request carried, followed by the values `FeatureName` declares.
///
/// Reachable only on a protocol that does not refuse an unmodelled enum value at the
/// boundary; the published set is the model's own, never a hand-written list.
pub fn unknown_feature_message(feature_name: &str) -> String {
    format!(
        "Feature {feature_name} is not one of: {}",
        FEATURE_NAME_VALUES.join(", ")
    )
}
