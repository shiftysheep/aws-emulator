// SPDX-License-Identifier: CC0-1.0

//! What the resources this account holds mean for a flat-rate plan: the allowances each
//! plan tier states, and the reasons the stored apps, environments and branches do not fit
//! a tier the account could change to.
//!
//! `ListPlanViolations` lists "the violations preventing an account to change flat rate
//! plans. An empty list means the account already fits the target plan"
//! (`smithy_query query="doc" shape="ListPlanViolations"`), so a violation is DERIVED from
//! the resources this store already holds: nothing about one is persisted, a request that
//! changes a resource changes what the next listing reports, and the listing itself changes
//! nothing.
//!
//! A tier states two kinds of allowance, and `ViolationCode`
//! (`smithy_query query="shape" shape="ViolationCode"`) names reasons of both kinds:
//!
//! * a CEILING on how many resources of a class the account may hold, reported with the
//!   breakdown the exceeded ceiling belongs to — `RegionLimits` is "the per-Region breakdown
//!   for a limit that the account exceeds under the target plan" and `AppLimits` "the
//!   per-app breakdown for a per-app limit that apps exceed under the target plan"
//!   (`smithy_query query="shape" shape="PlanViolation"`);
//! * a FEATURE the tier does or does not support, reported as `Resources`, "the resources
//!   the target plan does not support".
//!
//! `BRANCH_STORAGE_LIMIT` is the one code no violation here carries: it states how much
//! data an account's branches store, and this emulator holds no branch data at all
//! ([`super::branches`]), so there is no stored quantity to hold against a ceiling and
//! reporting one would be a number nothing measured.

use std::collections::BTreeMap;

use crate::ops::types::{AppLimit, PlanViolation, RegionLimit, ViolationResource};

use super::{App, ComAmazonawsAmplifygen3OmegaState, Environment};

/// `PlanTier`'s entry tier (`smithy_query query="shape" shape="PlanTier"`).
pub const PLAN_TIER_BASIC: &str = "BASIC";

/// `PlanTier`'s upper tier.
pub const PLAN_TIER_PRO: &str = "PRO";

/// `ViolationCode`'s value for more apps in a Region than the target plan allows.
pub const VIOLATION_CODE_APP_LIMIT: &str = "APP_LIMIT";

/// `ViolationCode`'s value for an app with more environments than the target plan allows.
pub const VIOLATION_CODE_ENVIRONMENT_LIMIT: &str = "ENVIRONMENT_LIMIT";

/// `ViolationCode`'s value for more apps with a backend in a Region than the target plan
/// allows.
pub const VIOLATION_CODE_BACKEND_LIMIT: &str = "BACKEND_LIMIT";

/// `ViolationCode`'s value for an app whose environments hold more branches than the target
/// plan allows.
pub const VIOLATION_CODE_BRANCH_LIMIT: &str = "BRANCH_LIMIT";

/// `ViolationCode`'s value for a branch storing more data than the target plan allows — the
/// one code this module never reports, see the module docs.
pub const VIOLATION_CODE_BRANCH_STORAGE_LIMIT: &str = "BRANCH_STORAGE_LIMIT";

/// `ViolationCode`'s value for a database that can scale past the target plan's capacity
/// ceiling.
pub const VIOLATION_CODE_DATABASE_MAX_CAPACITY_LIMIT: &str = "DATABASE_MAX_CAPACITY_LIMIT";

/// `ViolationCode`'s value for a database keeping automated backups longer than the target
/// plan allows.
pub const VIOLATION_CODE_DATABASE_BACKUP_RETENTION_LIMIT: &str =
    "DATABASE_BACKUP_RETENTION_LIMIT";

/// `ViolationCode`'s value for a gradual rollout under a target plan that serves every
/// deployment as a whole.
pub const VIOLATION_CODE_GRADUAL_DEPLOY: &str = "GRADUAL_DEPLOY";

/// `ViolationCode`'s value for VPC access through a network connector under a target plan
/// that does not reach a VPC.
pub const VIOLATION_CODE_VPC_BINDING: &str = "VPC_BINDING";

/// `ViolationCode`'s value for OpenID Connect sign-in under a target plan that does not
/// offer it.
pub const VIOLATION_CODE_OIDC: &str = "OIDC";

/// Every `ViolationCode` this model declares, in the order this service reports them, which
/// is the order the model declares them in
/// (`smithy_query query="shape" shape="ViolationCode"`) and the order a continuation token
/// resumes along. A test below holds this list to the generated value set, so a code the
/// model gains cannot go unranked.
///
/// A total order over the codes is what lets a page be resumed at all: a violation is
/// derived rather than stored, so a token names the CODE it stopped at and the next page is
/// every violation whose code comes later here — whatever the resources did in between.
pub const VIOLATION_CODES: &[&str] = &[
    VIOLATION_CODE_APP_LIMIT,
    VIOLATION_CODE_ENVIRONMENT_LIMIT,
    VIOLATION_CODE_BACKEND_LIMIT,
    VIOLATION_CODE_BRANCH_LIMIT,
    VIOLATION_CODE_BRANCH_STORAGE_LIMIT,
    VIOLATION_CODE_DATABASE_MAX_CAPACITY_LIMIT,
    VIOLATION_CODE_DATABASE_BACKUP_RETENTION_LIMIT,
    VIOLATION_CODE_GRADUAL_DEPLOY,
    VIOLATION_CODE_VPC_BINDING,
    VIOLATION_CODE_OIDC,
];

