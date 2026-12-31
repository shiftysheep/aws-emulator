// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-applicationinsights-ec2windowsbarleyservice service.
//!
//! Holds the application + component registry the handlers in `src/ops/` read and
//! write, and the pure helpers that turn a stored record into the shapes those
//! handlers return. Keeping the record -> shape mapping here is what makes
//! `CreateApplication`, `DescribeApplication` and `ListApplications` report the
//! SAME `ApplicationInfo` for one stored application instead of three
//! hand-assembled ones that can drift.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::time::{Duration, SystemTime};

use crate::ops::types::{ApplicationComponent, ApplicationInfo};

pub mod ec2;
pub mod resource_groups;
pub mod tags;

/// The region a request is attributed to when it carries no SigV4 credential
/// scope. `emulator_server::emulator_arn`'s own documentation names `us-east-1`
/// as the emulator default.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The region this request was signed for, which is the region every resource it
/// resolves in another service belongs to.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// What Application Insights answers when the resource group a request names is
/// not a group of the account: the group name from the request, and the account
/// the caller is in.
pub fn resource_group_missing_message(resource_group_name: &str) -> String {
    format!(
        "Resource Group with name {resource_group_name} does not exist in {}",
        ::engine::emulator_account_id()
    )
}

/// What Application Insights answers when no application it monitors answers to
/// the resource group a request named — the whole sentence, with no variable part:
/// the request already names the group, and the answer is only that nothing here
/// monitors it.
pub const APPLICATION_MISSING_MESSAGE: &str = "Application does not exist";

/// What Application Insights answers when the application exists and holds no
/// custom component of the name a request asked for: the component name and the
/// resource group, both from the request.
pub fn component_missing_message(component_name: &str, resource_group_name: &str) -> String {
    format!("Custom component {component_name} does not exist for {resource_group_name}")
}

/// What Application Insights answers a request that would group anything other
/// than EC2 instances into a custom component.
pub const ONLY_EC2_INSTANCES_MESSAGE: &str = "Only EC2 Instance can be grouped.";

/// What Application Insights answers a request that would group a resource one
/// custom component of the application already holds: the ARN the request named,
/// in the sentence's one variable place.
///
/// A resource belongs to ONE component of an application, so the second request
/// to group it is refused rather than moving it or copying it.
pub fn resource_already_grouped_message(resource_arn: &str) -> String {
    format!("Component {resource_arn} is grouped in another component.")
}

/// What Application Insights answers a request whose `AccountId` names an account
/// other than the caller's: the caller's account and the one it asked for.
pub fn foreign_account_message(requested_account_id: &str) -> String {
    format!(
        "Account {} is not able to access applications that belong to account {requested_account_id}",
        ::engine::emulator_account_id()
    )
}

/// The account whose applications a request asks for, when that is NOT the
/// caller's own account.
///
/// `AccountId` selects the owner of the resource groups an operation reads, and
/// this emulator serves exactly one account: the caller can only read its own
/// applications, so any other account it names is refused rather than answered
/// from local state. A request that names none asks for the caller's own.
pub fn foreign_account(account_id: Option<&str>) -> Option<&str> {
    account_id.filter(|asked| *asked != ::engine::emulator_account_id())
}

/// `LifeCycle` an application carries while Application Insights is still
/// onboarding the resources it was created over.
pub const LIFE_CYCLE_CREATING: &str = "CREATING";

/// `LifeCycle` an application carries once onboarding has finished and no
/// component of it is monitored: it is onboarded, and nothing about it is
/// configured for monitoring yet.
pub const LIFE_CYCLE_NOT_CONFIGURED: &str = "NOT_CONFIGURED";

/// `LifeCycle` an application carries once at least one of its components is
/// monitored. `LifeCycle` is an unconstrained string in the model
/// (`smithy_query(query="shape",shape="ApplicationInfo")`), so these three are
/// the emulator's own vocabulary.
pub const LIFE_CYCLE_ACTIVE: &str = "ACTIVE";

/// `Tier` a component carries until a configuration gives it a stack tier.
/// `DEFAULT` is a member of the model's `Tier` enum
/// (`smithy_query(query="shape",shape="Tier")`).
pub const TIER_DEFAULT: &str = "DEFAULT";

/// `GroupingType` value that asks for an application covering the whole account.
/// The only member of the model's `GroupingType` enum.
pub const GROUPING_TYPE_ACCOUNT_BASED: &str = "ACCOUNT_BASED";

