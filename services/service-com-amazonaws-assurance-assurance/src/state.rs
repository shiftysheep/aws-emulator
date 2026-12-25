// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-assurance-assurance service.
//!
//! The governance ENVIRONMENT is this service's root resource — nearly every operation
//! in the model takes an `environmentArn` — and a PROJECT is its child. Both live here,
//! in the single store the handlers reach through [`service_state`], so one operation's
//! write is what the next operation reads.

use std::collections::BTreeMap;

use crate::ops::types::{ControlGroup, Environment, Framework, ProjectSummary};

/// The FORM a value naming an environment must take, which every lookup is held to before
/// this store is asked anything. See that module's own docs.
pub mod environment_lookup;

/// The region an ARN is minted in when the request carries no SigV4 credential scope to
/// read one from.
pub const DEFAULT_REGION: &str = "us-east-1";

/// This service's ARN namespace (`smithy_query(query="service_info")`: arnNamespace
/// `assurance`), which every ARN it mints carries.
pub const ARN_NAMESPACE: &str = "assurance";

/// The status of a governance environment.
///
/// `EnvironmentStatus` declares exactly one value — `CREATED`
/// (`smithy_query(query="shape",shape="EnvironmentStatus")`) — so an environment reaches
/// its only, terminal status the moment it is created and no later call moves it.
pub const STATUS_CREATED: &str = "CREATED";

/// The evaluation scope an environment created without one gets.
///
/// `CreateEnvironmentInput$environmentScope`: "If you omit the scope, AWS Assurance uses
/// SINGLE_ACCOUNT."
pub const DEFAULT_ENVIRONMENT_SCOPE: &str = "SINGLE_ACCOUNT";

/// The type of a framework this service minted for a caller.
///
/// `CreateFramework` "creates a CUSTOM framework" and `Framework$environment` is "present
/// for CUSTOM frameworks" (`smithy_query(query="shape",shape="Framework")`), so every
/// framework created under a governance environment carries this one of the two values
/// `FrameworkType` declares; `MANAGED` is AWS's own catalogue, which no create mints.
pub const FRAMEWORK_TYPE_CUSTOM: &str = "CUSTOM";

/// The release status a framework is created in.
///
/// `CreateFramework`: "New frameworks are created in PENDING status. Use PublishFramework
/// to make them ACTIVE."
pub const STATUS_PENDING: &str = "PENDING";

/// The type of a control or control group this service minted for a caller.
///
/// `ControlType` declares `MANAGED` and `CUSTOM`
/// (`smithy_query(query="shape",shape="ControlType")`), and `CreateControlGroup` "creates a
/// control group within a custom framework", so a group a caller created carries this one of
/// the two; `MANAGED` is AWS's own catalogue, which no create mints into.
pub const CONTROL_TYPE_CUSTOM: &str = "CUSTOM";

/// The release status a framework settles in once it has been published.
///
/// `PublishFramework`: "Publishes a custom framework, transitioning its status from PENDING
/// to ACTIVE. You can enable only ACTIVE frameworks on an environment."
pub const STATUS_ACTIVE: &str = "ACTIVE";

/// The framework-name prefix AWS keeps for its own managed frameworks.
///
/// `CreateFramework`: "The framework name must not start with AWS:", and
/// `Framework$frameworkName`: "Names that begin with AWS: are reserved for AWS managed
/// frameworks."
pub const RESERVED_FRAMEWORK_NAME_PREFIX: &str = "AWS:";

/// The name of the project every governance environment manages itself.
///
/// AWS answers an operation that would create, update or delete a project of this name with
/// a `ValidationException` stating that it is system-managed, and an environment's listing
/// never carries a project a caller created under it — so the name is AWS's, not a
/// caller's, and this store never holds one (see [`names_the_system_managed_project`]).
pub const SYSTEM_MANAGED_PROJECT_NAME: &str = "DEFAULT";

/// The scope whose evaluation covers an organization's member accounts, and the only one
/// an environment may be scoped to organizational units under.
///
/// `CreateEnvironmentInput$organizationalUnitIds`: "Only valid when the environment scope
/// is ORGANIZATION."
pub const ORGANIZATION_ENVIRONMENT_SCOPE: &str = "ORGANIZATION";

