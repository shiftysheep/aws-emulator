// SPDX-License-Identifier: CC0-1.0

//! The catalog of modules a caller can attach to a link's flows.
//!
//! A module is not a resource of this account: nothing in this API publishes one,
//! and `ListAvailableModules`, `GetAvailableModule`, `ListAvailableModuleVersions`
//! and `GetAvailableModuleVersion` are four READS over a catalog the service owns.
//! The modelled `SubscriptionType` says where an entry in that catalog comes from:
//! `MARKETPLACE` through an AWS Marketplace subscription, `PRIVATE` from a vendor
//! that shares a module with one account, and `AWS_BUILT_IN` for a module
//! "available to everyone"
//! (`smithy_query(query="shape", shape="SubscriptionType")`). This emulator models
//! neither Marketplace subscriptions nor private shares, so the catalog below is
//! the built-ins alone: every entry is `AWS_BUILT_IN`, and a caller filtering for
//! either of the other two types is answered with the empty page that is the truth
//! about this store.
//!
//! The built-ins are the ones AWS publishes — the ids, names and versions the
//! service's own module-discovery documentation gives a client, which are the only
//! ones a client can name when it attaches a module. The model does not enumerate
//! catalog membership, so the membership below is documented behaviour rather than
//! a modelled fact, while each entry's SHAPE is the model's: the ids satisfy
//! `ModuleId`, the names `ModuleName`, the versions `SemanticVersion` and the
//! statuses `ModuleVersionStatus`
//! (`smithy_query(query="shape", shape="ModuleId,ModuleName,SemanticVersion,
//! ModuleVersionStatus")`). An entry's description, the capabilities a version
//! exposes and the schema of the parameters it takes are the module's OWN
//! published metadata wherever the service publishes it, since that is what a
//! client choosing a built-in and building its `configurationValues` reads; where
//! it is not published — the two reads of a module "never return how a module is
//! implemented" — a version's permissions and capabilities are this emulator's,
//! stated as the modelled `ConfigurableAction` requires (`OBSERVE` "Requires
//! READ_REQUEST_BODY or READ_REQUEST_HEADERS", `FILTER` "Requires FILTER") and a
//! version that exposes no capability at all carries none, which is the case the
//! modelled `FlowModule` states for `selectedActions`: "If it exposes none, omit
//! this field". What the four reads answer is read out of this ONE catalog,
//! so a module a listing reports is a module its own reader resolves, with the same
//! versions under both of its readers.
//!
//! A catalog entry is fixed data rather than state a call writes, so its instants
//! are fixed too: a read of the catalog reports the same `createdAt` however often
//! it is taken, which is what a caller paging by it depends on.
//!
//! An address the catalog does not hold is refused with the modelled
//! `ResourceNotFoundException`, worded so it NAMES the resource that was asked for
//! ([`module_not_found_message`], [`module_version_not_found_message`]): a module id
//! no entry carries and a version of a held module the catalog does not list are
//! distinguishable to the caller, which is what tells it which of the two path
//! labels to fix. That is the one place this service's reads name a value the
//! request carried, so the service-wide wording
//! ([`RESOURCE_NOT_FOUND_MESSAGE`](super::RESOURCE_NOT_FOUND_MESSAGE)) stays the
//! answer everywhere else.

use std::time::{Duration, SystemTime};

/// `SubscriptionType` member: the module is an AWS built-in, available to
/// everyone.
pub const SUBSCRIPTION_TYPE_AWS_BUILT_IN: &str = "AWS_BUILT_IN";

/// `SubscriptionStatus` member: the access is current, so the module's versions
/// can be attached.
pub const SUBSCRIPTION_STATUS_ACTIVE: &str = "ACTIVE";

/// `ModuleVersionStatus` member: the version is attachable.
pub const MODULE_VERSION_STATUS_ACTIVE: &str = "ACTIVE";
/// `ModuleVersionStatus` member: terminal, the version can no longer be attached
/// but is still listed.
pub const MODULE_VERSION_STATUS_DEPRECATED: &str = "DEPRECATED";