/// `DiscoveryType` of an application onboarded from one resource group.
pub const DISCOVERY_TYPE_RESOURCE_GROUP_BASED: &str = "RESOURCE_GROUP_BASED";

/// `DiscoveryType` of an application onboarded from every resource in the
/// account. Both values are members of the model's `DiscoveryType` enum.
pub const DISCOVERY_TYPE_ACCOUNT_BASED: &str = "ACCOUNT_BASED";

/// How long after `CreateApplication` the onboarding that call started is due to
/// finish.
///
/// CHOSEN, not documented: AWS publishes no onboarding duration, so this is the
/// emulator's own span, the one every clock-owed transition in this tree uses. It
/// is deliberately non-zero, so a caller that reads the application straight back
/// still observes `CREATING`, and it is stored as a due instant on the
/// application rather than waited for.
pub const ONBOARDING_SPAN: Duration = Duration::from_secs(3);

/// Page size `ListApplications` / `ListComponents` use when the caller names no
/// `MaxResults`, and the largest either accepts: the modelled range of the
/// `MaxResults` member (`MaxEntities`) is 1..40.
pub const MAX_PAGE_SIZE: i32 = 40;

/// What Application Insights answers a `NextToken` it cannot read.
///
/// A pagination token carries a WRAPPED PAYLOAD, and the first field of that
/// payload says which wrapping schema the rest of it is written in. A token this
/// service did not issue declares a schema it does not write, so the refusal
/// names the operation that was called and the schema id read off the token —
/// both taken from the request, nothing stored.
pub fn invalid_next_token_message(operation: &str, token: &str) -> String {
    format!(
        "Pagination token exception in operation '{operation}': invalid payload wrapping schema {}",
        token_wrapping_schema(token)
    )
}

/// The wrapping schema a pagination token's payload declares: the 16-bit signed
/// big-endian integer its first two bytes carry.
///
/// A token is base64 text, so the first FOUR characters of that text are the one
/// group the two bytes come from. Characters outside the alphabet are not part of
/// the payload, and the two alphabets (standard and URL-safe) encode the same
/// bits, so the text is reduced to the standard alphabet before it is decoded. A
/// payload shorter than one group declares the schema that group does, with the
/// bits it does not carry unset — so every token this service refuses reports the
/// schema its payload begins with.
fn token_wrapping_schema(token: &str) -> i16 {
    /// The character a zero sextet is written as: what a group the token does not
    /// fill out is padded with.
    const ZERO: char = 'A';

    let group: String = token
        .chars()
        .filter_map(|character| match character {
            // The URL-safe alphabet's last two characters, as the standard
            // alphabet writes the same two values.
            '-' => Some('+'),
            '_' => Some('/'),
            'A'..='Z' | 'a'..='z' | '0'..='9' | '+' | '/' => Some(character),
            _ => None,
        })
        .take(4)
        .collect();
    let group: String = group
        .chars()
        .chain(::std::iter::repeat(ZERO))
        .take(4)
        .collect();
    let payload = ::base64::Engine::decode(&::base64::engine::general_purpose::STANDARD, group)
        .unwrap_or_default();
    i16::from_be_bytes([
        payload.first().copied().unwrap_or_default(),
        payload.get(1).copied().unwrap_or_default(),
    ])
}

/// How many applications the store holds before `CreateApplication` refuses.
///
/// Amazon CloudWatch Application Insights publishes an adjustable quota on
/// applications per account per Region, and this emulator models neither Service
/// Quotas nor an account's adjustments — so this is the emulator's OWN bound on
/// the store rather than a claim about any account's limit. It is set far above
/// any workflow an emulator serves, and it is what stops the state growing
/// without end: every record it holds is released by `DeleteApplication`, which
/// drops that application's components with it.
pub const APPLICATION_QUOTA: usize = 1_000;

/// How many components one application holds before `CreateComponent` refuses.
/// The emulator's own bound, for the same reason as [`APPLICATION_QUOTA`], and
/// released with the application that holds them.
pub const COMPONENT_QUOTA: usize = 500;

/// How many resource ARNs one component stores. `ResourceList` carries no
/// modelled length bound and is kept verbatim, so this is the emulator's own
/// bound on what a single request may add to the store.
pub const COMPONENT_RESOURCE_QUOTA: usize = 1_000;