/// How many projects one `ListProjects` page may carry at most: the modelled maximum of
/// both `maxResults` (range 1..1000) and `ProjectSummaryList` (length ..1000), which is
/// therefore the page size a caller that set no bound is served.
pub const MAX_PROJECTS_PER_PAGE: usize = 1000;

/// How many environments this store holds at once, past which `CreateEnvironment` refuses
/// rather than growing this process's memory for as long as a caller keeps asking.
///
/// An emulator-chosen bound, not an AWS-published limit: AWS publishes no quota for the
/// number of governance environments, so this number caps the store rather than
/// reproducing a documented service limit.
pub const MAX_ENVIRONMENTS: usize = 100;

/// How many projects one environment holds at once, past which `CreateProject` refuses,
/// for the same reason.
///
/// Also an emulator-chosen bound. It is no larger than what a listing can report about
/// one environment at all: `ProjectSummaryList` is modelled `length ..1000`.
pub const MAX_PROJECTS_PER_ENVIRONMENT: usize = 100;

/// How many frameworks one environment holds at once, past which `CreateFramework`
/// refuses rather than growing this process's memory for as long as a caller keeps asking.
///
/// Also an emulator-chosen bound rather than an AWS-published quota. It is no larger than
/// what a listing can report about one environment at all: `FrameworkSummaryList` is
/// modelled `length ..1000`.
pub const MAX_FRAMEWORKS_PER_ENVIRONMENT: usize = 100;

/// How many control groups one framework version holds at once, past which
/// `CreateControlGroup` refuses rather than growing this process's memory for as long as a
/// caller keeps asking.
///
/// An emulator-chosen bound rather than an AWS-published quota. It is no larger than what a
/// listing can report about one framework version at all: `ControlGroupSummaryList` is
/// modelled `length ..1000`.
pub const MAX_CONTROL_GROUPS_PER_FRAMEWORK: usize = 100;

/// A project of one governance environment: its name, the resource filters that decide
/// which resources are in its scope, and when it was created.
#[derive(Debug, Clone)]
pub struct Project {
    /// The project's name, which is its identity within its environment.
    pub name: String,
    /// `resourceFilters` exactly as the create supplied it — absent when the create
    /// named none, which is a different statement from an empty list ("A list of filters
    /// that determine which resources are in scope",
    /// `smithy_query(query="shape",shape="ResourceFiltersList")`), so the distinction the
    /// caller made survives into every later read.
    pub resource_filters: Option<Vec<String>>,
    /// When the project was created. Not reported by any operation in this slice;
    /// `ListProjects` orders by name, so this records the fact rather than driving it.
    pub created_at: ::aws_smithy_types::DateTime,
}

/// One governance environment: the record every reader reports, plus the projects under
/// it.
///
/// The record IS the modelled `Environment` shape, so `GetEnvironment` reports what
/// `CreateEnvironment` stored rather than a second projection of it that could drift.
#[derive(Debug, Clone)]
pub struct StoredEnvironment {
    /// The environment as every read reports it.
    pub environment: Environment,
    /// The environment's projects, keyed by name — so a project lookup is scoped to its
    /// owning environment and `ListProjects` has a stable order to page through.
    pub projects: BTreeMap<String, Project>,
    /// The environment's custom frameworks, keyed by name AND version.
    ///
    /// Every framework operation names a framework by `framework` together with
    /// `frameworkVersion` (`smithy_query(query="operation",operation="GetFramework")`:
    /// both are `@required`), so two versions of one name are two resources and the pair
    /// is the identity.
    pub frameworks: BTreeMap<(String, String), StoredFramework>,
}

/// One custom framework version: the record every reader reports, plus the control groups
/// held within it.
///
/// A control group "within a custom framework"
/// (`smithy_query(query="doc",shape="CreateControlGroup")`) lives under the framework VERSION
/// that owns it, so it is held here rather than beside the frameworks: deleting or reading one
/// version never reaches another version's groups.
#[derive(Debug, Clone)]
pub struct StoredFramework {
    /// The framework as every read reports it. The record IS the modelled `Framework`
    /// shape, so a read reports what the create stored rather than a second projection of
    /// it.
    pub framework: Framework,
    /// The framework version's control groups, keyed by `controlId` — the identifier that
    /// names one within its framework version — so a lookup is scoped to its owner and a
    /// listing has a stable order to page through.
    pub control_groups: BTreeMap<String, ControlGroupRecord>,
}