/// One version of a catalog module.
#[derive(Debug, Clone, Copy)]
pub struct AvailableModuleVersion {
    /// The modelled `SemanticVersion`: three numeric components.
    pub version: &'static str,
    /// A member of the modelled `ModuleVersionStatus`.
    pub status: &'static str,
    /// The data-access grants the version holds, members of the modelled
    /// `ModulePermission`.
    pub permissions: &'static [&'static str],
    /// The capabilities a flow can turn on when it attaches the version, members
    /// of the modelled `ConfigurableAction`.
    pub configurable_actions: &'static [&'static str],
    /// The JSON Schema for the parameters a flow may set when it attaches the
    /// version; `None` for a version that takes none.
    pub configuration_schema: Option<&'static str>,
    /// The vendor's release notes, when the version carries any.
    pub release_notes: Option<&'static str>,
    /// Seconds since the epoch at which the version was created.
    pub created_at: u64,
    /// Seconds since the epoch at which the version last changed.
    pub updated_at: u64,
}

impl AvailableModuleVersion {
    /// Whether a read of the catalog reports this version at all: the two readers
    /// of a version report the `ACTIVE` and `DEPRECATED` versions of a module, and
    /// a version in any other status is answered for as a missing one.
    pub fn listed(&self) -> bool {
        self.status == MODULE_VERSION_STATUS_ACTIVE
            || self.status == MODULE_VERSION_STATUS_DEPRECATED
    }

    /// The instant this version was created.
    pub fn created_at(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.created_at)
    }

    /// The instant this version last changed.
    pub fn updated_at(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.updated_at)
    }

    /// This version's ARN, as the modelled `ModuleVersionArn` pattern spells it:
    /// the partition and this service's ARN namespace, the Region, an EMPTY
    /// account field — a catalog module belongs to no account — then the module
    /// and the version.
    pub fn arn(&self, module_id: &str, region: &str) -> String {
        format!(
            "arn:aws:{}:{}::modules/{module_id}/versions/{}",
            super::ARN_VENDOR,
            super::region_dns_label(region),
            self.version
        )
    }

    /// The cursor `ListAvailableModuleVersions` pages this version by.
    ///
    /// That listing reports the highest version first, counted numerically rather
    /// than lexically, while the shared page walk resumes strictly after a cursor
    /// in ascending order — so the cursor counts each component DOWN from the
    /// largest the modelled `SemanticVersion` pattern admits, and ascending cursor
    /// order is descending version order.
    pub fn cursor(&self) -> String {
        let (major, minor, patch) = version_order(self.version);
        format!(
            "{:016x}{:016x}{:016x}",
            u64::MAX - major,
            u64::MAX - minor,
            u64::MAX - patch
        )
    }
}

/// One module in the catalog.
#[derive(Debug, Clone, Copy)]
pub struct AvailableModule {
    /// The modelled `ModuleId`: `module-` and alphanumerics.
    pub module_id: &'static str,
    /// A label, not unique.
    pub module_name: &'static str,
    pub description: Option<&'static str>,
    /// A member of the modelled `SubscriptionType`.
    pub subscription_type: &'static str,
    /// A member of the modelled `SubscriptionStatus`.
    pub subscription_status: &'static str,
    /// The Marketplace product the module is sold under, "present only when
    /// subscriptionType is MARKETPLACE".
    pub marketplace_product_id: Option<&'static str>,
    /// Seconds since the epoch at which the module was created.
    pub created_at: u64,
    /// Every version of this module the catalog holds.
    pub versions: &'static [AvailableModuleVersion],
}