/// Marker every `NextToken` this service issues carries, so a token the service
/// did not mint is refused rather than read as a key. Without it any even-length
/// hex string would decode to some key and silently resume paging there.
const TOKEN_MARKER: &str = "applicationinsights:v1:";

/// What every ARN begins with, which is what tells a component NAMED BY ITS
/// RESOURCE'S ARN from one named by hand: `ComponentName` admits either form
/// (`@pattern ^(?:^[\d\w\-_\.+]*$)|(?:^arn:aws(-\w+)*:…)$`,
/// `smithy_query(query="shape",shape="ApplicationComponent")`), and the two are
/// disjoint — a hand-given name carries no colon.
const ARN_PREFIX: &str = "arn:";

/// One application, keyed in [`ComAmazonawsApplicationinsightsEc2windowsbarleyserviceState::applications`]
/// by its `ResourceGroupName`.
#[derive(Debug, Clone)]
pub struct Application {
    /// The resource group the application was created over; also its key.
    pub resource_group_name: String,
    /// The account that owns the application — this emulator's single account.
    pub account_id: String,
    pub ops_center_enabled: Option<bool>,
    pub cwe_monitor_enabled: Option<bool>,
    pub auto_config_enabled: Option<bool>,
    pub ops_item_sns_topic_arn: Option<String>,
    pub sns_notification_arn: Option<String>,
    pub attach_missing_permission: Option<bool>,
    /// How the application was onboarded; see [`discovery_type_for`].
    pub discovery_type: Option<String>,
    /// User-side issues blocking monitoring. Nothing blocks an emulated
    /// application, so it stays absent until a configuration slice sets it.
    pub remarks: Option<String>,
    /// The tags this application carries, keyed by tag key — what
    /// `CreateApplication` was given, plus every later `TagResource` write and
    /// minus every `UntagResource` one. Keyed because a tag key carries exactly
    /// one value on a resource ([`tags`]), so one key cannot hold two entries,
    /// and a read reports them in key order.
    pub tags: BTreeMap<String, String>,
    /// Components keyed by `ComponentName`; a `BTreeMap` so a list is in a
    /// stable order and a pagination token resolves against it.
    pub components: BTreeMap<String, Component>,
    /// When onboarding is due to finish: the instant the create call made
    /// `LifeCycle` move off `CREATING`. Stored, so nothing sleeps and every
    /// reader computes the same answer from the clock.
    pub onboarded_at: SystemTime,
}

impl Application {
    /// The `LifeCycle` at `now`, computed from the onboarding the clock owes and
    /// from the components this application holds — never from the act of
    /// reading:
    ///
    /// * `CREATING` while the onboarding the create started is still outstanding;
    /// * `NOT_CONFIGURED` once onboarded while no component is monitored, which
    ///   is what a client branches on to decide the application still needs
    ///   configuring;
    /// * `ACTIVE` once any component is monitored, which only a component
    ///   configuration turns on.
    pub fn life_cycle(&self, now: SystemTime) -> &'static str {
        if now < self.onboarded_at {
            LIFE_CYCLE_CREATING
        } else if self.is_monitored() {
            LIFE_CYCLE_ACTIVE
        } else {
            LIFE_CYCLE_NOT_CONFIGURED
        }
    }

    /// Whether any component of this application is monitored.
    pub fn is_monitored(&self) -> bool {
        self.components.values().any(|component| component.monitor)
    }

    /// The first resource of `resources` that a CUSTOM component of this
    /// application already covers, or `None` when none of them is grouped yet.
    ///
    /// A resource of the application's resource group belongs to ONE component —
    /// its own standalone one or a custom one — so a resource a custom component
    /// already holds cannot be grouped into a second: that is the refusal
    /// [`resource_already_grouped_message`] words. A DISCOVERED component is not
    /// an obstacle, because grouping its resource is exactly what takes that
    /// standalone component away ([`Self::ungroup_discovered`]).
    pub fn grouped_in_another_component(&self, resources: &[String]) -> Option<String> {
        resources
            .iter()
            .find(|resource_arn| {
                self.components.values().any(|component| {
                    component.origin == ComponentOrigin::Custom
                        && component
                            .resource_list
                            .iter()
                            .any(|held| held == *resource_arn)
                })
            })
            .cloned()
    }

    /// Drop the DEFAULT components standing for `resources`, because a custom
    /// component now groups them.
    ///
    /// A resource of the application's resource group is a component of the
    /// application either on its own or as part of a custom component, never
    /// both: a resource grouped into a custom component stops being a standalone
    /// one. Only a component onboarding discovered is dropped — a custom
    /// component is never removed by another create — and only the one standing
    /// for exactly the grouped resource.
    pub fn ungroup_discovered(&mut self, resources: &[String]) {
        for resource_arn in resources {
            let discovered = self
                .components
                .get(resource_arn)
                .is_some_and(|component| component.origin == ComponentOrigin::Discovered);
            if discovered {
                self.components.remove(resource_arn);
            }
        }
    }

    /// The `ApplicationInfo` every operation that reports this application
    /// returns, built only from what is stored plus the clock.
    pub fn info(&self, now: SystemTime) -> ApplicationInfo {
        ApplicationInfo {
            account_id: Some(self.account_id.clone()),
            resource_group_name: Some(self.resource_group_name.clone()),
            life_cycle: Some(self.life_cycle(now).to_string()),
            ops_item_sns_topic_arn: self.ops_item_sns_topic_arn.clone(),
            sns_notification_arn: self.sns_notification_arn.clone(),
            ops_center_enabled: self.ops_center_enabled,
            cwe_monitor_enabled: self.cwe_monitor_enabled,
            remarks: self.remarks.clone(),
            auto_config_enabled: self.auto_config_enabled,
            discovery_type: self.discovery_type.clone(),
            attach_missing_permission: self.attach_missing_permission,
        }
    }
}