/// What a create supplied about one control group, held under the framework version that
/// owns it.
///
/// Only the attributes a caller chose are held: a group's identity (`controlId`, the
/// framework and the version) is where it is stored, its `type` is the one a create mints
/// ([`CONTROL_TYPE_CUSTOM`]) and its `status` is its framework version's release status, which
/// is the unit `PublishFramework` moves. Every reader builds its own reported shape from this
/// one record — `ControlGroup` for a read, `ControlGroupSummary` for a listing — so the two
/// cannot drift.
#[derive(Debug, Clone)]
pub struct ControlGroupRecord {
    /// The group's display name, which `CreateControlGroup` requires.
    pub title: String,
    /// The group's description, absent when the create named none.
    pub description: Option<String>,
    /// "The ordering key that determines the display sequence within the framework"
    /// (`CreateControlGroupInput$displayOrder`), as the create supplied it. No modelled
    /// control-group shape has a member for it, so it is never reported back: it is held
    /// because it is the sequence the caller chose for its groups, which is what
    /// `ListControlGroups` orders a page by once that operation is implemented — dropping it
    /// here would lose a choice no later call could recover.
    pub display_order: Option<i32>,
}

impl StoredFramework {
    /// The control group this framework version holds under `control_id`, as a read reports
    /// it.
    pub fn control_group(&self, control_id: &str) -> Option<ControlGroup> {
        let record = self.control_groups.get(control_id)?;
        Some(ControlGroup {
            r#type: CONTROL_TYPE_CUSTOM.to_string(),
            framework: self.framework.framework_name.clone(),
            framework_version: self.framework.framework_version.clone(),
            control_id: Some(control_id.to_string()),
            title: Some(record.title.clone()),
            description: record.description.clone(),
            // A group has no publish of its own: the framework version is what
            // `PublishFramework` moves from PENDING to ACTIVE, so the group's lifecycle
            // status is its framework version's.
            status: self.framework.status.clone(),
        })
    }

    /// Whether this framework version already holds as many control groups as it may
    /// ([`MAX_CONTROL_GROUPS_PER_FRAMEWORK`]), past which a create is refused.
    pub fn control_groups_are_full(&self) -> bool {
        self.control_groups.len() >= MAX_CONTROL_GROUPS_PER_FRAMEWORK
    }

    /// Whether this framework version holds no controls at all — no node of the control tree
    /// bound to it — which is the state a publish refuses.
    ///
    /// A control tree hangs off the framework version: a control group is the node a create
    /// puts in it, and a leaf control is created inside a group, so a version holding a group
    /// holds a control.
    pub fn holds_no_controls(&self) -> bool {
        self.control_groups.is_empty()
    }

    /// Remove the control group this framework version holds under `control_id` and answer
    /// the record that was removed — `None` when the version holds no such group.
    ///
    /// "The group must be empty (no child controls) before you delete it"
    /// (`smithy_query(query="doc",shape="DeleteControlGroup")`): a leaf control exists only
    /// once a create put one inside a group, and this store holds no record of one, so there
    /// is no non-empty group for that rule to refuse yet.
    pub fn remove_control_group(&mut self, control_id: &str) -> Option<ControlGroupRecord> {
        self.control_groups.remove(control_id)
    }
}

impl StoredEnvironment {
    /// The environment's id, which is what both its ARN and its portal domain are built
    /// from.
    pub fn id(&self) -> &str {
        &self.environment.environment_id
    }

    /// The framework this environment holds under `name` at `version`.
    pub fn framework(&self, name: &str, version: &str) -> Option<&StoredFramework> {
        self.frameworks
            .get(&(name.to_string(), version.to_string()))
    }

