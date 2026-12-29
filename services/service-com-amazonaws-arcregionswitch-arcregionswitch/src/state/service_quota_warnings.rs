// SPDX-License-Identifier: CC0-1.0

//! The SERVICE QUOTA WARNINGS a plan carries, as `ListServiceQuotaWarnings` reports them.
//!
//! A Region switch plan may have service quota checks turned on
//! (`Plan$serviceQuotaChecksEnabled`): "When enabled, Region switch compares the applied
//! service quota values across the plan's Amazon Web Services Regions and creates a warning
//! when a quota in one Region is lower than the value required for the matching resource in
//! another Region" — and, per `ServiceQuotaWarningSummary`, also "when it can't complete a
//! service quota check". A plan with the checks turned OFF is not checked at all, so it
//! carries no warning whatever its configuration says.
//!
//! Region switch runs those checks AS the plan's own `executionRole` — the same role its
//! executions act as — so a plan whose role does not resolve to a role of the account has
//! no identity the checks could be made with, and the check cannot be completed in either
//! of the plan's Regions. That is the one warning this emulator can establish from what it
//! holds, and the model gives it a status of its own: `insufficientPermissions`, "the plan's
//! execution role is missing a permission that service quota checks require"
//! (`smithy_query(query="shape", shape="ServiceQuotaWarningStatus",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
//! The role is read through the IAM service's OWN store, exactly as the plan's evaluation
//! reads it ([`super::execution_role`]), so creating the role clears the warning and
//! deleting it raises the same warning again on the next read.
//!
//! The model's other four statuses — `pending`, `denied`, `maxRegionSwitchRequestsExceeded`
//! and `maxAccountRequestsExceeded` — each describe a QUOTA INCREASE REQUEST Region switch
//! submitted for a shortfall, which is what their `requestId` and `caseId` name. This
//! emulator submits none (a reporting call mutates nothing, and no quota increase was ever
//! applied here), so it reports none of them: a `requestId` it does not hold would name a
//! request no `servicequotas:GetRequestedServiceQuotaChange` could ever resolve.
//!
//! LOCK ORDER: this service's own store is taken first and IAM's second, and the IAM guard
//! is never held while another store is taken.
//!
//! Nothing here is stored: the warnings are DERIVED from the plan store on each read, and
//! what one pass builds is bounded by that store's own ceiling — at most
//! [`super::MAX_PLANS`] plans, each covering the two Regions a plan covers (`RegionList` is
//! `@length(min: 2, max: 2)`) — so a caller cannot make one request allocate without limit.

use super::*;

use crate::ops::types::ServiceQuotaWarningSummary;

/// The `ServiceQuotaWarningStatus` of a warning Region switch raises because the plan's
/// execution role is missing a permission the service quota checks require, from the
/// model's `ServiceQuotaWarningStatus` enum.
pub const QUOTA_WARNING_INSUFFICIENT_PERMISSIONS: &str = "insufficientPermissions";

/// Every service quota warning the plans `selected` accepts carry, in plan-ARN order and,
/// within a plan, in ascending Region order — a stable order of a pair that identifies
/// each warning, so a pagination token can name the warning a page ended on.
///
/// `checked_at` is the instant the check this listing performs ran, which is what every
/// warning reports as its `lastCheckedAt`.
///
/// IAM's store is taken ONCE for the whole pass rather than once per plan, so a listing of
/// many plans still reads one consistent answer about which roles the account holds.
pub fn quota_warnings<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsArcregionswitchArcregionswitchState,
    selected: impl Fn(&StoredPlan) -> bool,
    checked_at: DateTime,
) -> Vec<ServiceQuotaWarningSummary> {
    let iam = ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(
        engine,
    );
    let iam = iam.as_ref().map(|state| state.lock());
    store
        .plans
        .values()
        .filter(|record| selected(record))
        .flat_map(|record| plan_quota_warnings(record, iam.as_deref(), checked_at))
        .collect()
}