/// Where `code` falls in [`VIOLATION_CODES`], or `None` for a value that is no
/// `ViolationCode` of this model.
pub fn violation_code_rank(code: &str) -> Option<usize> {
    VIOLATION_CODES.iter().position(|known| *known == code)
}

/// The most violations one page may carry: `PlanViolationList`'s own `@length(max: 20)`
/// (`smithy_query query="operation" operation="ListPlanViolations"`), which bounds the
/// whole list and so every page of it.
pub const MAX_PLAN_VIOLATIONS: usize = 20;

/// The most Regions one violation breaks down to: `RegionLimitList`'s `@length(max: 50)`.
const MAX_REGION_LIMITS: usize = 50;

/// The most apps one violation breaks down to: `AppLimitList`'s `@length(max: 200)`.
const MAX_APP_LIMITS: usize = 200;

/// The most resources one violation names: `ViolationResourceList`'s `@length(max: 200)`.
const MAX_VIOLATION_RESOURCES: usize = 200;

/// What one plan tier allows: the ceiling it puts on each class of resource this store
/// holds, and whether it supports each feature an environment can be configured with.
///
/// The NUMBERS are CHOSEN, not AWS quotas: this model states that a tier HAS ceilings — "an
/// absent member uses the plan's default" and "a value above your plan's limit causes the
/// next deployment to fail" (`smithy_query query="shape" shape="DatabaseConfigRequest"`) —
/// and states no figure for any of them. What the operation is about is the SHAPE of the two
/// tiers, which these values keep: each ceiling sits inside what the request members
/// themselves admit, the entry tier admits strictly less of every class than the upper one,
/// and it supports none of the three features the upper one does. So an account grown under
/// one tier can fail to fit the other, and every violation an account raises is a
/// consequence of the resources it holds rather than of the tier it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanLimits {
    /// The most apps the account may hold in ONE Region.
    pub apps_per_region: usize,
    /// The most environments one app may hold.
    pub environments_per_app: usize,
    /// The most apps WITH A BACKEND the account may hold in one Region.
    pub backends_per_region: usize,
    /// The most branches the environments of one app may hold between them.
    pub branches_per_app: usize,
    /// The highest `MaxBackendCapacityUnits` an environment's database may scale to.
    pub database_max_backend_capacity_units: i32,
    /// The longest `BackupRetentionDays` an environment's database may keep backups for.
    pub database_backup_retention_days: i32,
    /// Whether an environment may roll a deployment out gradually.
    pub gradual_rollout: bool,
    /// Whether an environment may reach a VPC through a network connector.
    pub vpc_binding: bool,
    /// Whether an app may sign its users in through OpenID Connect.
    pub oidc: bool,
}

/// What [`PLAN_TIER_BASIC`] allows. See [`PlanLimits`] for why these figures are chosen.
const BASIC_PLAN_LIMITS: PlanLimits = PlanLimits {
    apps_per_region: 5,
    environments_per_app: 3,
    backends_per_region: 1,
    branches_per_app: 5,
    database_max_backend_capacity_units: 2,
    database_backup_retention_days: 7,
    gradual_rollout: false,
    vpc_binding: false,
    oidc: false,
};

/// What [`PLAN_TIER_PRO`] allows: more of every class than [`BASIC_PLAN_LIMITS`], and every
/// feature.
const PRO_PLAN_LIMITS: PlanLimits = PlanLimits {
    apps_per_region: 50,
    environments_per_app: 10,
    backends_per_region: 20,
    branches_per_app: 20,
    database_max_backend_capacity_units: 32,
    database_backup_retention_days: 30,
    gradual_rollout: true,
    vpc_binding: true,
    oidc: true,
};

/// What the plan tier `target_plan` allows, or `None` for a value that is no `PlanTier` of
/// this model.
///
/// Every value the model declares has a row, so the answer is `None` only for a value the
/// boundary validator would already have refused.
pub fn plan_limits(target_plan: &str) -> Option<PlanLimits> {
    match target_plan {
        PLAN_TIER_BASIC => Some(BASIC_PLAN_LIMITS),
        PLAN_TIER_PRO => Some(PRO_PLAN_LIMITS),
        _ => None,
    }
}

/// The `InternalServerException` sentence for a plan tier this emulator states no
/// allowances for.
pub fn plan_limits_unavailable_message(target_plan: &str) -> String {
    format!("This emulator states no plan limits for the {target_plan} plan.")
}