    /// The same record, for an operation that writes to the framework or to what it holds —
    /// a publish that advances its release status, an update that rewords it, or a create
    /// that puts a control group inside it.
    pub fn framework_mut(&mut self, name: &str, version: &str) -> Option<&mut StoredFramework> {
        self.frameworks
            .get_mut(&(name.to_string(), version.to_string()))
    }

    /// Whether this environment already holds as many frameworks as it may
    /// ([`MAX_FRAMEWORKS_PER_ENVIRONMENT`]), past which a create is refused.
    pub fn frameworks_are_full(&self) -> bool {
        self.frameworks.len() >= MAX_FRAMEWORKS_PER_ENVIRONMENT
    }

    /// Remove the framework this environment holds under `name` at `version`, with the control
    /// groups held within it, and answer the record that was removed — `None` when the
    /// environment holds no such framework version.
    ///
    /// The pair is the framework's identity, so a sibling version of the same name is left
    /// exactly as it was.
    pub fn remove_framework(&mut self, name: &str, version: &str) -> Option<StoredFramework> {
        self.frameworks
            .remove(&(name.to_string(), version.to_string()))
    }
}

/// Per-service state for com-amazonaws-assurance-assurance. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsAssuranceAssuranceState {
    /// Every environment, keyed by `environmentId`.
    ///
    /// Keyed by the ID rather than by the ARN because `EnvironmentArn` is modelled as
    /// EITHER the full ARN or the bare id, so both forms of one reference have to reach
    /// the same record (see [`environment_id_of`]).
    environments: BTreeMap<String, StoredEnvironment>,
    /// `environmentName` -> `environmentId`, so a create can see that the name is taken
    /// without scanning every environment.
    environments_by_name: BTreeMap<String, String>,
    /// Portal domain prefix -> `environmentId`, so the `domain` arm of
    /// `EnvironmentLookup` resolves without a scan and a create can see that the prefix
    /// is taken.
    environments_by_domain: BTreeMap<String, String>,
    /// The number of environments minted so far, which the next `environmentId` is
    /// derived from.
    next_environment_seq: u64,
}

impl ComAmazonawsAssuranceAssuranceState {
    /// The environment a reference — an ARN or a bare id — names.
    pub fn environment(&self, reference: &str) -> Option<&StoredEnvironment> {
        self.environments.get(environment_id_of(reference))
    }

    /// The same record, for an operation that writes to it.
    pub fn environment_mut(&mut self, reference: &str) -> Option<&mut StoredEnvironment> {
        self.environments.get_mut(environment_id_of(reference))
    }

    /// The environment whose portal domain is `domain`.
    pub fn environment_by_domain(&self, domain: &str) -> Option<&StoredEnvironment> {
        let id = self.environments_by_domain.get(domain)?;
        self.environments.get(id)
    }

    /// Whether an environment already carries `name`, which a create may not duplicate.
    pub fn environment_name_taken(&self, name: &str) -> bool {
        self.environments_by_name.contains_key(name)
    }

    /// Whether an environment already publishes its portal under `domain`.
    ///
    /// `CreateEnvironmentInput$domainPrefix`: "The prefix must be unique within the AWS
    /// Region."
    pub fn domain_taken(&self, domain: &str) -> bool {
        self.environments_by_domain.contains_key(domain)
    }

    /// Whether this store already holds as many environments as it may
    /// ([`MAX_ENVIRONMENTS`]), past which a create is refused rather than served.
    pub fn environments_are_full(&self) -> bool {
        self.environments.len() >= MAX_ENVIRONMENTS
    }

    /// The id the next environment gets.
    ///
    /// The id is UUID-shaped for a reason the model states: the portal domain of an
    /// environment created without a `domainPrefix` IS its id
    /// (`CreateEnvironmentInput$domainPrefix`: "If you don't specify a prefix, AWS
    /// Assurance uses the environment ID"), and `EnvironmentLookup$domain` accepts "a
    /// domain prefix or UUID" — a `DomainPrefix` (`^[a-z][a-z0-9-]{1,62}[a-z0-9]$`) or a
    /// UUID. A value satisfying `EnvironmentId`, `DomainPrefix` and that UUID form at
    /// once is a lowercase-hex UUID whose first character is a letter, so that is what is
    /// minted: the sequence is written into the first and last groups, and the two groups
    /// are masked to the width they occupy so a long-lived store cannot widen the id past
    /// the 36 characters `EnvironmentId` allows.
    fn mint_environment_id(&mut self) -> String {
        self.next_environment_seq += 1;
        let seq = self.next_environment_seq;
        format!(
            "a{:07x}-0000-4000-8000-{:012x}",
            seq & 0x0fff_ffff,
            seq & 0xffff_ffff_ffff
        )
    }