/// Where a component came from: a resource the application's resource group
/// resolved to, or a `CreateComponent` call that grouped resources by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentOrigin {
    /// A DEFAULT (standalone) component: one resource of the application's
    /// resource group, onboarded when the application was created.
    Discovered,
    /// A CUSTOM component: the resources one `CreateComponent` call grouped.
    Custom,
}

/// One component of an application, keyed in [`Application::components`] by its
/// `ComponentName`.
#[derive(Debug, Clone)]
pub struct Component {
    pub component_name: String,
    /// The ARNs the component groups: the resources `CreateComponent` supplied,
    /// or the single resource a discovered component stands for.
    pub resource_list: Vec<String>,
    /// The single resource type the grouped ARNs name; see [`resource_type_of`].
    pub resource_type: Option<String>,
    /// The operating system of the component. Nothing in this emulator's state
    /// says what a grouped resource runs, so it stays absent rather than being
    /// guessed.
    pub os_type: Option<String>,
    /// The stack tier; [`TIER_DEFAULT`] until a configuration sets one.
    pub tier: String,
    /// Whether the component is monitored. A component is monitored once its
    /// configuration says so (`UpdateComponentConfiguration`), and an
    /// application is `ACTIVE` once any of its components is.
    pub monitor: bool,
    /// Whether the component has logs configured for monitoring; absent until a
    /// configuration sets it.
    pub component_remarks: Option<String>,
    /// The escaped JSON configuration the last `UpdateComponentConfiguration`
    /// stored, reported back by `DescribeComponentConfiguration`; absent for a
    /// component nothing has configured.
    pub component_configuration: Option<String>,
    /// Whether this component was discovered from the resource group or grouped
    /// by a `CreateComponent` call; see [`ComponentOrigin`].
    pub origin: ComponentOrigin,
}

impl Component {
    /// The single resource this component STANDS FOR, when it stands for one: the
    /// resource whose own ARN names the component (what a component Application
    /// Insights DISCOVERED from the application's resource group is named by), or
    /// the one resource a component that groups exactly one resource holds.
    ///
    /// `None` for a component that groups SEVERAL resources, which stands for no
    /// single resource of the account — those are what [`Self::grouped_resources`]
    /// reports instead.
    ///
    /// Only a DISCOVERED component is read from its NAME: `ComponentName` admits the
    /// ARN form for a hand-named component too, and a custom component named by an
    /// ARN still groups whatever resources its create supplied, so the name alone
    /// cannot decide what such a component is made up of.
    pub fn standalone_resource(&self) -> Option<&str> {
        if self.origin == ComponentOrigin::Discovered
            && self.component_name.starts_with(ARN_PREFIX)
        {
            return Some(self.component_name.as_str());
        }
        match self.resource_list.as_slice() {
            [only] => Some(only.as_str()),
            _ => None,
        }
    }