impl ComAmazonawsAmplifygen3OmegaState {
    /// Every reason the resources this store holds do not fit the `target_plan` tier whose
    /// allowances are `limits`, in [`VIOLATION_CODES`] order.
    ///
    /// Empty when the account already fits that tier, which is what an empty `Violations`
    /// list means. Nothing is written: each violation is counted off the stored apps,
    /// environments and branches at the instant it is asked for.
    pub fn plan_violations(&self, target_plan: &str, limits: &PlanLimits) -> Vec<PlanViolation> {
        let mut violations: Vec<PlanViolation> = Vec::new();

        // In [`VIOLATION_CODES`] order throughout, which is what a continuation token
        // resumes along. An app's Region is the one its ARN was minted in, so a per-Region
        // breakdown follows the resources rather than the Region this request is signed for.
        let region_counts = self.apps_per_region();
        if let Some(violation) = region_limit_violation(
            VIOLATION_CODE_APP_LIMIT,
            apps_over_the_plan_message(target_plan),
            &region_counts.apps,
            limits.apps_per_region,
        ) {
            violations.push(violation);
        }
        // Per-app ceilings: what each app holds, reported against the app's own ARN.
        if let Some(violation) = app_limit_violation(
            VIOLATION_CODE_ENVIRONMENT_LIMIT,
            environments_over_the_plan_message(target_plan),
            self.apps.values().map(|app| (app, app.environments.len())),
            limits.environments_per_app,
        ) {
            violations.push(violation);
        }
        if let Some(violation) = region_limit_violation(
            VIOLATION_CODE_BACKEND_LIMIT,
            backends_over_the_plan_message(target_plan),
            &region_counts.backends,
            limits.backends_per_region,
        ) {
            violations.push(violation);
        }
        if let Some(violation) = app_limit_violation(
            VIOLATION_CODE_BRANCH_LIMIT,
            branches_over_the_plan_message(target_plan),
            self.apps.values().map(|app| (app, branches_of(app))),
            limits.branches_per_app,
        ) {
            violations.push(violation);
        }

        // Per-environment settings held against the tier's own ceilings.
        if let Some(violation) = resource_violation(
            VIOLATION_CODE_DATABASE_MAX_CAPACITY_LIMIT,
            database_capacity_over_the_plan_message(
                target_plan,
                limits.database_max_backend_capacity_units,
            ),
            self.environments().filter(|environment| {
                database_setting(environment, |database| database.max_backend_capacity_units)
                    .is_some_and(|units| units > limits.database_max_backend_capacity_units)
            }),
        ) {
            violations.push(violation);
        }
        if let Some(violation) = resource_violation(
            VIOLATION_CODE_DATABASE_BACKUP_RETENTION_LIMIT,
            database_retention_over_the_plan_message(
                target_plan,
                limits.database_backup_retention_days,
            ),
            self.environments().filter(|environment| {
                database_setting(environment, |database| database.backup_retention_days)
                    .is_some_and(|days| days > limits.database_backup_retention_days)
            }),
        ) {
            violations.push(violation);
        }

        // Features: a resource configured with one the target plan does not support is a
        // resource that plan cannot serve.
        if !limits.gradual_rollout {
            if let Some(violation) = resource_violation(
                VIOLATION_CODE_GRADUAL_DEPLOY,
                gradual_rollout_unsupported_message(target_plan),
                self.environments().filter(|environment| {
                    rolls_out_gradually(environment)
                }),
            ) {
                violations.push(violation);
            }
        }
        if !limits.vpc_binding {
            if let Some(violation) = resource_violation(
                VIOLATION_CODE_VPC_BINDING,
                vpc_binding_unsupported_message(target_plan),
                self.environments().filter(|environment| {
                    environment.network_config.build_network_connector_arn.is_some()
                        || environment
                            .network_config
                            .compute_network_connector_arn
                            .is_some()
                }),
            ) {
                violations.push(violation);
            }
        }
        if !limits.oidc {
            if let Some(violation) = oidc_violation(self, target_plan) {
                violations.push(violation);
            }
        }

        violations
    }

    /// Every environment of every app this store holds, in app order and, within an app, in
    /// the order environments are addressed by name.
    fn environments(&self) -> impl Iterator<Item = &Environment> {
        self.apps
            .values()
            .flat_map(|app| app.environments.values())
    }

    /// How many apps, and how many apps with a backend, the account holds in each Region.
    fn apps_per_region(&self) -> RegionCounts<'_> {
        let mut counts = RegionCounts::default();
        for app in self.apps.values() {
            let region = app_region(app);
            *counts.apps.entry(region).or_default() += 1;
            if app.backend.is_some() {
                *counts.backends.entry(region).or_default() += 1;
            }
        }
        counts
    }
}

/// How many resources of each per-Region class the account holds, keyed by Region so a
/// breakdown is reported in Region order.
#[derive(Debug, Default)]
struct RegionCounts<'a> {
    /// Apps, whatever they hold.
    apps: BTreeMap<&'a str, usize>,
    /// The apps among them that have a backend.
    backends: BTreeMap<&'a str, usize>,
}

/// The Region `app` was created in: the Region field of the ARN this service minted for it
/// ([`super::app_arn`]), falling back to the Region an unsigned call mints in for a value
/// no ARN of this service could be read out of.
fn app_region(app: &App) -> &str {
    ::service_common::arn::region_of(&app.app_arn, super::ARN_SERVICE)
        .unwrap_or(super::DEFAULT_REGION)
}

/// How many branches the environments of `app` hold between them.
fn branches_of(app: &App) -> usize {
    app.environments
        .values()
        .map(|environment| environment.branches.len())
        .sum()
}

/// One setting of `environment`'s database, absent for an environment with no backend or no
/// database settings of its own.
fn database_setting(
    environment: &Environment,
    setting: impl Fn(&crate::ops::types::DatabaseConfig) -> Option<i32>,
) -> Option<i32> {
    setting(environment.backend.as_ref()?.database.as_ref()?)
}

/// Whether `environment` rolls a deployment out gradually: its rollout preset is one of the
/// schedules that serves a deployment in steps, rather than
/// [`super::DEFAULT_ROLLOUT_PRESET`], which "sends every request to the new deployment at
/// once — no gradual rollout at all".
fn rolls_out_gradually(environment: &Environment) -> bool {
    let crate::ops::types::GradualRolloutConfig::PresetConfig(preset) =
        &environment.gradual_rollout_config;
    preset.preset != super::DEFAULT_ROLLOUT_PRESET
}