impl AvailableModule {
    /// The instant this module was created.
    pub fn created_at(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.created_at)
    }

    /// This module's ARN, as the modelled `ModuleArn` pattern spells it: see
    /// [`AvailableModuleVersion::arn`] for the fields.
    pub fn arn(&self, region: &str) -> String {
        format!(
            "arn:aws:{}:{}::modules/{}",
            super::ARN_VENDOR,
            super::region_dns_label(region),
            self.module_id
        )
    }

    /// The versions of this module a read of the catalog reports, highest version
    /// first, counted numerically rather than lexically — so `10.1.0` is a later
    /// version than `2.0.0`.
    pub fn listed_versions(&self) -> Vec<&'static AvailableModuleVersion> {
        let mut listed: Vec<&'static AvailableModuleVersion> =
            self.versions.iter().filter(|it| it.listed()).collect();
        listed.sort_unstable_by_key(|version| {
            let (major, minor, patch) = version_order(version.version);
            (
                ::std::cmp::Reverse(major),
                ::std::cmp::Reverse(minor),
                ::std::cmp::Reverse(patch),
            )
        });
        listed
    }

    /// The version `version` of this module, if the catalog reports it: a version
    /// in a status the readers do not report resolves to nothing here, exactly as
    /// one the catalog does not hold does.
    pub fn listed_version(&self, version: &str) -> Option<&'static AvailableModuleVersion> {
        self.versions
            .iter()
            .find(|it| it.version == version && it.listed())
    }

    /// The cursor `ListAvailableModules` pages this module by.
    ///
    /// That listing reports the newest module first, while the shared page walk
    /// resumes strictly after a cursor in ascending order — so the cursor counts
    /// the creation instant DOWN, and the module's own id follows it to make the
    /// order total when two modules were created at the same instant.
    pub fn cursor(&self) -> String {
        format!(
            "{:016x}:{}",
            u64::MAX - self.created_at,
            self.module_id
        )
    }
}

/// The three numeric components of a `SemanticVersion`, for comparing two
/// versions numerically. The modelled pattern admits exactly three decimal
/// components, each at most ten digits, so a component that cannot be read is
/// zero rather than a refusal.
fn version_order(version: &str) -> (u64, u64, u64) {
    let mut components = version.split('.').map(|part| part.parse().unwrap_or(0));
    (
        components.next().unwrap_or(0),
        components.next().unwrap_or(0),
        components.next().unwrap_or(0),
    )
}

/// `2024-01-01T00:00:00Z`, the instant the oldest catalog entry carries. The
/// entries below are dated from it in whole quarters, so no two share a
/// `createdAt` and the order a listing reports them in is fixed.
const CATALOG_EPOCH: u64 = 1_704_067_200;
/// A quarter of a year in seconds, the step between two catalog instants.
const QUARTER: u64 = 91 * 24 * 60 * 60;

/// The JSON Schema the OpenRTB attribute built-in's current version takes its
/// parameters under: the attributes of the bid request it matches on, each a list
/// of the values that are blocked.
const OPENRTB_ATTRIBUTE_SCHEMA: &str = concat!(
    r#"{"type":"object","properties":{"#,
    r#""blockedAdvertiserDomains":{"type":"array","items":{"type":"string"}},"#,
    r#""blockedCategories":{"type":"array","items":{"type":"string"}}},"#,
    r#""additionalProperties":false}"#
);

/// The JSON Schema the rate-limiting built-in takes its parameters under.
const RATE_LIMITER_SCHEMA: &str = concat!(
    r#"{"type":"object","properties":{"#,
    r#""requestsPerSecond":{"type":"integer"}},"#,
    r#""additionalProperties":false}"#
);

/// The JSON Schema the no-bid built-in's current version takes its parameters
/// under: the two parameters that built-in's own parameter shape declares, each
/// bounded exactly as the model bounds it — `reason`, a string of 1 to 50
/// characters matching the shape's pattern, and `reasonCode`, an integer from 0
/// through 10 (`smithy_query(query="shape", shape="NoBidModuleParameters")`).
/// The share of the link's traffic the module answers is not one of them: that
/// share is the flow attachment's own `activationPercentage`, not a value
/// carried in `configurationValues`.
const NO_BID_SCHEMA: &str = concat!(
    r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","#,
    r#""type":"object","additionalProperties":false,"properties":{"#,
    r#""reason":{"type":"string","minLength":1,"maxLength":50,"pattern":"^[a-zA-Z0-9]*\\z"},"#,
    r#""reasonCode":{"type":"integer","minimum":0,"maximum":10}}}"#
);