    /// Mint an id for a new environment, and the ARN composed from it for `region`.
    ///
    /// Reserving the id here, before the caller fills the record, is what keeps the ARN
    /// and the id of one environment in step: both are derived from this one value.
    pub fn next_environment_identity(&mut self, region: &str) -> (String, String) {
        let id = self.mint_environment_id();
        let arn = environment_arn(region, &id);
        (id, arn)
    }

    /// Store a new environment and index it by name and by portal domain.
    ///
    /// `domain` is the environment's portal domain — the supplied `domainPrefix`, or the
    /// environment id when the create named none.
    pub fn insert_environment(&mut self, environment: Environment, domain: &str) {
        let id = environment.environment_id.clone();
        if let Some(name) = environment.environment_name.clone() {
            self.environments_by_name.insert(name, id.clone());
        }
        self.environments_by_domain
            .insert(domain.to_string(), id.clone());
        self.environments.insert(
            id,
            StoredEnvironment {
                environment,
                projects: BTreeMap::new(),
                frameworks: BTreeMap::new(),
            },
        );
    }

    /// Remove the environment a reference names, with everything it holds, and answer the
    /// record that was removed — `None` when this store held no such environment.
    ///
    /// Removing it from the two indexes as well is what makes the deletion complete: no later
    /// lookup by portal domain resolves it, and the name and the domain prefix it claimed are
    /// free for another create. The indexes are cleared by the id they point at rather than by
    /// the removed record's own members, so an environment created without a `domainPrefix` —
    /// whose portal domain is its id and is held in no member of the record — is unindexed too.
    pub fn remove_environment(&mut self, reference: &str) -> Option<StoredEnvironment> {
        let id = environment_id_of(reference).to_string();
        let removed = self.environments.remove(&id)?;
        self.environments_by_name.retain(|_, held| held != &id);
        self.environments_by_domain.retain(|_, held| held != &id);
        Some(removed)
    }
}

/// The environment id a reference names.
///
/// `EnvironmentArn` is modelled
/// `^(arn:aws[a-zA-Z-]*:assurance:[a-z0-9-]+:[0-9]{12}:environment/<id>|<id>)$`
/// (`smithy_query(query="shape",shape="EnvironmentArn")`), so one environment is named
/// either by its whole ARN or by its bare id, and both forms have to resolve to the same
/// record.
pub fn environment_id_of(reference: &str) -> &str {
    reference
        .rsplit_once(":environment/")
        .map_or(reference, |(_, id)| id)
}

/// The ARN of the environment `environment_id` in `region`.
pub fn environment_arn(region: &str, environment_id: &str) -> String {
    ::emulator_server::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("environment/{environment_id}"),
    )
}

/// The region this request was signed for, defaulting to [`DEFAULT_REGION`].
///
/// An environment ARN is region-scoped, and the only region a request carries is the one
/// in its SigV4 credential scope, so that is what an ARN minted while serving it uses.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region)
}

/// Now, truncated to milliseconds, which is the one clock this service reads.
///
/// Truncated so a stored timestamp survives the wire unchanged and a later read reports
/// the same instant the create did.
pub fn now() -> ::aws_smithy_types::DateTime {
    let millis = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        });
    ::aws_smithy_types::DateTime::from_millis(millis)
}

/// How many projects to serve for a `ListProjects` whose `maxResults` member is
/// `max_results`.
///
/// `maxResults` carries no default, so an absent member is "the caller set no bound",
/// which is served with the modelled maximum rather than with an empty page. A supplied
/// bound is already inside the modelled range by the time a handler runs — the boundary
/// validator refuses anything else — and clamping again keeps this total.
pub fn page_size(max_results: Option<i32>) -> usize {
    match max_results {
        None => MAX_PROJECTS_PER_PAGE,
        Some(bound) => usize::try_from(bound)
            .unwrap_or(MAX_PROJECTS_PER_PAGE)
            .clamp(1, MAX_PROJECTS_PER_PAGE),
    }
}