/// The violation `code` for a per-Region ceiling of `limit` that `counts` exceeds, or
/// `None` when every Region fits.
fn region_limit_violation(
    code: &str,
    message: String,
    counts: &BTreeMap<&str, usize>,
    limit: usize,
) -> Option<PlanViolation> {
    let region_limits: Vec<RegionLimit> = counts
        .iter()
        .filter(|(_, held)| **held > limit)
        .take(MAX_REGION_LIMITS)
        .map(|(region, held)| RegionLimit {
            region: (*region).to_string(),
            current: as_integer(*held),
            target_limit: as_integer(limit),
        })
        .collect();
    (!region_limits.is_empty()).then(|| PlanViolation {
        code: code.to_string(),
        message: Some(message),
        region_limits: Some(region_limits),
        app_limits: None,
        resources: None,
    })
}

/// The violation `code` for a per-app ceiling of `limit` that the apps in `held` exceed, or
/// `None` when every app fits.
fn app_limit_violation<'a>(
    code: &str,
    message: String,
    held: impl Iterator<Item = (&'a App, usize)>,
    limit: usize,
) -> Option<PlanViolation> {
    let app_limits: Vec<AppLimit> = held
        .filter(|(_, held)| *held > limit)
        .take(MAX_APP_LIMITS)
        .map(|(app, held)| AppLimit {
            arn: app.app_arn.clone(),
            region: app_region(app).to_string(),
            current: as_integer(held),
            target_limit: as_integer(limit),
        })
        .collect();
    (!app_limits.is_empty()).then(|| PlanViolation {
        code: code.to_string(),
        message: Some(message),
        region_limits: None,
        app_limits: Some(app_limits),
        resources: None,
    })
}

/// The violation `code` naming the environments in `environments`, or `None` when there are
/// none.
fn resource_violation<'a>(
    code: &str,
    message: String,
    environments: impl Iterator<Item = &'a Environment>,
) -> Option<PlanViolation> {
    let arns = environments.map(|environment| environment.environment_arn.clone());
    violation_over(code, message, arns)
}

/// The `OIDC` violation for the apps that sign their users in through OpenID Connect, or
/// `None` when no app does.
///
/// Read off the app's identity provider configuration, the one place this store holds which
/// provider an app admits users through ([`super::reported_provider_type`]), so an app
/// configured with the other provider raises no violation.
fn oidc_violation(
    store: &ComAmazonawsAmplifygen3OmegaState,
    target_plan: &str,
) -> Option<PlanViolation> {
    let arns = store
        .apps
        .values()
        .filter(|app| {
            super::reported_provider_type(app.identity_provider.as_ref())
                .is_some_and(|provider| provider == super::PROVIDER_TYPE_OIDC)
        })
        .map(|app| app.app_arn.clone());
    violation_over(
        VIOLATION_CODE_OIDC,
        oidc_unsupported_message(target_plan),
        arns,
    )
}

/// The violation `code` over the resource ARNs `arns`, or `None` when it names none.
fn violation_over(
    code: &str,
    message: String,
    arns: impl Iterator<Item = String>,
) -> Option<PlanViolation> {
    let resources: Vec<ViolationResource> = arns
        .take(MAX_VIOLATION_RESOURCES)
        .map(|arn| ViolationResource { arn })
        .collect();
    (!resources.is_empty()).then(|| PlanViolation {
        code: code.to_string(),
        message: Some(message),
        region_limits: None,
        app_limits: None,
        resources: Some(resources),
    })
}