    /// The resources this component is MADE UP OF, as a report of the component
    /// itself carries them: the resources it groups when it groups more than one,
    /// and NO resource for a component that stands for a single one — that
    /// resource is the component ([`Self::standalone_resource`]), not something it
    /// is made up of.
    pub fn grouped_resources(&self) -> Vec<String> {
        match self.standalone_resource() {
            Some(_) => Vec::new(),
            None => self.resource_list.clone(),
        }
    }

    /// The workloads DETECTED in this component, keyed by workload name.
    ///
    /// Nothing in this emulator's state attaches a workload to a component yet —
    /// the workload surface (`AddWorkload` and the operations beside it) is a later
    /// slice and still answers 501 — so a component carries none rather than an
    /// invented one. Both the detected-workload report and the served flag saying
    /// whether the component carries MORE THAN ONE workload are read off this one
    /// answer, so they can never disagree.
    pub fn detected_workloads(&self) -> BTreeMap<String, BTreeMap<String, String>> {
        BTreeMap::new()
    }

    /// The `ApplicationComponent` every operation that reports this component
    /// returns, built only from what is stored.
    pub fn describe(&self) -> ApplicationComponent {
        let detected = self.detected_workloads();
        ApplicationComponent {
            component_name: Some(self.component_name.clone()),
            component_remarks: self.component_remarks.clone(),
            resource_type: self.resource_type.clone(),
            os_type: self.os_type.clone(),
            tier: Some(self.tier.clone()),
            monitor: Some(self.monitor),
            multi_workload: Some(detected.len() > 1),
            resource_arn: self.standalone_resource().map(str::to_string),
            resource_list: Some(self.grouped_resources()),
            detected_workload: (!detected.is_empty()).then(|| {
                detected
                    .into_iter()
                    .map(|(workload, attributes)| {
                        (workload, attributes.into_iter().collect())
                    })
                    .collect()
            }),
        }
    }

    /// The `ComponentConfiguration` a read of this component's monitoring
    /// configuration reports: the escaped JSON the last
    /// `UpdateComponentConfiguration` stored, and NO CONFIGURATION CONTENT — an
    /// empty value — for a component nothing has configured.
    ///
    /// The value is "the escaped JSON of the configuration"
    /// (`smithy_query(query="operation",operation="DescribeComponentConfiguration")`),
    /// so it is whatever a configuration call wrote and nothing else: a component
    /// with no stored configuration has no configuration document to report, and
    /// reporting one anyway would make an unconfigured component indistinguishable
    /// from one configured with an empty document. The recommended configuration
    /// an unconfigured component could be given is a different read
    /// (`DescribeComponentConfigurationRecommendation`), not a value this one
    /// composes. Reporting the member with no content, rather than leaving it
    /// out, is what the recorded wire response for an unconfigured component
    /// carries: the member is present and empty there, even though the shape
    /// constrains the value to a minimum length of one, so a read of an
    /// unconfigured component reports no content instead of no member.
    pub fn reported_configuration(&self) -> String {
        self.component_configuration.clone().unwrap_or_default()
    }
}

/// The longest `ComponentName` the model admits (length 1..1011), which a
/// discovered component's name — the resource's own ARN — has to fit: a resource
/// whose ARN is longer than this has no name a component could report, so
/// onboarding leaves it out rather than answering a name the member forbids.
pub const MAX_COMPONENT_NAME: usize = 1011;