/// The modules the catalog holds: the AWS built-ins, by the ids, names and
/// versions the service's module-discovery documentation publishes — the only ids
/// a client can name — each with the permissions and capabilities the modelled
/// `ConfigurableAction` requires of what the module does.
pub static AVAILABLE_MODULES: &[AvailableModule] = &[
    AvailableModule {
        module_id: "module-rateLimiter",
        module_name: "RateLimiterModule",
        description: Some(
            "Drops the bid requests a link carries above the rate the flow configures.",
        ),
        subscription_type: SUBSCRIPTION_TYPE_AWS_BUILT_IN,
        subscription_status: SUBSCRIPTION_STATUS_ACTIVE,
        marketplace_product_id: None,
        created_at: CATALOG_EPOCH,
        // The published version of this built-in.
        versions: &[AvailableModuleVersion {
            version: "1.0.0",
            status: MODULE_VERSION_STATUS_ACTIVE,
            permissions: &["FILTER"],
            configurable_actions: &["FILTER"],
            configuration_schema: Some(RATE_LIMITER_SCHEMA),
            release_notes: None,
            created_at: CATALOG_EPOCH,
            updated_at: CATALOG_EPOCH,
        }],
    },
    AvailableModule {
        module_id: "module-openrtbAttributeFilter",
        module_name: "OpenRtbAttributeModule",
        description: Some(
            "Drops a bid request whose OpenRTB attributes match the flow's parameters.",
        ),
        subscription_type: SUBSCRIPTION_TYPE_AWS_BUILT_IN,
        subscription_status: SUBSCRIPTION_STATUS_ACTIVE,
        marketplace_product_id: None,
        created_at: CATALOG_EPOCH + QUARTER,
        versions: &[
            // The published version of this built-in is 2.0.0, so the release it
            // succeeded is held in the terminal status a superseded version
            // carries: still listed, no longer attachable.
            AvailableModuleVersion {
                version: "1.0.0",
                status: MODULE_VERSION_STATUS_DEPRECATED,
                permissions: &["READ_REQUEST_BODY", "FILTER"],
                configurable_actions: &["FILTER"],
                configuration_schema: Some(OPENRTB_ATTRIBUTE_SCHEMA),
                release_notes: None,
                created_at: CATALOG_EPOCH + QUARTER,
                updated_at: CATALOG_EPOCH + 2 * QUARTER,
            },
            AvailableModuleVersion {
                version: "2.0.0",
                status: MODULE_VERSION_STATUS_ACTIVE,
                permissions: &["READ_REQUEST_BODY", "READ_REQUEST_HEADERS", "FILTER"],
                configurable_actions: &["FILTER", "OBSERVE"],
                configuration_schema: Some(OPENRTB_ATTRIBUTE_SCHEMA),
                release_notes: None,
                created_at: CATALOG_EPOCH + 2 * QUARTER,
                updated_at: CATALOG_EPOCH + 2 * QUARTER,
            },
        ],
    },
    AvailableModule {
        module_id: "module-noBid",
        module_name: "NoBidModule",
        description: Some(
            "Returns a no-bid response for a share of the link's bid requests without \
             forwarding them.",
        ),
        subscription_type: SUBSCRIPTION_TYPE_AWS_BUILT_IN,
        subscription_status: SUBSCRIPTION_STATUS_ACTIVE,
        marketplace_product_id: None,
        created_at: CATALOG_EPOCH + 3 * QUARTER,
        // The published version of this built-in.
        versions: &[AvailableModuleVersion {
            version: "1.0.0",
            status: MODULE_VERSION_STATUS_ACTIVE,
            permissions: &["FILTER"],
            // This built-in answers the bid request itself and forwards it no
            // further, so a flow attaching it turns no capability on: the
            // catalog reports it with none.
            configurable_actions: &[],
            configuration_schema: Some(NO_BID_SCHEMA),
            release_notes: None,
            created_at: CATALOG_EPOCH + 3 * QUARTER,
            updated_at: CATALOG_EPOCH + 3 * QUARTER,
        }],
    },
];

/// The catalog's modules a read reports, newest first by `createdAt`.
pub fn listed_modules() -> Vec<&'static AvailableModule> {
    let mut listed: Vec<&'static AvailableModule> = AVAILABLE_MODULES.iter().collect();
    listed.sort_unstable_by_key(|module| {
        (
            ::std::cmp::Reverse(module.created_at),
            module.module_id,
        )
    });
    listed
}

/// The catalog module `module_id` names, or `None` when the catalog holds none.
pub fn find_available_module(module_id: &str) -> Option<&'static AvailableModule> {
    AVAILABLE_MODULES
        .iter()
        .find(|module| module.module_id == module_id)
}