/// The warnings one stored plan carries, with the IAM store its `executionRole` is resolved
/// against already locked — `None` for an engine carrying no IAM store, where no role can
/// exist and so nothing of the kind can be shown.
pub fn plan_quota_warnings(
    record: &StoredPlan,
    iam: Option<&execution_role::IamState>,
    checked_at: DateTime,
) -> Vec<ServiceQuotaWarningSummary> {
    // The checks are what produces a warning, so a plan they are off for carries none.
    if record.plan.service_quota_checks_enabled != Some(true) {
        return Vec::new();
    }
    let role = record.plan.execution_role.clone();
    let unresolvable = iam.is_some_and(|iam| execution_role::refusal(iam, &role).is_some());
    if !unresolvable {
        return Vec::new();
    }
    // The quotas of a Region are checked in that Region, so neither of the plan's Regions
    // could be checked. The Regions are reported in ascending order, whatever order the
    // plan lists them in, so the listing's order does not depend on how a plan was written.
    let mut regions: Vec<&String> = record.plan.regions.iter().collect();
    regions.sort();
    regions.dedup();
    regions
        .into_iter()
        .map(|region| ServiceQuotaWarningSummary {
            // The warning is about the plan, so it is reported for the account that owns
            // the plan rather than for whoever is reading it.
            account_id: record.plan.owner.clone(),
            quota_region: region.clone(),
            // No quota was reached: the check never ran, so there is no service, no quota
            // code and no quota name to report.
            service_code: None,
            quota_code: None,
            quota_name: None,
            status: QUOTA_WARNING_INSUFFICIENT_PERMISSIONS.to_string(),
            plan_arn: record.plan.arn.clone(),
            // No quota increase request was submitted for this plan, so there is neither a
            // request nor a support case to name (see the module docs).
            request_id: None,
            case_id: None,
            warning_message: Some(format!(
                "Region switch could not complete the service quota checks for this plan in \
                 {region}: it performs them as the plan's execution role {role}, and this \
                 account holds no role with that Amazon Resource Name."
            )),
            last_checked_at: Some(checked_at),
            // The warning is derived from the plan's current version, so the instant that
            // version was written is the instant this warning dates from — the same instant
            // the plan's evaluation stamps its own warnings with, and one that does not
            // move when the plan is read again.
            warning_created_at: record.plan.updated_at,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::Plan;

    /// A stored plan covering `regions`, performed as `execution_role`, with the service
    /// quota checks `checks_enabled`.
    fn stored(
        name: &str,
        regions: &[&str],
        execution_role: &str,
        checks_enabled: Option<bool>,
    ) -> StoredPlan {
        let mut plan = Plan {
            arn: plan_arn(name, 1),
            name: name.to_string(),
            owner: ::engine::emulator_account_id().to_string(),
            regions: regions.iter().map(|region| region.to_string()).collect(),
            recovery_approach: "activePassive".to_string(),
            execution_role: execution_role.to_string(),
            workflows: Vec::new(),
            updated_at: Some(DateTime::from_secs(1_700_000_000)),
            service_quota_checks_enabled: checks_enabled,
            ..Plan::default()
        };
        // The same materialisation every write performs, so a row carries the plan a
        // `CreatePlan` would have stored.
        materialise_plan_members(&mut plan);
        StoredPlan {
            plan,
            revision: 1,
            tags: BTreeMap::new(),
            executions: Vec::new(),
            active_execution: None,
        }
    }

    /// The ARN of a role of this account.
    fn role_arn(name: &str) -> String {
        format!("arn:aws:iam::{}:role/{name}", ::engine::emulator_account_id())
    }

    /// RULE: a plan with the checks enabled whose execution role the account does not hold
    /// carries one `insufficientPermissions` warning per Region it covers, in ascending
    /// Region order; a plan whose checks are off, or whose role resolves, carries none.
    #[test]
    fn a_plan_whose_role_does_not_resolve_cannot_be_checked() {
        let iam = execution_role::IamState::default();
        // (case, the plan, the Regions the warnings name)
        let rows: Vec<(&str, StoredPlan, Vec<&str>)> = vec![
            (
                "checks on, a role of this account the IAM store holds no role for",
                stored(
                    "checks-on",
                    &["us-west-2", "us-east-1"],
                    &role_arn("ArcRegionSwitchRole"),
                    Some(true),
                ),
                vec!["us-east-1", "us-west-2"],
            ),
            (
                "the same plan with the checks turned off",
                stored(
                    "checks-off",
                    &["us-west-2", "us-east-1"],
                    &role_arn("ArcRegionSwitchRole"),
                    Some(false),
                ),
                Vec::new(),
            ),
            (
                "checks on, between another pair of Regions",
                stored(
                    "checks-eu",
                    &["eu-west-1", "ap-southeast-2"],
                    &role_arn("Switcher"),
                    Some(true),
                ),
                vec!["ap-southeast-2", "eu-west-1"],
            ),
            (
                "checks on, a role of ANOTHER account, which this one does not hold",
                stored(
                    "checks-foreign",
                    &["us-east-1", "us-west-2"],
                    "arn:aws:iam::123456789012:role/ArcRegionSwitchRole",
                    Some(true),
                ),
                Vec::new(),
            ),
        ];
        let checked_at = DateTime::from_secs(1_700_000_500);
        for (case, record, expected) in &rows {
            let warnings = plan_quota_warnings(record, Some(&iam), checked_at);
            let regions: Vec<&str> = warnings
                .iter()
                .map(|warning| warning.quota_region.as_str())
                .collect();
            assert_eq!(
                regions, *expected,
                "case {case:?}: expected warnings for {expected:?}, got {warnings:?}"
            );
            for warning in &warnings {
                assert_eq!(
                    warning.status, QUOTA_WARNING_INSUFFICIENT_PERMISSIONS,
                    "case {case:?}: expected the documented status, got {warning:?}"
                );
                assert_eq!(
                    (warning.request_id.as_deref(), warning.case_id.as_deref()),
                    (None, None),
                    "case {case:?}: expected no quota increase request to be named, got \
                     {warning:?}"
                );
                assert_eq!(
                    warning.plan_arn, record.plan.arn,
                    "case {case:?}: expected the warning to name its plan, got {warning:?}"
                );
                assert_eq!(
                    warning.warning_created_at, record.plan.updated_at,
                    "case {case:?}: expected the warning dated from the plan's version, got \
                     {warning:?}"
                );
                assert_eq!(
                    warning.last_checked_at,
                    Some(checked_at),
                    "case {case:?}: expected the instant the check ran, got {warning:?}"
                );
            }
        }
    }

    /// RULE: nothing is flagged on evidence this emulator does not have — an engine with no
    /// IAM store cannot show that a role is missing.
    #[test]
    fn without_an_iam_store_nothing_is_flagged() {
        let record = stored(
            "no-iam",
            &["us-east-1", "us-west-2"],
            &role_arn("ArcRegionSwitchRole"),
            Some(true),
        );
        let warnings = plan_quota_warnings(&record, None, DateTime::from_secs(0));
        assert!(
            warnings.is_empty(),
            "case \"no IAM store\": expected no warning, got {warnings:?}"
        );
    }
}