/// The DEFAULT (standalone) components an application onboards from the
/// resources its resource group resolves to.
///
/// One component per resource, keyed and named by that resource's own ARN,
/// covering that resource and the volumes attached to it
/// ([`ec2::with_attached_volumes`]), in the `DEFAULT` tier and UNMONITORED — a
/// component is monitored once a configuration says so. Bounded by
/// [`COMPONENT_QUOTA`], the same ceiling `CreateComponent` holds one
/// application's components to.
///
/// A resource that is PART OF another onboarded resource is not a component of
/// its own: a volume attached to an onboarded instance is covered by that
/// instance's component ([`ec2::attached_volumes`] is what says which), so a
/// group that resolves to both reports one component, not two. Every other
/// resource the group resolves to is onboarded whatever its type, because which
/// resources the application covers is the group's answer and not this service's.
pub fn onboarded_components(
    members: &[resource_groups::GroupMember],
    attachments: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Component> {
    // The volumes the instances of this membership already carry: each is part of
    // its instance's component, so it is not onboarded as one of its own.
    let covered: BTreeSet<&String> = members
        .iter()
        .filter_map(|member| attachments.get(&member.resource_arn))
        .flatten()
        .collect();
    members
        .iter()
        .filter(|member| {
            !member.resource_arn.is_empty()
                && member.resource_arn.len() <= MAX_COMPONENT_NAME
                && !covered.contains(&member.resource_arn)
        })
        .take(COMPONENT_QUOTA)
        .map(|member| {
            (
                member.resource_arn.clone(),
                discovered_component(
                    &member.resource_arn,
                    member.resource_type.as_deref(),
                    ec2::with_attached_volumes(&member.resource_arn, attachments),
                ),
            )
        })
        .collect()
}

/// The DEFAULT component one resource of the application's resource group is
/// onboarded as, covering `resources` — that resource and whatever is part of it.
pub fn discovered_component(
    resource_arn: &str,
    resource_type: Option<&str>,
    resources: Vec<String>,
) -> Component {
    Component {
        component_name: resource_arn.to_string(),
        resource_list: resources,
        resource_type: component_resource_type(resource_type, resource_arn),
        os_type: None,
        tier: TIER_DEFAULT.to_string(),
        monitor: false,
        component_remarks: None,
        component_configuration: None,
        origin: ComponentOrigin::Discovered,
    }
}

/// The `ResourceType` a discovered component reports: the type Resource Groups
/// reported for the resource, falling back to the one this service derives from
/// the ARN itself ([`resource_type_of_arn`]) when the listing named none.
///
/// A reported value is kept only when it satisfies the modelled
/// `ApplicationComponent$ResourceType` constraints (1..50 characters matching
/// `^[0-9a-zA-Z:_]*$`, `smithy_query(query="shape",shape="ApplicationComponent")`),
/// so a component never reports a type the member does not admit.
fn component_resource_type(reported: Option<&str>, resource_arn: &str) -> Option<String> {
    reported
        .filter(|reported| is_reportable_resource_type(reported))
        .map(str::to_string)
        .or_else(|| resource_type_of_arn(resource_arn).map(str::to_string))
}

/// Whether `value` is inside the modelled `ResourceType` constraints.
fn is_reportable_resource_type(value: &str) -> bool {
    let length = value.chars().count();
    (1..=50).contains(&length)
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == ':' || character == '_'
        })
}

/// The `DiscoveryType` an application gets from the `GroupingType` its create
/// call named: `ACCOUNT_BASED` onboards every resource in the account, anything
/// else onboards the named resource group.
pub fn discovery_type_for(grouping_type: Option<&str>) -> &'static str {
    if grouping_type == Some(GROUPING_TYPE_ACCOUNT_BASED) {
        DISCOVERY_TYPE_ACCOUNT_BASED
    } else {
        DISCOVERY_TYPE_RESOURCE_GROUP_BASED
    }
}

/// The `ResourceType` an EC2 instance carries, as the resource-type vocabulary
/// `ApplicationComponent$ResourceType` documents names it.
pub const RESOURCE_TYPE_EC2_INSTANCE: &str = "AWS::EC2::Instance";

/// Whether `arn` names an EC2 instance.
///
/// A CUSTOM component groups standalone instances to monitor
/// (`smithy_query(query="operation",operation="CreateComponent")`: "Creates a
/// custom component by grouping similar standalone instances to monitor"), so
/// this is what decides whether a resource a request asks to group may be
/// grouped at all.
pub fn is_ec2_instance(arn: &str) -> bool {
    resource_type_of_arn(arn) == Some(RESOURCE_TYPE_EC2_INSTANCE)
}

/// The resource type a component reports, derived from the ARNs it groups.
///
/// The supported set is the one the `ApplicationComponent$ResourceType` member
/// documents — "Supported resource types include EC2 instances, Auto Scaling
/// group, Classic ELB, Application ELB, and SQS Queue"
/// (`smithy_query(query="shape",shape="ApplicationComponent")`). A component
/// whose resources are not all of one supported type has no single type to
/// report, so the member stays absent rather than naming one of them.
///
/// A CUSTOM component groups EC2 instances only ([`is_ec2_instance`]), so one
/// reports their type; the rest of that set is what a component Application
/// Insights discovers from the resource group itself can carry.
pub fn resource_type_of(resources: &[String]) -> Option<String> {
    let mut kinds = resources.iter().map(|arn| resource_type_of_arn(arn));
    let first = kinds.next()??;
    kinds
        .all(|other| other == Some(first))
        .then(|| first.to_string())
}