/// What a catalog read's not-found refusal says when the MODULE asked for is one
/// the catalog does not hold: fixed text naming the module, whose variable part is
/// the `moduleId` the request addressed.
#[must_use]
pub fn module_not_found_message(module_id: &str) -> String {
    format!("Module {module_id} not found.")
}

/// What a catalog read's not-found refusal says when the VERSION asked for is one
/// the catalog does not list: fixed text naming the version and the module it was
/// addressed through, whose variable parts are the request's own path labels.
#[must_use]
pub fn module_version_not_found_message(module_id: &str, version: &str) -> String {
    format!("Version {version} of module {module_id} not found.")
}

/// The largest value a component of a `SemanticVersion` may take: "Each number is
/// at most 2,147,483,647" (`smithy_query(query="shape", shape="SemanticVersion")`),
/// which is the largest signed 32-bit integer.
pub const MAX_VERSION_COMPONENT: u64 = i32::MAX as u64;

/// The words a `SemanticVersion` the caller submitted is refused with when a
/// component of it is above the bound the shape documents, or `None` when every
/// component is within it.
///
/// The shape's `@pattern` admits ten digits per component while its documentation
/// bounds each component at [`MAX_VERSION_COMPONENT`], so a value the pattern lets
/// through can still be outside the shape: that is a failure of the caller's INPUT,
/// refused with the modelled `ValidationException` (HTTP 400) before any lookup,
/// rather than reported as a version the catalog happens not to list. The bound is
/// inclusive, so the largest admitted value is a version like any other and is
/// answered for out of the catalog.
#[must_use]
pub fn version_out_of_range_message(version: &str) -> Option<String> {
    let out_of_range = version
        .split('.')
        .any(|component| component.parse::<u64>().is_ok_and(|number| number > MAX_VERSION_COMPONENT));
    out_of_range.then(|| {
        format!("Invalid version: {version}. Each number is at most {MAX_VERSION_COMPONENT}.")
    })
}

#[cfg(test)]
mod tests {
    use super::{
        find_available_module, listed_modules, module_not_found_message,
        module_version_not_found_message, version_order, version_out_of_range_message,
        AVAILABLE_MODULES, MAX_VERSION_COMPONENT, MODULE_VERSION_STATUS_ACTIVE,
        MODULE_VERSION_STATUS_DEPRECATED, SUBSCRIPTION_STATUS_ACTIVE,
        SUBSCRIPTION_TYPE_AWS_BUILT_IN,
    };

    /// The members of the modelled `ConfigurableAction`
    /// (`smithy_query(query="shape", shape="ConfigurableAction")`), which is what
    /// a version's `configurableActions` is drawn from.
    const CONFIGURABLE_ACTION_VALUES: &[&str] = &[
        "FILTER",
        "ENRICH_REQUEST_EXT",
        "ENRICH_REQUEST_HEADERS",
        "OBSERVE",
    ];