/// One page of an environment's projects, in name order, plus the `nextToken` to continue
/// from — `None` when the page reached the end, which is what tells a client it holds the
/// last page.
///
/// The token is the NAME OF THE FIRST PROJECT NOT RETURNED, and a resumed call starts at
/// the first name at or after the token. Resuming is therefore well defined even when the
/// project the token names was deleted between the two calls: the scan simply carries on
/// at the next name.
pub fn page_of_projects(
    projects: &BTreeMap<String, Project>,
    next_token: Option<&str>,
    page_size: usize,
) -> (Vec<ProjectSummary>, Option<String>) {
    let mut page = Vec::new();
    // The token is sought rather than scanned past: the map is ordered by the very key
    // the token carries, so a resumed call starts at the first name at or after it.
    let resume_at = next_token.unwrap_or_default().to_string();
    for (name, project) in projects.range(resume_at..) {
        if page.len() == page_size {
            return (page, Some(name.clone()));
        }
        page.push(ProjectSummary {
            project: project.name.clone(),
        });
    }
    (page, None)
}

/// How this service states that it was mounted on an engine holding no store for it —
/// the one failure a handler cannot serve a request through.
pub fn no_store_message() -> String {
    "the Assurance emulator has no state store attached".to_string()
}

/// How this service states that the environment a request named does not exist.
///
/// AWS's template for a resource that was not found: the fixed text naming the kind of
/// resource, then the identifier the request asked for — here the environment id, which is
/// what names one environment whether the request addressed it by its bare id or by the ARN
/// composed from it (see [`environment_id_of`]), so one wording serves both arms of a
/// reference.
pub fn environment_not_found_message(reference: &str) -> String {
    format!("Environment not found: {}", environment_id_of(reference))
}

/// How this service states that no environment publishes its portal under the domain a lookup
/// named.
///
/// The not-found template names the IDENTIFIER of the resource that was not found, and an
/// environment's identifier is its id. A lookup by portal domain that resolves to nothing has no
/// id to name — the domain is the key the environment was sought by, not the identity of
/// anything this store holds — so this refusal is the fixed text alone.
pub fn environment_not_found_by_domain_message() -> String {
    "Environment not found".to_string()
}

/// How this service states that the project a request named does not exist.
///
/// The same template, with the project name the request asked for. A project is named within
/// its environment, which the request addressed separately, so the sentence names the project
/// alone.
pub fn project_not_found_message(project: &str) -> String {
    format!("Project not found: {project}")
}

/// How this service states that the framework a request named does not exist, where the
/// request names the framework and the operation reports on it rather than changing it.
///
/// AWS's template for a framework: the fixed text "Framework not found: " and the name the
/// request asked for. The name alone identifies it in the sentence — neither the version nor
/// the environment is named — so one wording serves every framework a request can name,
/// custom or managed.
pub fn framework_not_found_message(framework: &str) -> String {
    format!("Framework not found: {framework}")
}

/// How this service states that the framework VERSION a request addressed for a change of the
/// framework record itself does not exist.
///
/// An operation that changes the framework record — a publish that moves its release status,
/// an update that rewords it — addresses one version of one name, so its refusal names the
/// identity the request addressed: the same fixed text as [`framework_not_found_message`],
/// then the fixed text " version " and the version the request asked for. A caller can then
/// tell a name it never created from a version of a name it did.
pub fn framework_version_not_found_message(framework: &str, version: &str) -> String {
    format!(
        "{} version {version}",
        framework_not_found_message(framework)
    )
}

/// How this service states that the framework version a publish addressed holds no controls,
/// so there is nothing for a published framework to assess against.
///
/// The sentence names the version the request addressed and what to do about it, because the
/// caller's next call is the create of the control it is missing.
pub fn empty_framework_message(framework: &str, version: &str) -> String {
    format!(
        "Framework {framework} version {version} has no controls. Add at least one control \
         before publishing it"
    )
}