/// The AWS resource type one ARN names, for the types Application Insights
/// supports; `None` for an ARN of any other type, or one that is not an ARN.
///
/// Every returned value satisfies the `ResourceType` member's modelled
/// constraints (1..50 characters matching `^[0-9a-zA-Z:_]*$`).
fn resource_type_of_arn(arn: &str) -> Option<&'static str> {
    // arn:<partition>:<service>:<region>:<account>:<resource>
    let mut fields = arn.splitn(6, ':');
    let (
        "arn",
        Some(_partition),
        Some(service),
        Some(_region),
        Some(_account),
        Some(resource),
    ) = (
        fields.next()?,
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    )
    else {
        return None;
    };
    // The resource portion is either `<kind>/<id>`, `<kind>:<id>`, or a bare
    // name (SQS queues), so the kind is its first segment under either separator.
    let kind = resource.split(['/', ':']).next().unwrap_or(resource);
    match (service, kind) {
        ("ec2", "instance") => Some(RESOURCE_TYPE_EC2_INSTANCE),
        ("autoscaling", "autoScalingGroup") => Some("AWS::AutoScaling::AutoScalingGroup"),
        // One ARN kind covers both load balancers; only the v2 (Application and
        // Network) ones carry a type segment after `loadbalancer/`.
        ("elasticloadbalancing", "loadbalancer") => {
            let detail = resource.strip_prefix("loadbalancer/").unwrap_or("");
            if detail.starts_with("app/") || detail.starts_with("net/") {
                Some("AWS::ElasticLoadBalancingV2::LoadBalancer")
            } else {
                Some("AWS::ElasticLoadBalancing::LoadBalancer")
            }
        }
        ("sqs", _) => Some("AWS::SQS::Queue"),
        _ => None,
    }
}

/// One page of a keyed collection, plus the token that continues it.
#[derive(Debug)]
pub struct Page<'a, V> {
    /// The values on this page, in key order.
    pub values: Vec<&'a V>,
    /// The token a caller passes as `NextToken` to continue; `None` on the last
    /// page.
    pub next_token: Option<String>,
}

/// Take one page of `items`, continuing after the key `next_token` encodes.
///
/// `max_results` is the page size the caller asked for — already inside the
/// modelled 1..40 range by the time a handler runs, and clamped here so a
/// future caller of this helper cannot ask for an unbounded page. Absent means
/// [`MAX_PAGE_SIZE`]. A token this service did not issue is refused with
/// [`invalid_next_token_message`], which names `operation` — the operation the
/// caller asked for, as its `Operation::NAME` spells it.
pub fn paginate<'a, V>(
    items: &'a BTreeMap<String, V>,
    next_token: Option<&str>,
    max_results: Option<i32>,
    operation: &str,
) -> Result<Page<'a, V>, String> {
    let limit = max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    let limit = usize::try_from(limit).unwrap_or(1);
    let after = match next_token {
        Some(token) => Bound::Excluded(
            decode_token(token)
                .ok_or_else(|| invalid_next_token_message(operation, token))?,
        ),
        None => Bound::Unbounded,
    };
    let mut rest = items.range((after, Bound::Unbounded));
    let mut values = Vec::new();
    let mut last: Option<&str> = None;
    for (key, value) in rest.by_ref().take(limit) {
        values.push(value);
        last = Some(key.as_str());
    }
    // A token is emitted only when another entry actually follows this page, so
    // a caller that follows tokens never makes a call that returns nothing.
    let next_token = match (rest.next(), last) {
        (Some(_), Some(key)) => Some(encode_token(key)),
        _ => None,
    };
    Ok(Page { values, next_token })
}

/// Encode the key a page stopped after as an opaque `NextToken`.
///
/// Hex round-trips exactly and is always non-empty for a non-empty key, so the
/// token satisfies the `PaginationToken` constraints (1..1024 characters
/// matching `^.+$`) and the next call resolves it against the same map — no
/// server-side cursor table.
pub fn encode_token(key: &str) -> String {
    hex::encode(format!("{TOKEN_MARKER}{key}").as_bytes())
}

/// The key an [`encode_token`] token names; `None` for anything this service did
/// not mint, including a well-formed hex string that carries no [`TOKEN_MARKER`].
pub fn decode_token(token: &str) -> Option<String> {
    let decoded = String::from_utf8(hex::decode(token).ok()?).ok()?;
    decoded.strip_prefix(TOKEN_MARKER).map(str::to_string)
}