    /// Every entry of the catalog satisfies the model's own constraints on the
    /// members it fills, and every module resolves through its own reader.
    #[test]
    fn every_catalog_entry_satisfies_the_model() {
        assert!(
            !AVAILABLE_MODULES.is_empty(),
            "expected the catalog to hold at least one module"
        );
        for module in AVAILABLE_MODULES {
            let case = module.module_id;
            let suffix = case
                .strip_prefix("module-")
                .unwrap_or_else(|| panic!("case {case:?}: a moduleId starts with module-"));
            assert!(
                (1..=25).contains(&suffix.len())
                    && suffix.chars().all(|c| c.is_ascii_alphanumeric()),
                "case {case:?}: the modelled ModuleId pattern admits module- and 1..25 alphanumerics"
            );
            assert!(
                (1..=64).contains(&module.module_name.len()),
                "case {case:?}: the modelled ModuleName length is 1..64, got {:?}",
                module.module_name
            );
            assert_eq!(
                module.subscription_type, SUBSCRIPTION_TYPE_AWS_BUILT_IN,
                "case {case:?}: this emulator's catalog holds built-ins alone"
            );
            assert_eq!(
                module.subscription_status, SUBSCRIPTION_STATUS_ACTIVE,
                "case {case:?}: a built-in's access is current"
            );
            assert!(
                module.marketplace_product_id.is_none(),
                "case {case:?}: a marketplaceProductId belongs to a MARKETPLACE module alone"
            );
            assert!(
                find_available_module(module.module_id).is_some(),
                "case {case:?}: a listed module resolves through its own reader"
            );
            assert!(
                !module.listed_versions().is_empty(),
                "case {case:?}: a listed module has at least one listed version"
            );
            for version in module.versions {
                let case = format!("{case}@{}", version.version);
                assert_eq!(
                    version_order(version.version).0.to_string(),
                    version
                        .version
                        .split('.')
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                    "case {case:?}: a SemanticVersion is three numeric components"
                );
                assert!(
                    version.status == MODULE_VERSION_STATUS_ACTIVE
                        || version.status == MODULE_VERSION_STATUS_DEPRECATED,
                    "case {case:?}: the catalog holds attachable and deprecated versions, got {:?}",
                    version.status
                );
                assert!(
                    (1..=16).contains(&version.permissions.len()),
                    "case {case:?}: the modelled ModulePermissionList length is 1..16"
                );
                // A version's capabilities are the ones a flow may turn on when
                // it attaches that version, so a version exposing NONE is a
                // version a flow attaches while choosing none: "If it exposes
                // none, omit this field" (`smithy_query(query="shape",
                // shape="FlowModule")`, member `selectedActions`). The catalog
                // is therefore held to the list's modelled maximum, to its
                // `@uniqueItems`, and to membership of the enum.
                assert!(
                    version.configurable_actions.len() <= 16,
                    "case {case:?}: the modelled ConfigurableActionList holds at most 16, got {:?}",
                    version.configurable_actions
                );
                for action in version.configurable_actions {
                    assert!(
                        CONFIGURABLE_ACTION_VALUES.contains(action),
                        "case {case:?}: expected a member of the modelled ConfigurableAction, got \
                         {action:?}"
                    );
                    assert_eq!(
                        version
                            .configurable_actions
                            .iter()
                            .filter(|held| *held == action)
                            .count(),
                        1,
                        "case {case:?}: the modelled ConfigurableActionList is @uniqueItems, got \
                         {:?}",
                        version.configurable_actions
                    );
                }
                assert!(
                    version.updated_at >= version.created_at,
                    "case {case:?}: a version cannot have changed before it was created"
                );
                assert!(
                    module
                        .listed_version(version.version)
                        .is_some_and(|found| found.version == version.version),
                    "case {case:?}: a listed version resolves through its own reader"
                );
            }
        }
    }

    /// A listing reports the newest module first and the highest version first,
    /// counted numerically: the cursors the shared page walk takes are in the same
    /// order as the records they index.
    #[test]
    fn the_catalog_is_ordered_newest_and_highest_first() {
        let modules = listed_modules();
        for pair in modules.windows(2) {
            let (earlier, later) = (pair[0], pair[1]);
            assert!(
                earlier.created_at > later.created_at,
                "expected {:?} (created {}) before {:?} (created {})",
                earlier.module_id,
                earlier.created_at,
                later.module_id,
                later.created_at
            );
            assert!(
                earlier.cursor() < later.cursor(),
                "expected the cursor of {:?} to sort before that of {:?}",
                earlier.module_id,
                later.module_id
            );
        }
        for module in &modules {
            let versions = module.listed_versions();
            for pair in versions.windows(2) {
                let (earlier, later) = (pair[0], pair[1]);
                assert!(
                    version_order(earlier.version) > version_order(later.version),
                    "module {:?}: expected {:?} before {:?}",
                    module.module_id,
                    earlier.version,
                    later.version
                );
                assert!(
                    earlier.cursor() < later.cursor(),
                    "module {:?}: expected the cursor of {:?} to sort before that of {:?}",
                    module.module_id,
                    earlier.version,
                    later.version
                );
            }
        }
    }