/// How this service states that the framework version a delete addressed is not empty yet.
///
/// `DeleteFramework`: "A framework in PENDING status must be empty (no control groups or
/// controls) before you delete it. Otherwise, you receive a ConflictException." The sentence
/// follows the template this service words a framework's state in — the fixed text naming the
/// kind of resource and the state it is in, then the identity the request addressed, which for
/// a framework is its name together with its version.
pub fn framework_not_empty_message(framework: &str, version: &str) -> String {
    format!("Framework not empty: {framework} version {version}")
}

/// How this service states that the environment already holds that framework version.
///
/// AWS's template for a resource that already exists, in the same form as the not-found one:
/// the fixed text naming the kind of resource and the state it is in, then the identity the
/// request addressed — for a framework its name together with its version, which is what every
/// framework operation names one by. The environment the request scoped the create to is not
/// named: it is a separate member of the same request, not part of the framework's identity.
pub fn framework_conflict_message(framework: &str, version: &str) -> String {
    format!("Framework already exists: {framework} version {version}")
}

/// How this service states that the control group a request named does not exist within the
/// framework version it named.
///
/// AWS's template for a resource that was not found: the fixed text naming the kind of
/// resource, then the identifier the request asked for — here the `controlId`, which is what
/// names a group within its framework version.
pub fn control_group_not_found_message(control_id: &str) -> String {
    format!("Control group not found: {control_id}")
}

/// How this service states that the framework version already holds a control group under
/// that identifier.
///
/// AWS's template for a resource that already exists, in the same form as the not-found one:
/// the fixed text naming the kind of resource, then the identifier from the request.
pub fn control_group_conflict_message(control_id: &str) -> String {
    format!("Control group already exists: {control_id}")
}

/// How this service states that a framework version holds as many control groups as it may.
pub fn control_group_quota_message(framework: &str, version: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_CONTROL_GROUPS_PER_FRAMEWORK} control \
         groups for framework {framework} version {version}. Review your quota and request an \
         increase if needed."
    )
}

/// How this service states that an environment holds as many frameworks as it may.
pub fn framework_quota_message(environment_id: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_FRAMEWORKS_PER_ENVIRONMENT} frameworks \
         for environment {environment_id}. Review your quota and request an increase if \
         needed."
    )
}

/// Whether `framework` names one of AWS's own MANAGED frameworks rather than a custom one.
///
/// `Framework$frameworkName`: "Names that begin with AWS: are reserved for AWS managed
/// frameworks", so a name under that prefix resolves to AWS's own catalogue — which no create
/// mints into ([`FRAMEWORK_TYPE_CUSTOM`]) and which this emulator publishes nothing in, so
/// there is never a managed framework for such a name to be.
pub fn names_a_managed_framework(framework: &str) -> bool {
    framework.starts_with(RESERVED_FRAMEWORK_NAME_PREFIX)
}

/// How this service states that another environment already carries the name a create
/// asked for.
///
/// The same template as every other already-exists refusal: the fixed text naming the kind of
/// resource and the state it is in, then the identifier the request asked for — here the
/// environment name the create supplied.
pub fn environment_name_conflict_message(name: &str) -> String {
    format!("Environment already exists: {name}")
}

/// How this service states that another environment already publishes its portal under
/// the domain prefix a create asked for.
///
/// The portal domain is an environment's other identifier — `EnvironmentLookup$domain` resolves
/// one by it — so the refusal names the kind of resource that already exists and the domain
/// prefix the create asked for, in the same template as the name conflict above.
pub fn domain_prefix_conflict_message(domain_prefix: &str) -> String {
    format!("Environment already exists: {domain_prefix}")
}

/// Whether `project` names the environment's own system-managed project rather than one a
/// caller may own.
///
/// The reserved name is matched without regard to case: AWS refuses a create under it in any
/// case, so an environment's project listing carries no case variant of it either, and a
/// caller cannot reach a writable project by re-casing the reserved name.
pub fn names_the_system_managed_project(project: &str) -> bool {
    project.eq_ignore_ascii_case(SYSTEM_MANAGED_PROJECT_NAME)
}