/// Per-service state for com-amazonaws-applicationinsights-ec2windowsbarleyservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsApplicationinsightsEc2windowsbarleyserviceState {
    /// Applications keyed by `ResourceGroupName`. A `BTreeMap` so `ListApplications`
    /// has a stable order and a pagination token resolves against it.
    pub applications: BTreeMap<String, Application>,
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsApplicationinsightsEc2windowsbarleyserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsApplicationinsightsEc2windowsbarleyserviceState>)
}

#[cfg(test)]
mod tests {
    //! The record -> shape mapping, on records built here. The WIRE behaviour it adds
    //! up to — what each operation that reports a component answers over this
    //! service's own protocol — is `tests/all/application_lifecycle.rs`.

    use super::*;

    /// One instance ARN, numbered so a record can hold several distinct resources.
    fn instance(number: usize) -> String {
        format!("arn:aws:ec2:us-east-1:000000000000:instance/i-{number:017x}")
    }

    /// RULE: a reported component states the resource it STANDS FOR in `ResourceARN`
    /// — the resource whose own ARN names it, or the one resource it groups — and the
    /// resources it is MADE UP OF in `ResourceList`, which carries nothing for a
    /// component that stands for a single resource.
    ///
    /// The rows differ along both halves of what the rule generalises over: how the
    /// component is NAMED (by its resource's ARN, as one discovered from the
    /// application's resource group is, or by hand) and how many resources it holds
    /// (one, several).
    #[test]
    fn a_reported_component_states_the_resource_it_stands_for() {
        // (case, the stored record, the expected ResourceARN, the expected ResourceList)
        let rows: Vec<(&str, Component, Option<String>, Vec<String>)> = vec![
            (
                "a discovered component, named by its own resource",
                discovered_component(
                    &instance(1),
                    Some(RESOURCE_TYPE_EC2_INSTANCE),
                    vec![instance(1)],
                ),
                Some(instance(1)),
                Vec::new(),
            ),
            (
                "a discovered component covering the storage its instance runs on",
                discovered_component(
                    &instance(2),
                    Some(RESOURCE_TYPE_EC2_INSTANCE),
                    vec![instance(2), "arn:aws:ec2:us-east-1:000000000000:volume/vol-1".to_string()],
                ),
                Some(instance(2)),
                Vec::new(),
            ),
            (
                "a custom component grouping one instance",
                custom_component("single-tier", vec![instance(3)]),
                Some(instance(3)),
                Vec::new(),
            ),
            (
                "a custom component grouping three instances",
                custom_component("wide-tier", vec![instance(4), instance(5), instance(6)]),
                None,
                vec![instance(4), instance(5), instance(6)],
            ),
            (
                // `ComponentName` admits the ARN form for a hand-named component too, so
                // the NAME cannot decide what a CUSTOM component is made up of: it still
                // reports the resources its create grouped.
                "a custom component named by an ARN, grouping two instances",
                custom_component(&instance(7), vec![instance(8), instance(9)]),
                None,
                vec![instance(8), instance(9)],
            ),
        ];

        for (case, component, resource_arn, resource_list) in rows {
            let reported = component.describe();
            assert_eq!(
                reported.resource_arn, resource_arn,
                "case {case:?}: expected ResourceARN {resource_arn:?}, got {:?}",
                reported.resource_arn
            );
            assert_eq!(
                reported.resource_list,
                Some(resource_list.clone()),
                "case {case:?}: expected ResourceList {resource_list:?}, got {:?}",
                reported.resource_list
            );
            assert_eq!(
                reported.multi_workload,
                Some(false),
                "case {case:?}: a component with no workload attached is not a \
                 multi-workload one, got {:?}",
                reported.multi_workload
            );
            assert_eq!(
                reported.component_name,
                Some(component.component_name.clone()),
                "case {case:?}: expected the stored name, got {:?}",
                reported.component_name
            );
        }
    }

    /// A custom component as `CreateComponent` stores one: named by hand, grouping the
    /// resources the request supplied.
    fn custom_component(name: &str, resources: Vec<String>) -> Component {
        Component {
            component_name: name.to_string(),
            resource_type: resource_type_of(&resources),
            resource_list: resources,
            os_type: None,
            tier: TIER_DEFAULT.to_string(),
            monitor: false,
            component_remarks: None,
            component_configuration: None,
            origin: ComponentOrigin::Custom,
        }
    }
}