    /// RULE: the catalog's built-ins are the modules the service publishes, so a
    /// client naming a published id resolves it and that module lists the
    /// published version.
    ///
    /// The rows are the published catalog, each with the version its
    /// documentation gives; each is checked through the same readers the four
    /// catalog reads answer from.
    #[test]
    fn the_catalog_holds_the_published_built_ins() {
        // (the published moduleId, its moduleName, the version its documentation
        // publishes)
        let published: &[(&str, &str, &str)] = &[
            ("module-noBid", "NoBidModule", "1.0.0"),
            ("module-openrtbAttributeFilter", "OpenRtbAttributeModule", "2.0.0"),
            ("module-rateLimiter", "RateLimiterModule", "1.0.0"),
        ];
        for (module_id, module_name, version) in published {
            let case = module_id;
            let module = find_available_module(module_id)
                .unwrap_or_else(|| panic!("case {case:?}: expected the catalog to hold it"));
            assert_eq!(
                module.module_name, *module_name,
                "case {case:?}: expected the published name, got {:?}",
                module.module_name
            );
            assert!(
                module.description.is_some(),
                "case {case:?}: expected the module to carry a description"
            );
            let listed = module.listed_version(version);
            assert!(
                listed.is_some_and(|found| found.status == MODULE_VERSION_STATUS_ACTIVE),
                "case {case:?}: expected the published version {version:?} to be listed and \
                 attachable, got {listed:?}"
            );
            assert!(
                listed_modules()
                    .iter()
                    .any(|reported| reported.module_id == *module_id),
                "case {case:?}: expected the listing to report the published module"
            );
        }
        assert_eq!(
            AVAILABLE_MODULES.len(),
            published.len(),
            "expected the catalog to hold the published built-ins and nothing else, got {:?}",
            AVAILABLE_MODULES
                .iter()
                .map(|module| module.module_id)
                .collect::<Vec<&str>>()
        );
    }

    /// RULE: a catalog read's not-found refusal names the resource it was asked
    /// for — the module for a module read, the version and its module for the
    /// version read — whichever ids the request carried.
    #[test]
    fn a_not_found_refusal_names_what_was_asked_for() {
        // The ids span the forms the modelled `ModuleId` and `SemanticVersion`
        // patterns admit: a published id, the shortest, and ones carrying every
        // character class and the largest component the bound admits.
        for (module_id, version) in [
            ("module-noBid", "1.0.0"),
            ("module-a", "0.0.0"),
            ("module-aZ9", "2147483647.0.0"),
        ] {
            let module = module_not_found_message(module_id);
            assert_eq!(
                module,
                format!("Module {module_id} not found."),
                "case {module_id:?}: expected the module to be named, got {module:?}"
            );
            let both = module_version_not_found_message(module_id, version);
            assert_eq!(
                both,
                format!("Version {version} of module {module_id} not found."),
                "case {module_id:?}@{version:?}: expected both to be named, got {both:?}"
            );
        }
    }

    /// RULE: a `SemanticVersion` whose component is above the bound the shape
    /// documents is outside the shape, so it is refused as input; the bound is
    /// inclusive.
    ///
    /// The rows span each component of the value and both sides of the published
    /// bound.
    #[test]
    fn a_version_component_above_the_published_bound_is_refused() {
        let max = MAX_VERSION_COMPONENT;
        // (case, the version label, whether it is refused)
        let rows: &[(&str, String, bool)] = &[
            ("the smallest version there is", "0.0.0".to_string(), false),
            ("a version of the published shape", "1.0.0".to_string(), false),
            ("the bound itself, in each component", format!("{max}.{max}.{max}"), false),
            ("one past the bound, in the major", format!("{}.0.0", max + 1), true),
            ("one past the bound, in the minor", format!("0.{}.0", max + 1), true),
            ("one past the bound, in the patch", format!("0.0.{}", max + 1), true),
            ("the largest the pattern admits", "9999999999.9999999999.9999999999".to_string(), true),
        ];
        for (case, version, refused) in rows {
            let stated = version_out_of_range_message(version);
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected {version:?} to be {}, got {stated:?}",
                if *refused { "refused" } else { "admitted" }
            );
            if let Some(stated) = stated {
                assert_eq!(
                    stated,
                    format!("Invalid version: {version}. Each number is at most {max}."),
                    "case {case:?}: expected the refusal to name the version and the bound"
                );
            }
        }
    }
}