/// How this service states that the reserved project belongs to the environment itself.
///
/// The sentence is fixed text — it names no value from the request, because the only project
/// it is ever worded about is the one reserved name — and it states every operation the
/// reservation refuses, which is what tells a caller the project is not theirs to manage.
pub fn system_managed_project_message() -> String {
    format!(
        "The {SYSTEM_MANAGED_PROJECT_NAME} project is system-managed and cannot be created, \
         updated, or deleted."
    )
}

/// The filter names a resource filter's `name:value` token may be written under.
///
/// `ResourceFilter` is "a resource filter that uses AWS Resource Explorer query syntax"
/// (`smithy_query(query="shape",shape="ResourceFilter")`), whose query is whitespace-separated
/// tokens: free-form text, or one of Resource Explorer's filter names followed by `:` and the
/// values to match. These are those filter names, as Resource Explorer's search-query syntax
/// documents them; a token under any other name names a property nothing can be searched by,
/// and is refused (see [`forbidden_filter_token`]).
pub const RESOURCE_FILTER_NAMES: [&str; 8] = [
    "arn",
    "id",
    "region",
    "resourcetype",
    "service",
    "tag",
    "tag.key",
    "tag.value",
];

/// The first token of `filters` that names a property no resource filter may be written
/// under — `None` when every token of every filter is free-form text or one of
/// [`RESOURCE_FILTER_NAMES`].
///
/// A token is a run of non-whitespace characters. One carrying a `:` is a filter term, and
/// what precedes the first `:` is the name it filters on, with a leading `-` — Resource
/// Explorer's exclusion operator — belonging to the operator rather than to the name. A token
/// with no `:` is free-form text, which matches resources rather than naming a property, so
/// there is nothing in it to refuse.
pub fn forbidden_filter_token(filters: &[String]) -> Option<&str> {
    filters.iter().flat_map(|filter| filter.split_whitespace()).find(|token| {
        token.split_once(':').is_some_and(|(name, _)| {
            let name = name.strip_prefix('-').unwrap_or(name);
            !RESOURCE_FILTER_NAMES
                .iter()
                .any(|allowed| name.eq_ignore_ascii_case(allowed))
        })
    })
}

/// How this service states that a resource filter names a property it cannot filter on.
///
/// The sentence names the whole TOKEN the request carried — the name together with the values
/// written after it — because that is the part of the filter the caller has to rewrite, and
/// the rest is fixed text.
pub fn forbidden_filter_prefix_message(token: &str) -> String {
    format!("Forbidden filter prefix in token: {token}")
}

/// How this service states that this store holds as many environments as it may.
///
/// The limit is [`MAX_ENVIRONMENTS`], and the sentence names it so a caller can act on
/// the refusal from the message alone.
pub fn environment_quota_message() -> String {
    format!(
        "The request would exceed the quota of {MAX_ENVIRONMENTS} environments for this \
         account. Review your quota and request an increase if needed."
    )
}

/// How this service states that an environment holds as many projects as it may.
pub fn project_quota_message(environment_id: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_PROJECTS_PER_ENVIRONMENT} projects for \
         environment {environment_id}. Review your quota and request an increase if needed."
    )
}

/// How this service states that an environment may be scoped to organizational units
/// only when it evaluates an organization.
///
/// `CreateEnvironmentInput$organizationalUnitIds`: "Only valid when the environment scope
/// is ORGANIZATION."
pub fn organizational_unit_scope_message() -> String {
    format!(
        "organizationalUnitIds is valid only when environmentScope is \
         {ORGANIZATION_ENVIRONMENT_SCOPE}."
    )
}

/// The confirmation a `DeleteProject` answers with.
///
/// `DeleteProjectOutput$message` is "A human-readable confirmation message describing the
/// deletion result", so it names the project this call removed. A repeat of the call finds
/// no project of that name to remove and is answered as a project that is not found, so
/// this confirmation is only ever worded about a project that existed.
///
/// The wording is the same template the refusals above follow: the fixed text naming the kind
/// of resource and the state the call left it in, then the identifier the request asked for.
pub fn project_deleted_message(project: &str) -> String {
    format!("Project deleted: {project}")
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsAssuranceAssuranceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsAssuranceAssuranceState>)
}