/// `count` as a breakdown's `@required` `Integer` member carries it, saturating at the
/// largest value that member holds — a store this emulator bounds at [`super::MAX_APPS`]
/// never reaches it.
fn as_integer(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// The sentence for more apps in a Region than `target_plan` allows.
fn apps_over_the_plan_message(target_plan: &str) -> String {
    format!(
        "The account has more apps in at least one Region than the {target_plan} plan \
         allows."
    )
}

/// The sentence for more apps with a backend in a Region than `target_plan` allows.
fn backends_over_the_plan_message(target_plan: &str) -> String {
    format!(
        "The account has more apps with a backend in at least one Region than the \
         {target_plan} plan allows."
    )
}

/// The sentence for an app with more environments than `target_plan` allows.
fn environments_over_the_plan_message(target_plan: &str) -> String {
    format!("At least one app has more environments than the {target_plan} plan allows.")
}

/// The sentence for an app whose environments hold more branches than `target_plan` allows.
fn branches_over_the_plan_message(target_plan: &str) -> String {
    format!("At least one app has more branches than the {target_plan} plan allows.")
}

/// The sentence for a database that can scale past what `target_plan` allows.
fn database_capacity_over_the_plan_message(target_plan: &str, limit: i32) -> String {
    format!(
        "At least one environment's database can scale to more than the {limit} backend \
         capacity units that the {target_plan} plan allows."
    )
}

/// The sentence for a database keeping backups longer than `target_plan` allows.
fn database_retention_over_the_plan_message(target_plan: &str, limit: i32) -> String {
    format!(
        "At least one environment's database keeps automated backups for more than the \
         {limit} days that the {target_plan} plan allows."
    )
}

/// The sentence for a gradual rollout under a `target_plan` that serves deployments whole.
fn gradual_rollout_unsupported_message(target_plan: &str) -> String {
    format!("The {target_plan} plan does not support gradual rollouts.")
}

/// The sentence for VPC access under a `target_plan` that does not reach a VPC.
fn vpc_binding_unsupported_message(target_plan: &str) -> String {
    format!(
        "The {target_plan} plan does not support VPC access through a network connector."
    )
}

/// The sentence for OpenID Connect sign-in under a `target_plan` that does not offer it.
fn oidc_unsupported_message(target_plan: &str) -> String {
    format!("The {target_plan} plan does not support OpenID Connect sign-in.")
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::SystemTime;

    use crate::ops::types::{
        DatabaseConfig, EnvironmentBackend, EnvironmentNetworkConfig, EnvironmentWebConfig,
        GradualRolloutConfig, PresetConfig,
    };
    use crate::state::identity_provider::{
        IdentityProvider, StoredIdentityProviderConfig, StoredOidcConfig,
    };
    use crate::ops::types::IamIdentityCenterConfig;

    /// The instant every record below is created at.
    fn start() -> SystemTime {
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)
    }

    /// An app named `app_name` in `region`, holding nothing yet.
    fn app(region: &str, app_name: &str) -> App {
        App {
            app_name: app_name.to_string(),
            app_arn: super::super::app_arn(region, app_name),
            source_config: None,
            web: None,
            backend: None,
            waf_configs: Vec::new(),
            tags: BTreeMap::new(),
            created_at: start(),
            updated_at: start(),
            environments: BTreeMap::new(),
            identity_provider: None,
        }
    }

    /// An environment named `environment_name` of `app`, configured with this service's own
    /// defaults: no database settings, no network connector and no gradual rollout.
    fn environment(app: &App, environment_name: &str) -> Environment {
        Environment {
            app_name: app.app_name.clone(),
            environment_name: environment_name.to_string(),
            environment_arn: super::super::environment_arn(&app.app_arn, environment_name),
            environment_type: super::super::ENVIRONMENT_TYPE_CUSTOM.to_string(),
            environment_role_arn: "arn:aws:iam::000000000000:role/an-environment".to_string(),
            environment_role_permission_mode: None,
            source_config: None,
            gradual_rollout_config: GradualRolloutConfig::PresetConfig(PresetConfig {
                preset: super::super::DEFAULT_ROLLOUT_PRESET.to_string(),
            }),
            web: EnvironmentWebConfig::default(),
            waf_log_configs: Vec::new(),
            backend: None,
            network_config: EnvironmentNetworkConfig::default(),
            tags: BTreeMap::new(),
            created_at: start(),
            updated_at: start(),
            access_control: None,
            branches: BTreeMap::new(),
        }
    }

    /// A store holding the apps `build` leaves in it.
    fn store(build: impl FnOnce(&mut ComAmazonawsAmplifygen3OmegaState)) -> ComAmazonawsAmplifygen3OmegaState {
        let mut store = ComAmazonawsAmplifygen3OmegaState::default();
        build(&mut store);
        store
    }

    /// Put `app` in `store`, with the environments `environments` names.
    fn with_environments(
        store: &mut ComAmazonawsAmplifygen3OmegaState,
        mut app: App,
        environments: &[&str],
    ) {
        for environment_name in environments {
            let environment = environment(&app, environment_name);
            app.environments
                .insert((*environment_name).to_string(), environment);
        }
        store.apps.insert(app.app_name.clone(), app);
    }

    /// The codes `violations` carries, in the order they were reported.
    fn codes(violations: &[PlanViolation]) -> Vec<&str> {
        violations
            .iter()
            .map(|violation| violation.code.as_str())
            .collect()
    }

    /// The violation `code` among `violations`.
    fn violation<'a>(violations: &'a [PlanViolation], code: &str) -> &'a PlanViolation {
        violations
            .iter()
            .find(|violation| violation.code == code)
            .unwrap_or_else(|| panic!("expected a {code} violation, got {:?}", codes(violations)))
    }

    /// RULE: an account whose resources fit the target tier raises no violation at all,
    /// whichever tier it is asked about — the empty list that means the account already
    /// fits.
    #[test]
    fn an_account_within_every_allowance_raises_no_violation() {
        for (case, held) in [
            ("an account holding nothing", 0),
            ("an account holding one app", 1),
            ("an account holding as many apps as the entry tier allows", 5),
        ] {
            let store = store(|store| {
                for index in 0..held {
                    with_environments(
                        store,
                        app("us-east-1", &format!("app-{index}")),
                        &["production", "preview"],
                    );
                }
            });
            for target_plan in [PLAN_TIER_BASIC, PLAN_TIER_PRO] {
                let limits = plan_limits(target_plan).expect("a tier of this model");
                let violations = store.plan_violations(target_plan, &limits);
                assert!(
                    violations.is_empty(),
                    "case {case:?} against {target_plan}: expected no violation, got {:?}",
                    codes(&violations)
                );
            }
        }
    }

    /// RULE: a ceiling the ACCOUNT holds in a Region is reported per Region — every Region
    /// over the ceiling, with what it holds and what the target plan allows, and no Region
    /// that fits.
    #[test]
    fn a_per_region_ceiling_is_reported_for_each_region_that_exceeds_it() {
        // Rows along what the rule generalises over: how far over the ceiling a Region is,
        // and how many Regions are over it at once.
        let store = store(|store| {
            for (region, apps) in [("us-east-1", 6), ("eu-west-1", 2), ("ap-south-1", 9)] {
                for index in 0..apps {
                    with_environments(store, app(region, &format!("{region}-{index}")), &[]);
                }
            }
        });
        let limits = plan_limits(PLAN_TIER_BASIC).expect("a tier of this model");
        let violations = store.plan_violations(PLAN_TIER_BASIC, &limits);
        let reported = violation(&violations, VIOLATION_CODE_APP_LIMIT);
        let breakdown: Vec<(&str, i32, i32)> = reported
            .region_limits
            .as_ref()
            .expect("a per-Region breakdown")
            .iter()
            .map(|limit| (limit.region.as_str(), limit.current, limit.target_limit))
            .collect();
        assert_eq!(
            breakdown,
            vec![("ap-south-1", 9, 5), ("us-east-1", 6, 5)],
            "case \"apps per Region\": expected only the Regions over the ceiling, in Region \
             order, got {breakdown:?}"
        );
        assert!(
            reported.app_limits.is_none() && reported.resources.is_none(),
            "case \"apps per Region\": expected only the per-Region breakdown, got {reported:?}"
        );
    }

    /// RULE: a ceiling an APP holds is reported per app, against the app's own ARN and the
    /// Region it was created in.
    #[test]
    fn a_per_app_ceiling_is_reported_for_each_app_that_exceeds_it() {
        let store = store(|store| {
            with_environments(
                store,
                app("us-east-1", "over"),
                &["production", "preview", "staging", "qa"],
            );
            with_environments(store, app("eu-west-1", "fits"), &["production"]);
        });
        let limits = plan_limits(PLAN_TIER_BASIC).expect("a tier of this model");
        let violations = store.plan_violations(PLAN_TIER_BASIC, &limits);
        let reported = violation(&violations, VIOLATION_CODE_ENVIRONMENT_LIMIT);
        let breakdown: Vec<(&str, &str, i32, i32)> = reported
            .app_limits
            .as_ref()
            .expect("a per-app breakdown")
            .iter()
            .map(|limit| {
                (
                    limit.arn.as_str(),
                    limit.region.as_str(),
                    limit.current,
                    limit.target_limit,
                )
            })
            .collect();
        assert_eq!(
            breakdown,
            vec![(
                super::super::app_arn("us-east-1", "over").as_str(),
                "us-east-1",
                4,
                3
            )],
            "case \"environments per app\": expected only the app over the ceiling, got \
             {breakdown:?}"
        );
    }

    /// RULE: a feature an environment is configured with that the target plan does not
    /// support is reported as a resource that plan cannot serve, and the same configuration
    /// raises nothing against a tier that supports it.
    #[test]
    fn a_feature_the_target_plan_does_not_support_names_the_resources_using_it() {
        // One environment per feature, so each row's violation names exactly its own
        // resource.
        let store = store(|store| {
            let mut app = app("us-east-1", "features");
            let mut gradual = environment(&app, "gradual");
            gradual.gradual_rollout_config = GradualRolloutConfig::PresetConfig(PresetConfig {
                preset: "CANARY_10_PERCENT_5_MINUTES".to_string(),
            });
            let mut vpc = environment(&app, "vpc");
            vpc.network_config.compute_network_connector_arn = Some(
                "arn:aws:amplifygen3:us-east-1:000000000000:network-connector/a-connector"
                    .to_string(),
            );
            for environment in [gradual, vpc] {
                app.environments
                    .insert(environment.environment_name.clone(), environment);
            }
            store.apps.insert(app.app_name.clone(), app);
        });

        let basic = plan_limits(PLAN_TIER_BASIC).expect("a tier of this model");
        let violations = store.plan_violations(PLAN_TIER_BASIC, &basic);
        for (case, code, environment_name) in [
            ("a gradual rollout", VIOLATION_CODE_GRADUAL_DEPLOY, "gradual"),
            ("a network connector", VIOLATION_CODE_VPC_BINDING, "vpc"),
        ] {
            let reported = violation(&violations, code);
            let arns: Vec<&str> = reported
                .resources
                .as_ref()
                .expect("the resources the plan does not support")
                .iter()
                .map(|resource| resource.arn.as_str())
                .collect();
            let expected = super::super::environment_arn(
                &super::super::app_arn("us-east-1", "features"),
                environment_name,
            );
            assert_eq!(
                arns,
                vec![expected.as_str()],
                "case {case:?}: expected only the environment using it, got {arns:?}"
            );
        }

        // The upper tier supports both, so the same resources raise nothing against it.
        let pro = plan_limits(PLAN_TIER_PRO).expect("a tier of this model");
        let against_pro = store.plan_violations(PLAN_TIER_PRO, &pro);
        assert!(
            against_pro.is_empty(),
            "case \"the tier that supports them\": expected no violation, got {:?}",
            codes(&against_pro)
        );
    }

    /// RULE: a database setting is held against the target plan's own ceiling — over it is
    /// a violation naming the environment, at it or under it is not, and an environment
    /// that states no setting of its own has nothing to hold against a ceiling.
    #[test]
    fn a_database_setting_over_the_plans_ceiling_names_its_environment() {
        // Rows span the ceiling: under, exactly at, one past, and far past it, plus an
        // environment that states no database settings at all.
        let rows: [(&str, Option<i32>, Option<i32>); 5] = [
            ("states-nothing", None, None),
            ("under", Some(1), Some(3)),
            ("at", Some(2), Some(7)),
            ("one-past", Some(3), Some(8)),
            ("far-past", Some(64), Some(400)),
        ];
        let store = store(|store| {
            let mut app = app("us-east-1", "databases");
            for (environment_name, capacity, retention) in rows {
                let mut environment = environment(&app, environment_name);
                if capacity.is_some() || retention.is_some() {
                    environment.backend = Some(EnvironmentBackend {
                        auth: None,
                        database: Some(DatabaseConfig {
                            max_backend_capacity_units: capacity,
                            backup_retention_days: retention,
                        }),
                        database_log_config: None,
                    });
                }
                app.environments
                    .insert(environment_name.to_string(), environment);
            }
            store.apps.insert(app.app_name.clone(), app);
        });

        let app_arn = super::super::app_arn("us-east-1", "databases");
        let limits = plan_limits(PLAN_TIER_BASIC).expect("a tier of this model");
        let violations = store.plan_violations(PLAN_TIER_BASIC, &limits);
        for (case, code, over) in [
            (
                "capacity units over the ceiling",
                VIOLATION_CODE_DATABASE_MAX_CAPACITY_LIMIT,
                vec!["far-past", "one-past"],
            ),
            (
                "retention days over the ceiling",
                VIOLATION_CODE_DATABASE_BACKUP_RETENTION_LIMIT,
                vec!["far-past", "one-past"],
            ),
        ] {
            let reported = violation(&violations, code);
            let arns: Vec<&str> = reported
                .resources
                .as_ref()
                .expect("the resources the plan does not support")
                .iter()
                .map(|resource| resource.arn.as_str())
                .collect();
            let expected: Vec<String> = over
                .iter()
                .map(|name| super::super::environment_arn(&app_arn, name))
                .collect();
            assert_eq!(
                arns,
                expected.iter().map(String::as_str).collect::<Vec<&str>>(),
                "case {case:?}: expected only the environments over it, got {arns:?}"
            );
        }
    }

    /// An app named `app_name` in `region` signing its users in through `config`.
    fn app_signing_users_in(
        region: &str,
        app_name: &str,
        config: StoredIdentityProviderConfig,
    ) -> App {
        let mut app = app(region, app_name);
        app.identity_provider = Some(IdentityProvider {
            identity_provider_name: "a-provider".to_string(),
            config,
            client_token: None,
            created_at: start(),
            updated_at: start(),
            active_at: start(),
        });
        app
    }

    /// RULE: the provider an app signs its users in with decides the `OIDC` violation — the
    /// app on OpenID Connect is named to a tier that does not offer it and raises nothing
    /// against the tier that does, and an app on the other provider raises none either way.
    #[test]
    fn only_an_app_signing_users_in_through_oidc_raises_the_oidc_violation() {
        // Rows along what the rule turns on: the provider arm an app is configured with,
        // and an app with no identity provider configuration at all.
        let oidc = StoredIdentityProviderConfig::Oidc(Box::new(StoredOidcConfig {
            issuer_url: "https://login.example.com".to_string(),
            client_id: "a-client".to_string(),
            client_secret: "a-secret".to_string(),
            token_type: super::super::DEFAULT_ACCESS_CONTROL_TOKEN_TYPE.to_string(),
            token_validations: None,
            authorization_endpoint: "https://login.example.com/authorize".to_string(),
            token_endpoint: "https://login.example.com/token".to_string(),
            grant_type: super::super::DEFAULT_ACCESS_CONTROL_GRANT_TYPE.to_string(),
            refresh_token_strategy: super::super::DEFAULT_REFRESH_TOKEN_STRATEGY.to_string(),
            authorize_request_params: None,
            token_request_params: None,
        }));
        let identity_center =
            StoredIdentityProviderConfig::IamIdentityCenter(IamIdentityCenterConfig {
                instance_arn: Some("arn:aws:sso:::instance/ssoins-0000000000000000".to_string()),
                group_id: None,
            });
        let store = store(|store| {
            for (app_name, config) in [("on-oidc", oidc), ("on-sso", identity_center)] {
                let app = app_signing_users_in("us-east-1", app_name, config);
                store.apps.insert(app.app_name.clone(), app);
            }
            let plain = app("us-east-1", "signs-nobody-in");
            store.apps.insert(plain.app_name.clone(), plain);
        });

        // The tier that does not offer OpenID Connect names the app that uses it, and no
        // other app.
        let basic = plan_limits(PLAN_TIER_BASIC).expect("a tier of this model");
        let violations = store.plan_violations(PLAN_TIER_BASIC, &basic);
        let reported = violation(&violations, VIOLATION_CODE_OIDC);
        let arns: Vec<&str> = reported
            .resources
            .as_ref()
            .expect("the resources the plan does not support")
            .iter()
            .map(|resource| resource.arn.as_str())
            .collect();
        assert_eq!(
            arns,
            vec![super::super::app_arn("us-east-1", "on-oidc").as_str()],
            "case \"the tier without OpenID Connect\": expected only the app using it, got \
             {arns:?}"
        );
        assert_eq!(
            codes(&violations),
            vec![VIOLATION_CODE_OIDC],
            "case \"the tier without OpenID Connect\": expected that one reason alone, got {:?}",
            codes(&violations)
        );

        // The tier that offers it raises nothing for the same apps.
        let pro = plan_limits(PLAN_TIER_PRO).expect("a tier of this model");
        let against_pro = store.plan_violations(PLAN_TIER_PRO, &pro);
        assert!(
            against_pro.is_empty(),
            "case \"the tier with OpenID Connect\": expected no violation, got {:?}",
            codes(&against_pro)
        );
    }

    /// RULE: every `ViolationCode` this model declares has a place in the order a listing
    /// reports and resumes along, so a code the model gains cannot become unreportable.
    #[test]
    fn every_code_the_model_declares_has_a_rank() {
        use crate::ops::types::VIOLATION_CODE_VALUES;

        let mut declared: Vec<&str> = VIOLATION_CODE_VALUES.to_vec();
        declared.sort_unstable();
        let mut ordered: Vec<&str> = VIOLATION_CODES.to_vec();
        ordered.sort_unstable();
        assert_eq!(
            ordered, declared,
            "case \"the model's own codes\": expected the ordered codes to be exactly the ones \
             the model declares, got {ordered:?}"
        );
        for code in VIOLATION_CODE_VALUES {
            let rank = violation_code_rank(code);
            assert!(
                rank.is_some(),
                "case {code:?}: expected a place in the reporting order, got {rank:?}"
            );
        }
    }

    /// RULE: every violation a listing reports carries a `ViolationCode` of this model, and
    /// they are reported in one total order over those codes — which is what a continuation
    /// token resumes along.
    #[test]
    fn violations_are_reported_in_one_total_order_over_the_models_codes() {
        let store = store(|store| {
            // Enough apps, environments and branches to break every ceiling at once, with
            // one environment using each feature the entry tier does not support.
            for index in 0..7 {
                let mut app = app("us-east-1", &format!("app-{index}"));
                app.backend = Some(super::super::Backend {
                    migrations_directory: super::super::DEFAULT_MIGRATIONS_DIRECTORY.to_string(),
                    ready_at: start(),
                });
                for environment_name in ["production", "preview", "staging", "qa"] {
                    let mut environment = environment(&app, environment_name);
                    for branch in 0..2 {
                        let branch_name = format!("{environment_name}-{branch}");
                        environment.branches.insert(
                            branch_name.clone(),
                            super::super::Branch::new(
                                &environment.environment_arn,
                                &branch_name,
                                None,
                                start(),
                            ),
                        );
                    }
                    environment.gradual_rollout_config =
                        GradualRolloutConfig::PresetConfig(PresetConfig {
                            preset: "LINEAR_10_PERCENT_EVERY_1_MINUTE".to_string(),
                        });
                    environment.network_config.build_network_connector_arn = Some(
                        "arn:aws:amplifygen3:us-east-1:000000000000:network-connector/a-connector"
                            .to_string(),
                    );
                    environment.backend = Some(EnvironmentBackend {
                        auth: None,
                        database: Some(DatabaseConfig {
                            max_backend_capacity_units: Some(64),
                            backup_retention_days: Some(90),
                        }),
                        database_log_config: None,
                    });
                    app.environments
                        .insert(environment_name.to_string(), environment);
                }
                store.apps.insert(app.app_name.clone(), app);
            }
        });
        let limits = plan_limits(PLAN_TIER_BASIC).expect("a tier of this model");
        let violations = store.plan_violations(PLAN_TIER_BASIC, &limits);
        let reported = codes(&violations);
        assert_eq!(
            reported,
            vec![
                VIOLATION_CODE_APP_LIMIT,
                VIOLATION_CODE_ENVIRONMENT_LIMIT,
                VIOLATION_CODE_BACKEND_LIMIT,
                VIOLATION_CODE_BRANCH_LIMIT,
                VIOLATION_CODE_DATABASE_MAX_CAPACITY_LIMIT,
                VIOLATION_CODE_DATABASE_BACKUP_RETENTION_LIMIT,
                VIOLATION_CODE_GRADUAL_DEPLOY,
                VIOLATION_CODE_VPC_BINDING,
            ],
            "case \"an account over every ceiling\": expected the model's code order, got \
             {reported:?}"
        );
        // The order the codes are reported in is the order a token resumes along, and the
        // whole list fits the member's own ceiling.
        let ranks: Vec<Option<usize>> = reported
            .iter()
            .map(|code| violation_code_rank(code))
            .collect();
        let mut ascending = ranks.clone();
        ascending.sort_unstable();
        assert_eq!(
            ranks, ascending,
            "case \"an account over every ceiling\": expected ascending code ranks, got \
             {ranks:?}"
        );
        assert!(
            violations.len() <= MAX_PLAN_VIOLATIONS,
            "case \"an account over every ceiling\": expected at most {MAX_PLAN_VIOLATIONS} \
             violations, got {}",
            violations.len()
        );
    }

    /// RULE: a value outside `PlanTier` states no allowances, and both values inside it do —
    /// with the entry tier admitting strictly less of every class than the upper tier.
    #[test]
    fn each_plan_tier_of_the_model_states_allowances() {
        for (case, target_plan, stated) in [
            ("the entry tier", PLAN_TIER_BASIC, true),
            ("the upper tier", PLAN_TIER_PRO, true),
            ("a tier this model does not declare", "FREE", false),
            ("the entry tier in another case", "basic", false),
        ] {
            let limits = plan_limits(target_plan);
            assert_eq!(
                limits.is_some(),
                stated,
                "case {case:?}: expected allowances stated={stated}, got {limits:?}"
            );
        }
        let basic = plan_limits(PLAN_TIER_BASIC).expect("a tier of this model");
        let pro = plan_limits(PLAN_TIER_PRO).expect("a tier of this model");
        for (case, basic, pro) in [
            ("apps per Region", basic.apps_per_region, pro.apps_per_region),
            (
                "environments per app",
                basic.environments_per_app,
                pro.environments_per_app,
            ),
            (
                "backends per Region",
                basic.backends_per_region,
                pro.backends_per_region,
            ),
            ("branches per app", basic.branches_per_app, pro.branches_per_app),
        ] {
            assert!(
                basic < pro,
                "case {case:?}: expected the entry tier to allow less than the upper tier, \
                 got {basic} and {pro}"
            );
        }
        assert!(
            basic.database_max_backend_capacity_units < pro.database_max_backend_capacity_units
                && basic.database_backup_retention_days < pro.database_backup_retention_days,
            "case \"database ceilings\": expected the entry tier to allow less than the upper \
             tier, got {basic:?} and {pro:?}"
        );
        assert!(
            !basic.gradual_rollout && !basic.vpc_binding && !basic.oidc,
            "case \"the entry tier's features\": expected none supported, got {basic:?}"
        );
        assert!(
            pro.gradual_rollout && pro.vpc_binding && pro.oidc,
            "case \"the upper tier's features\": expected every one supported, got {pro:?}"
        );
    }
}
