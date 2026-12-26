// SPDX-License-Identifier: CC0-1.0

//! The ELASTIC LOAD BALANCING v2 resources an environment is served by: the load
//! balancer in front of it, the target group each of its processes receives
//! traffic through, the listeners that load balancer answers on and — for an
//! environment that SHARES a balancer with others — the rule that picks this
//! environment out by the name it publishes.
//!
//! # Which environments have them
//!
//! `aws:elasticbeanstalk:environment` / `LoadBalancerType` names the KIND of load
//! balancer a load-balanced web-server environment sits behind
//! ([`LOAD_BALANCER_TYPES`]). Two of those kinds are Elastic Load Balancing v2
//! families — an Application Load Balancer and a Network Load Balancer — so an
//! environment configured with one is served by a load balancer THAT service
//! holds: "for the current state of a resource, describe it with the
//! corresponding Amazon Web Services service", and the balancer
//! `DescribeEnvironmentResources` reports for such an environment is the ARN its
//! `DescribeLoadBalancers` answers for. The remaining kind is the CLASSIC
//! balancer, which belongs to the other Elastic Load Balancing API and is
//! reported by the name the environment's stack gave it
//! ([`EnvironmentResources::load_balancer`]).
//!
//! # Dedicated and shared
//!
//! `LoadBalancerIsShared` decides whether the environment is given a balancer of
//! its OWN or adds its routing to one the account already holds:
//!
//! * a DEDICATED balancer is created for the environment, with one listener per
//!   listener its configuration states, and each listener forwards BY DEFAULT to
//!   the target group of the environment's default process — there being no other
//!   environment behind it to tell apart;
//! * a SHARED balancer is the one `aws:elbv2:loadbalancer` / `SharedLoadBalancer`
//!   names, and the environment adds to each of its listeners a rule matching the
//!   NAME the environment publishes ([`Environment::published_cname`]) and
//!   forwarding to that same target group. The balancer and its listeners belong
//!   to whoever created them, so the environment creates neither and, when it
//!   goes, releases only the rules and target groups it added.
//!
//! # Where they LIVE, and when they are created
//!
//! Not here. Every one of them is written through the writer seams Elastic Load
//! Balancing publishes for the services that manage ingress on an account's
//! behalf
//! ([`::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::provision_service_managed_load_balancer`]
//! and the target-group, listener and rule seams beside it), so the ARNs this
//! service reports are resources that service's own reads answer for. Nothing is
//! created on an engine that holds no such store: the environment then reports
//! the balancer its own inventory holds rather than an ARN nothing resolves.
//!
//! The work is a RECONCILE, performed once every answered call has been rendered
//! (`crate::service::query_error_envelope`), exactly as the worker tier's queues
//! are ([`super::worker_queues`]): an environment's resources are provisioned by a
//! launch, a composition and a rebuild alike, so the creates belong to no one
//! operation, and a termination the clock has completed owes the releases whether
//! or not anybody called.
//!
//! LOCK ORDER. The pass takes THIS store's lock, releases it, and only then
//! writes the Elastic Load Balancing store through its seams — so no two store
//! locks are ever held at once here.

use ::std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;

use super::*;

/// The configuration namespace Elastic Beanstalk's published option reference
/// puts the shared-balancer setting in, and the option in it that NAMES the
/// balancer an environment shares: "the ARN of the shared load balancer".
///
/// The namespace's option names are the platform's rather than this catalog's
/// ([`UNDESCRIBED_CONFIGURATION_NAMESPACES`]), so the option carries no published
/// description and a configuration states it as written.
pub const NAMESPACE_ELBV2_LOAD_BALANCER: &str = "aws:elbv2:loadbalancer";
/// See [`NAMESPACE_ELBV2_LOAD_BALANCER`].
pub const OPTION_SHARED_LOAD_BALANCER: &str = "SharedLoadBalancer";

/// The prefix of the namespace that reference names a v2 listener's options
/// after — `aws:elbv2:listener:<port>`, plus the `default` scope standing for the
/// one listener every such environment answers on
/// ([`DEFAULT_LISTENER_SCOPE`]).
pub const NAMESPACE_ELBV2_LISTENER_PREFIX: &str = "aws:elbv2:listener:";
/// See [`NAMESPACE_ELBV2_LISTENER_PREFIX`]: the scope naming the listener an
/// environment is created with, which serves [`DEFAULT_LISTENER_PORT`].
pub const DEFAULT_LISTENER_SCOPE: &str = "default";
/// See [`NAMESPACE_ELBV2_LISTENER_PREFIX`]: the option saying whether the
/// listener is served at all ("specify `false` to disable the listener").
pub const OPTION_LISTENER_ENABLED: &str = "ListenerEnabled";
/// See [`NAMESPACE_ELBV2_LISTENER_PREFIX`]: the protocol the listener speaks.
pub const OPTION_LISTENER_PROTOCOL: &str = "Protocol";

/// The protocol a NETWORK Load Balancer's listener speaks, and the protocol its
/// target group receives traffic in: that family carries connections rather than
/// requests, so neither end speaks HTTP.
pub const LISTENER_PROTOCOL_TCP: &str = "TCP";

/// The PROCESS every environment defines one of — the one the balancer forwards a
/// request to unless a rule names another — which is the scope the namespace
/// [`NAMESPACE_DEFAULT_PROCESS`] is named after.
pub const DEFAULT_PROCESS_NAME: &str = "default";

/// The port the listener of an environment created with one answers on, which is
/// also the port its default process receives traffic on
/// ([`DEFAULT_INSTANCE_PORT`]) — the environment's proxy serving plain HTTP
/// there.
pub const DEFAULT_LISTENER_PORT_NUMBER: i32 = 80;

/// The `IpAddressType` a load balancer of an environment is created with, from
/// Elastic Load Balancing's modelled `IpAddressType`: the environment's instances
/// are reached over IPv4.
const IPV4_ADDRESS_TYPE: &str = "ipv4";

/// The `TargetType` the target groups of an environment carry, from Elastic Load
/// Balancing's modelled `TargetTypeEnum`: the environment's traffic is received
/// by the Amazon EC2 INSTANCES its Auto Scaling group launched.
const ENVIRONMENT_TARGET_TYPE: &str = "instance";

/// The `Scheme` a load balancer whose environment states `aws:ec2:vpc` /
/// `ELBScheme` as `public` is created with, and the one `internal` names — the
/// two values of Elastic Load Balancing's own `LoadBalancerSchemeEnum`.
const SCHEME_INTERNET_FACING: &str = "internet-facing";
/// See [`SCHEME_INTERNET_FACING`].
const SCHEME_INTERNAL: &str = "internal";
/// See [`SCHEME_INTERNET_FACING`]: the `ELBScheme` value that asks for a balancer
/// reachable from outside the VPC, which is that option's documented default.
const ELB_SCHEME_PUBLIC: &str = "public";

/// The option of [`NAMESPACE_EC2_VPC`] naming the subnets the LOAD BALANCER is
/// attached to, which falls back to the subnets the instances run in.
const OPTION_ELB_SUBNETS: &str = "ELBSubnets";
/// See [`SCHEME_INTERNET_FACING`].
const OPTION_ELB_SCHEME: &str = "ELBScheme";

/// The prefix the name of every Elastic Load Balancing resource an environment is
/// given carries, as Elastic Beanstalk prefixes the resources of an environment's
/// stack ([`environment_stack_name`]).
const ENVIRONMENT_RESOURCE_NAME_PREFIX: &str = "awseb";

/// How many characters a load balancer's and a target group's `Name` may carry:
/// "the name … can have a maximum of 32 characters", which is what a name derived
/// from an environment and a process is held to.
const MAX_ELB_RESOURCE_NAME: usize = 32;

/// How many environments one request reconciles the ingress of, so a store holding
/// many of them costs one call a bounded amount of work. Same bound the worker
/// tier's queues are provisioned under.
const MAX_RECONCILED_ENVIRONMENTS_PER_REQUEST: usize = 4;

/// What this service has created in Elastic Load Balancing for ONE environment.
///
/// Held per environment rather than on the resource inventory, because the
/// releases it owes outlive that inventory: a termination the clock has completed
/// drops the inventory ([`Environment::resources`]), and the resources named here
/// still have to be given back.
#[derive(Debug, Clone, Default)]
pub struct EnvironmentLoadBalancerResources {
    /// The environment they were created for.
    pub environment_id: String,
    /// The load balancer serving the environment, as Elastic Load Balancing
    /// minted its ARN — the value `DescribeEnvironmentResources` reports for such
    /// an environment. `None` for a reconcile that could create none, which
    /// reports the environment's own inventory instead.
    pub load_balancer_arn: Option<String>,
    /// Whether that load balancer is the environment's OWN. A dedicated balancer
    /// is released with the environment; a shared one belongs to whoever created
    /// it and outlives every environment behind it.
    pub dedicated: bool,
    /// The listeners this environment put on a DEDICATED balancer.
    pub listener_arns: Vec<String>,
    /// The rules it put on a SHARED balancer's listeners.
    pub rule_arns: Vec<String>,
    /// The target groups its processes receive traffic through.
    pub target_group_arns: Vec<String>,
}

impl EnvironmentLoadBalancerResources {
    /// Whether these resources SERVE the ingress `plan` asks for: the load
    /// balancer and the target group its processes receive traffic through, plus
    /// — for an environment behind a SHARED balancer whose name is published — at
    /// least the one rule that picks it out, without which its traffic reaches
    /// nothing.
    #[must_use]
    pub fn serves(&self, plan: &EnvironmentIngressPlan) -> bool {
        let routed = match plan.shared_load_balancer_arn.is_some() {
            // An environment behind a shared balancer is picked out by the NAME it
            // publishes, so there is no rule to add until it publishes one — and
            // nothing missing while it has not.
            true => plan.host.is_none() || !self.rule_arns.is_empty(),
            false => !self.listener_arns.is_empty(),
        };
        self.load_balancer_arn.is_some() && !self.target_group_arns.is_empty() && routed
    }
}

/// One listener the environment's configuration states: the port it accepts
/// connections on and the protocol it speaks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedListener {
    pub port: i32,
    pub protocol: String,
}

/// The ingress ONE environment is owed, read off the configuration it runs.
#[derive(Debug, Clone)]
pub struct EnvironmentIngressPlan {
    pub environment_id: String,
    pub region: String,
    /// The `Type` of load balancer, from Elastic Load Balancing's
    /// `LoadBalancerTypeEnum`.
    pub load_balancer_type: String,
    /// The shared balancer the environment adds its routing to, and `None` for an
    /// environment given one of its own.
    pub shared_load_balancer_arn: Option<String>,
    /// The `Name` a dedicated balancer is created under.
    pub load_balancer_name: String,
    pub scheme: String,
    pub subnets: Vec<String>,
    pub vpc_id: Option<String>,
    pub listeners: Vec<PlannedListener>,
    /// The `Name` the default process's target group is created under.
    pub target_group_name: String,
    /// The port that process receives traffic on, and the protocol it speaks.
    pub target_port: i32,
    pub target_protocol: String,
    /// The path the balancer's health check of that process asks for.
    pub health_check_path: Option<String>,
    /// The name the environment publishes, which is what a SHARED balancer's rule
    /// matches on. `None` for an environment that publishes none yet.
    pub host: Option<String>,
    /// The Amazon EC2 Auto Scaling group that launches the environment's
    /// instances, which is what the target group is ATTACHED to: the group
    /// registers every instance it launches with the target groups attached to it,
    /// so the instances behind the balancer are the ones that group holds.
    pub auto_scaling_group: String,
}

/// The `Name` the load balancer of the environment `environment_id` is held under
/// in Elastic Load Balancing.
///
/// Derived from the environment's own IDENTIFIER rather than from its name, which
/// another environment can take over once this one is terminated: "the name must
/// be unique per Region per account", and one account mints an environment id
/// once.
#[must_use]
pub fn environment_load_balancer_name(environment_id: &str) -> String {
    elb_resource_name(&format!(
        "{ENVIRONMENT_RESOURCE_NAME_PREFIX}-{environment_id}"
    ))
}

/// The `Name` the target group the `process` of the environment `environment_id`
/// receives traffic through is held under. Same derivation, with the process it
/// belongs to after it, so one environment's processes never collide.
#[must_use]
pub fn environment_target_group_name(environment_id: &str, process: &str) -> String {
    elb_resource_name(&format!(
        "{ENVIRONMENT_RESOURCE_NAME_PREFIX}-{environment_id}-{process}"
    ))
}

/// `name` as Elastic Load Balancing admits one: at most
/// [`MAX_ELB_RESOURCE_NAME`] characters of letters, digits and hyphens, ending in
/// neither a hyphen nor nothing at all.
fn elb_resource_name(name: &str) -> String {
    let folded: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .take(MAX_ELB_RESOURCE_NAME)
        .collect();
    folded.trim_end_matches('-').to_string()
}

/// Whether `load_balancer_type` names an Elastic Load Balancing v2 family — the
/// kinds of balancer that service holds a resource for, as against the classic
/// one the other API owns.
#[must_use]
pub fn is_elbv2_load_balancer_type(load_balancer_type: &str) -> bool {
    load_balancer_type == LOAD_BALANCER_TYPE_APPLICATION
        || load_balancer_type == LOAD_BALANCER_TYPE_NETWORK
}

/// The values one comma-separated option value holds, each trimmed, with the
/// empty ones dropped — the form every list-valued option of this catalog is
/// stated in ("a comma-separated list").
fn listed_values(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_string)
        .collect()
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// The ingress `environment` is owed, or `None` for an environment that is
    /// owed none: one that is not behind an Elastic Load Balancing v2 balancer at
    /// all, one whose termination the clock has completed, and one that has yet
    /// to publish the name a shared balancer's rule would match.
    ///
    /// The configuration is the environment's RESOLVED one
    /// ([`Self::resolved_configuration_settings`]), so an option the caller left
    /// out carries the value the published catalog states as its default — the
    /// same value `DescribeConfigurationSettings` reads back for it.
    fn environment_ingress_plan(
        &self,
        environment: &Environment,
    ) -> Option<EnvironmentIngressPlan> {
        if environment.is_terminated() {
            return None;
        }
        // The balancer belongs to the INVENTORY: an environment the configuration
        // puts behind no balancer at all — a single-instance one, and a worker
        // environment, which takes its work from a queue — holds none.
        let resources = environment.resources.as_ref()?;
        resources.load_balancer.as_ref()?;
        let settings = self.resolved_configuration_settings(
            &environment.region,
            environment.solution_stack_name.as_deref(),
            environment.platform_arn.as_deref(),
            &environment.option_settings,
            ConfigurationSetStack::Environment,
        );
        let load_balancer_type = option_value(
            &settings,
            NAMESPACE_ENVIRONMENT,
            OPTION_LOAD_BALANCER_TYPE,
        )
        .unwrap_or(LOAD_BALANCER_TYPE_CLASSIC);
        if !is_elbv2_load_balancer_type(load_balancer_type) {
            return None;
        }
        let shared = option_value(
            &settings,
            NAMESPACE_ENVIRONMENT,
            OPTION_LOAD_BALANCER_IS_SHARED,
        )
        .is_some_and(|value| value.eq_ignore_ascii_case(BOOLEAN_TRUE));
        let shared_load_balancer_arn = shared
            .then(|| {
                option_value(
                    &settings,
                    NAMESPACE_ELBV2_LOAD_BALANCER,
                    OPTION_SHARED_LOAD_BALANCER,
                )
                .map(str::trim)
                .filter(|arn| !arn.is_empty())
                .map(str::to_string)
            })
            .flatten();
        if shared && shared_load_balancer_arn.is_none() {
            // "Specify the ARN of the shared load balancer": a configuration that
            // shares a balancer and names none states no balancer to add routing
            // to, so there is nothing this service could have created for it.
            return None;
        }
        let target_protocol = match load_balancer_type {
            LOAD_BALANCER_TYPE_NETWORK => LISTENER_PROTOCOL_TCP.to_string(),
            _ => option_value(&settings, NAMESPACE_DEFAULT_PROCESS, "Protocol")
                .unwrap_or(LISTENER_PROTOCOL_HTTP)
                .to_string(),
        };
        Some(EnvironmentIngressPlan {
            environment_id: environment.environment_id.clone(),
            region: environment.region.clone(),
            load_balancer_type: load_balancer_type.to_string(),
            shared_load_balancer_arn,
            load_balancer_name: environment_load_balancer_name(&environment.environment_id),
            scheme: match option_value(&settings, NAMESPACE_EC2_VPC, OPTION_ELB_SCHEME) {
                Some(scheme) if scheme != ELB_SCHEME_PUBLIC => SCHEME_INTERNAL.to_string(),
                _ => SCHEME_INTERNET_FACING.to_string(),
            },
            subnets: option_value(&settings, NAMESPACE_EC2_VPC, OPTION_ELB_SUBNETS)
                .filter(|value| !value.trim().is_empty())
                .or_else(|| option_value(&settings, NAMESPACE_EC2_VPC, OPTION_SUBNETS))
                .map(listed_values)
                .unwrap_or_default(),
            vpc_id: option_value(&settings, NAMESPACE_EC2_VPC, OPTION_VPC_ID)
                .map(str::trim)
                .filter(|vpc_id| !vpc_id.is_empty())
                .map(str::to_string),
            listeners: planned_listeners(&settings, load_balancer_type),
            target_group_name: environment_target_group_name(
                &environment.environment_id,
                DEFAULT_PROCESS_NAME,
            ),
            target_port: option_value(&settings, NAMESPACE_DEFAULT_PROCESS, OPTION_PORT)
                .and_then(|port| port.trim().parse().ok())
                .unwrap_or(DEFAULT_LISTENER_PORT_NUMBER),
            health_check_path: option_value(
                &settings,
                NAMESPACE_DEFAULT_PROCESS,
                "HealthCheckPath",
            )
            .filter(|_| load_balancer_type != LOAD_BALANCER_TYPE_NETWORK)
            .map(str::to_string),
            target_protocol,
            host: environment.published_cname(),
            auto_scaling_group: resources.auto_scaling_group.clone(),
        })
    }

    /// The ingress work this store's environments are owed, at most `limit`
    /// environments' worth: each environment whose held resources do not yet SERVE
    /// the plan its configuration states
    /// ([`EnvironmentLoadBalancerResources::serves`]), with what is already held
    /// for it beside the plan.
    ///
    /// READ, not taken: the pass TOPS UP what is missing and records the result
    /// ([`Self::record_environment_load_balancer`]), so an environment that
    /// publishes the name a shared balancer's rule matches only once its launch
    /// has finished is given that rule by the call after it — and one Elastic Load
    /// Balancing could give nothing stays owed its ingress rather than reporting
    /// half of one.
    fn environment_ingress_work(
        &self,
        limit: usize,
    ) -> Vec<(EnvironmentIngressPlan, EnvironmentLoadBalancerResources)> {
        self.environments
            .values()
            .filter_map(|environment| {
                let plan = self.environment_ingress_plan(environment)?;
                let held = self
                    .environment_load_balancers
                    .get(&environment.environment_id)
                    .cloned()
                    .unwrap_or_else(|| EnvironmentLoadBalancerResources {
                        environment_id: environment.environment_id.clone(),
                        dedicated: plan.shared_load_balancer_arn.is_none(),
                        ..EnvironmentLoadBalancerResources::default()
                    });
                (!held.serves(&plan)).then_some((plan, held))
            })
            .take(limit)
            .collect()
    }

    /// The Elastic Load Balancing resources this store's environments owe BACK:
    /// the ones held for an environment that is no longer served by a balancer of
    /// that service — a termination the clock has completed, a record a delete
    /// removed, and a configuration moved off an Elastic Load Balancing v2 family.
    ///
    /// TAKEN, not read: the entry is removed as it is reported, so one release is
    /// performed once.
    fn take_released_environment_load_balancers(
        &mut self,
    ) -> Vec<EnvironmentLoadBalancerResources> {
        let released: Vec<String> = self
            .environment_load_balancers
            .keys()
            .filter(|environment_id| {
                self.environments
                    .get(*environment_id)
                    .and_then(|environment| self.environment_ingress_plan(environment))
                    .is_none()
            })
            .cloned()
            .collect();
        released
            .into_iter()
            .filter_map(|environment_id| {
                self.environment_load_balancers.remove(&environment_id)
            })
            .collect()
    }

    /// Record what Elastic Load Balancing now holds for the environment
    /// `created` was provisioned for, and answer whether the environment is still
    /// one that is owed it.
    ///
    /// `false` for an environment that has gone or been reconfigured since the
    /// creates were made, whose resources the caller then gives straight back
    /// rather than leaving with nothing reporting them.
    fn record_environment_load_balancer(
        &mut self,
        created: EnvironmentLoadBalancerResources,
    ) -> bool {
        let still_owed = self
            .environments
            .get(&created.environment_id)
            .and_then(|environment| self.environment_ingress_plan(environment))
            .is_some();
        if !still_owed {
            self.environment_load_balancers
                .remove(&created.environment_id);
            return false;
        }
        self.environment_load_balancers
            .insert(created.environment_id.clone(), created);
        true
    }

    /// The load balancer `DescribeEnvironmentResources` reports for the
    /// environment `environment_id`: the ARN of the Elastic Load Balancing v2
    /// balancer serving it where one was created, and otherwise the name the
    /// environment's own stack gave the balancer in its inventory.
    #[must_use]
    pub fn reported_environment_load_balancer(
        &self,
        environment_id: &str,
        resources: Option<&EnvironmentResources>,
    ) -> Option<String> {
        self.environment_load_balancers
            .get(environment_id)
            .and_then(|held| held.load_balancer_arn.clone())
            .or_else(|| resources.and_then(|resources| resources.load_balancer.clone()))
    }
}

/// The listeners the configuration `settings` states, in port order: the one
/// every such environment answers on ([`DEFAULT_LISTENER_PORT`]) plus every
/// further port a `aws:elbv2:listener:<port>` namespace names, each left out
/// where its own `ListenerEnabled` says the listener is not served.
fn planned_listeners(
    settings: &[ConfigurationOptionSetting],
    load_balancer_type: &str,
) -> Vec<PlannedListener> {
    let default_protocol = match load_balancer_type {
        LOAD_BALANCER_TYPE_NETWORK => LISTENER_PROTOCOL_TCP,
        _ => LISTENER_PROTOCOL_HTTP,
    };
    let scoped_option = |scope: &str, option_name: &str| {
        option_value(
            settings,
            &format!("{NAMESPACE_ELBV2_LISTENER_PREFIX}{scope}"),
            option_name,
        )
        .map(str::to_string)
    };
    let enabled = |scope: &str| {
        scoped_option(scope, OPTION_LISTENER_ENABLED)
            .is_none_or(|value| !value.eq_ignore_ascii_case(BOOLEAN_FALSE))
    };
    let protocol = |scope: &str| {
        scoped_option(scope, OPTION_LISTENER_PROTOCOL)
            .unwrap_or_else(|| default_protocol.to_string())
    };

    let mut listeners: Vec<PlannedListener> = Vec::new();
    if enabled(DEFAULT_LISTENER_SCOPE) {
        listeners.push(PlannedListener {
            port: DEFAULT_LISTENER_PORT_NUMBER,
            protocol: protocol(DEFAULT_LISTENER_SCOPE),
        });
    }
    // Every further listener the configuration names, read off the namespaces it
    // carries: the namespace's own name is the port, so a scope that is not one
    // names no listener.
    let mut scopes: Vec<String> = settings
        .iter()
        .filter_map(|setting| setting.namespace.as_deref())
        .filter_map(|namespace| namespace.strip_prefix(NAMESPACE_ELBV2_LISTENER_PREFIX))
        .filter(|scope| scope.parse::<i32>().is_ok())
        .map(str::to_string)
        .collect();
    scopes.sort();
    scopes.dedup();
    for scope in scopes {
        let Ok(port) = scope.parse::<i32>() else {
            continue;
        };
        if !enabled(&scope) || listeners.iter().any(|listener| listener.port == port) {
            continue;
        }
        listeners.push(PlannedListener {
            port,
            protocol: protocol(&scope),
        });
    }
    listeners.sort_by_key(|listener| listener.port);
    listeners
}

/// CREATE the Elastic Load Balancing v2 resources this store's environments are
/// owed, and RELEASE the ones their terminations owe back.
///
/// Every operation this service serves calls this once it has answered (see
/// `crate::service::query_error_envelope`), so the balancer a launch provisioned
/// exists from the call that launched the environment — whichever operation
/// provisioned its resources — and a termination the clock has completed gives its
/// resources back whether or not anybody called.
///
/// The store's lock is taken in short critical sections and NEVER held across a
/// write to the Elastic Load Balancing store. Best effort, like every
/// cross-service write this service makes: a resource that service would not hold
/// leaves the environment reporting its own inventory rather than failing the call
/// the client has already been answered. Call it with NO state guard held.
pub async fn provision_environment_load_balancers<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) {
    let Some(state) = service_state(engine) else {
        // No store: the handler that answered this request has already reported
        // the store's absence with its own modelled server fault.
        return;
    };
    let (released, owed) = {
        let mut store = state.lock();
        (
            store.take_released_environment_load_balancers(),
            store.environment_ingress_work(MAX_RECONCILED_ENVIRONMENTS_PER_REQUEST),
        )
    };
    // The resources nothing uses any more go FIRST, so an account at the load
    // balancer quota can be given one for the environment that has just launched.
    for held in &released {
        release_environment_load_balancer(engine, held, SystemTime::now());
    }
    for (plan, held) in owed {
        let created =
            provision_one_environment(engine, ctx, &plan, held, SystemTime::now()).await;
        // The record is taken and the guard DROPPED before anything is released:
        // the releases below write the Elastic Load Balancing store, and no guard
        // of this one is held while another service's is taken (see the module's
        // LOCK ORDER note).
        let recorded = {
            let mut store = state.lock();
            store.record_environment_load_balancer(created.clone())
        };
        if !recorded {
            // The environment they were created for is gone or no longer owed
            // them: the resources go back rather than being left with nothing
            // reporting them.
            release_environment_load_balancer(engine, &created, SystemTime::now());
        }
    }
}

/// Create what ONE environment's ingress is still missing and answer what Elastic
/// Load Balancing then holds for it — `held` being what it already holds.
///
/// Every create goes through a seam that is IDEMPOTENT over the name, the port or
/// the host it is asked for, so a pass that finds half the ingress in place adds
/// the other half rather than a second copy of either.
async fn provision_one_environment<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    plan: &EnvironmentIngressPlan,
    held: EnvironmentLoadBalancerResources,
    now: SystemTime,
) -> EnvironmentLoadBalancerResources {
    let mut created = held;
    // The target group the environment's default process receives traffic through
    // comes FIRST: both a dedicated balancer's listeners and a shared one's rules
    // forward to it, so neither can be created without it.
    let Some(target_group_arn) = elb::provision_service_managed_target_group(
        engine,
        &elb::ServiceManagedTargetGroupSpec {
            name: plan.target_group_name.clone(),
            region: plan.region.clone(),
            port: plan.target_port,
            protocol: Some(plan.target_protocol.clone()),
            target_type: Some(ENVIRONMENT_TARGET_TYPE.to_string()),
            vpc_id: resolved_vpc_id(engine, plan),
            health_check_path: plan.health_check_path.clone(),
        },
    ) else {
        return created;
    };
    if !created.target_group_arns.contains(&target_group_arn) {
        created.target_group_arns.push(target_group_arn.clone());
    }
    // The group that LAUNCHES the environment's instances is attached to it, which
    // is what puts those instances behind the balancer: "the Auto Scaling group
    // registers the instances it launches with the target groups attached to it",
    // so the targets the balancer forwards to are the instances that group holds
    // rather than a list composed here.
    attach_target_group(ctx, plan, &target_group_arn).await;

    match plan.shared_load_balancer_arn.clone() {
        // A SHARED balancer: the environment creates neither the balancer nor its
        // listeners, and adds to each listener one rule picking itself out by the
        // name it publishes.
        Some(shared_arn) => {
            created.load_balancer_arn = Some(shared_arn.clone());
            let Some(host) = plan.host.clone() else {
                return created;
            };
            for listener_arn in shared_load_balancer_listeners(engine, &shared_arn) {
                let rule = elb::provision_service_managed_host_rule(
                    engine,
                    &elb::ServiceManagedHostRuleSpec {
                        listener_arn,
                        host: host.clone(),
                        target_group_arn: target_group_arn.clone(),
                        certificate_arn: None,
                    },
                    now,
                );
                if let Some(rule_arn) = rule {
                    if !created.rule_arns.contains(&rule_arn) {
                        created.rule_arns.push(rule_arn);
                    }
                }
            }
        }
        // A DEDICATED balancer: created for this environment, with one listener
        // per listener its configuration states, each forwarding by default to
        // the target group above.
        None => {
            let first = plan.listeners.first().cloned().unwrap_or(PlannedListener {
                port: DEFAULT_LISTENER_PORT_NUMBER,
                protocol: LISTENER_PROTOCOL_HTTP.to_string(),
            });
            let load_balancer_arn = match created.load_balancer_arn.clone() {
                Some(load_balancer_arn) => load_balancer_arn,
                None => {
                    let provisioned = elb::provision_service_managed_load_balancer(
                        engine,
                        ctx,
                        &elb::ServiceManagedLoadBalancerSpec {
                            name: plan.load_balancer_name.clone(),
                            region: plan.region.clone(),
                            scheme: plan.scheme.clone(),
                            subnets: plan.subnets.clone(),
                            // The groups the balancer is reached through are the
                            // service's own to resolve
                            // ([`SERVICE_RESOLVED_OPTIONS`]), and this emulator
                            // provisions none for it.
                            security_groups: Vec::new(),
                            ip_address_type: IPV4_ADDRESS_TYPE.to_string(),
                            listener_port: first.port,
                            listener_protocol: first.protocol.clone(),
                            lb_type: plan.load_balancer_type.clone(),
                            default_target_group_arn: Some(target_group_arn.clone()),
                        },
                        now,
                    )
                    .await;
                    let Some(provisioned) = provisioned else {
                        return created;
                    };
                    created.load_balancer_arn = Some(provisioned.load_balancer_arn.clone());
                    created.listener_arns.extend(provisioned.listener_arn);
                    provisioned.load_balancer_arn
                }
            };
            for listener in plan.listeners.iter().skip(1) {
                let added = elb::provision_service_managed_listener(
                    engine,
                    &elb::ServiceManagedListenerSpec {
                        load_balancer_arn: load_balancer_arn.clone(),
                        port: listener.port,
                        protocol: listener.protocol.clone(),
                        default_target_group_arn: Some(target_group_arn.clone()),
                    },
                    now,
                );
                if let Some(listener_arn) = added {
                    if !created.listener_arns.contains(&listener_arn) {
                        created.listener_arns.push(listener_arn);
                    }
                }
            }
        }
    }
    created
}

/// ATTACH the target group `target_group_arn` to the Auto Scaling group that
/// launches the environment's instances, by calling the service that owns that
/// group in process.
///
/// The group is what registers the instances it launched with every target group
/// attached to it, so this is what makes the balancer's targets the environment's
/// own instances — rather than a registration composed here, which that service's
/// own reconcile would then not own.
///
/// ADDITIVE and idempotent on that service's side: a target group the group
/// already holds keeps the position it has. Best effort, like every cross-service
/// write this service makes: a refusal is reported in tracing rather than failing
/// the call the client has already been answered.
async fn attach_target_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    plan: &EnvironmentIngressPlan,
    target_group_arn: &str,
) {
    if plan.auto_scaling_group.is_empty() {
        return;
    }
    let Some(endpoint) = super::environment_capacity::peer_endpoint("autoscaling", &plan.region)
    else {
        return;
    };
    let attached =
        super::environment_capacity::autoscaling_client(ctx, &endpoint, &plan.region)
            .attach_load_balancer_target_groups()
            .auto_scaling_group_name(&plan.auto_scaling_group)
            .target_group_arns(target_group_arn)
            .send()
            .await;
    if let Err(error) = attached {
        ::tracing::warn!(
            environment = %plan.environment_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the environment's target group could not be attached to its Auto Scaling group"
        );
    }
}

/// Release what `held` names, the exact reverse of the provision above: a/// DEDICATED balancer with its listeners, and of a SHARED one only the rules this
/// environment added — the balancer and its listeners belonging to whoever created
/// them. The target groups go last, nothing forwarding to them any more.
fn release_environment_load_balancer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    held: &EnvironmentLoadBalancerResources,
    now: SystemTime,
) {
    for rule_arn in &held.rule_arns {
        elb::release_service_managed_host_rule(engine, rule_arn, None);
    }
    if held.dedicated {
        if let Some(load_balancer_arn) = held.load_balancer_arn.as_deref() {
            elb::release_service_managed_load_balancer(engine, load_balancer_arn, now);
        }
    }
    for target_group_arn in &held.target_group_arns {
        elb::release_service_managed_target_group(engine, target_group_arn);
    }
}

/// The listeners of the SHARED load balancer `load_balancer_arn`, as Elastic Load
/// Balancing holds them — the listeners an environment behind it adds its rule to.
///
/// Empty on an engine holding no such store and for an ARN it holds no load
/// balancer under, which is an environment this service adds no routing for.
fn shared_load_balancer_listeners<Eng: Send + Sync + 'static>(
    engine: &Eng,
    load_balancer_arn: &str,
) -> Vec<String> {
    let Some(state) = elb::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    store
        .load_balancers
        .get(load_balancer_arn)
        .map(|held| held.listener_arns.clone())
        .unwrap_or_default()
}

/// The VPC the environment's target group belongs to: the one its configuration
/// names, else the one Amazon EC2 holds the environment's subnets in, else the
/// account's default VPC in the Region — and `None` where none of those resolves,
/// which is a target group reporting no `VpcId` rather than one in an invented
/// network.
fn resolved_vpc_id<Eng: Send + Sync + 'static>(
    engine: &Eng,
    plan: &EnvironmentIngressPlan,
) -> Option<String> {
    if let Some(vpc_id) = plan.vpc_id.clone() {
        return Some(vpc_id);
    }
    let state = ec2::service_state(engine)?;
    let store = state.lock();
    plan.subnets
        .iter()
        .find_map(|subnet_id| {
            store
                .subnets
                .get(subnet_id.as_str())
                .and_then(|subnet| subnet.vpc_id.clone())
        })
        .or_else(|| store.default_vpc_id(&plan.region))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the kinds of load balancer Elastic Load Balancing v2 holds a
    /// resource for are the two v2 families; the classic one belongs to the other
    /// API. Every value the published restriction states is a row, plus a value
    /// the restriction does not state at all.
    #[test]
    fn only_the_v2_families_are_served_by_elastic_load_balancing_v2() {
        let expected = [
            (LOAD_BALANCER_TYPE_CLASSIC, false),
            (LOAD_BALANCER_TYPE_APPLICATION, true),
            (LOAD_BALANCER_TYPE_NETWORK, true),
            ("gateway", false),
            ("", false),
        ];
        for (load_balancer_type, v2) in expected {
            assert_eq!(
                is_elbv2_load_balancer_type(load_balancer_type),
                v2,
                "case {load_balancer_type:?}: expected {v2}, got {}",
                is_elbv2_load_balancer_type(load_balancer_type)
            );
        }
        for load_balancer_type in LOAD_BALANCER_TYPES {
            assert!(
                *load_balancer_type == LOAD_BALANCER_TYPE_CLASSIC
                    || is_elbv2_load_balancer_type(load_balancer_type),
                "case {load_balancer_type:?}: every published type is classic or a v2 family"
            );
        }
    }

    /// RULE: a name an environment's balancer or target group is held under is a
    /// name Elastic Load Balancing admits — at most 32 characters of letters,
    /// digits and hyphens, ending in neither.
    #[test]
    fn every_derived_name_is_one_elastic_load_balancing_admits() {
        let rows = [
            ("a generated environment id", "e-2034fe392d", "default"),
            ("a long process name", "e-2034fe392d", "a-very-long-process-name"),
            ("a process named with punctuation", "e-abcdef0123", "api/v1"),
            ("the shortest id", "e-1", "p"),
        ];
        for (case, environment_id, process) in rows {
            for name in [
                environment_load_balancer_name(environment_id),
                environment_target_group_name(environment_id, process),
            ] {
                assert!(
                    !name.is_empty()
                        && name.len() <= MAX_ELB_RESOURCE_NAME
                        && !name.ends_with('-')
                        && name
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-'),
                    "case {case:?}: expected a name of at most {MAX_ELB_RESOURCE_NAME} \
                     admissible characters, got {name:?}"
                );
            }
        }
    }

    /// RULE: the listeners an environment's balancer answers on are the ones its
    /// configuration states — the default one, every further port a namespace
    /// names, and neither where that listener's own `ListenerEnabled` says it is
    /// not served. The family decides the protocol a listener the configuration
    /// states none for speaks.
    #[test]
    fn the_configured_listeners_are_the_ones_the_balancer_answers_on() {
        let setting = |namespace: &str, option_name: &str, value: &str| ConfigurationOptionSetting {
            namespace: Some(namespace.to_string()),
            option_name: Some(option_name.to_string()),
            value: Some(value.to_string()),
            resource_name: None,
        };
        /// One row: the case, the settings the configuration carries, the family
        /// its balancer belongs to, and the listeners it then answers on.
        type ListenerCase = (
            &'static str,
            Vec<ConfigurationOptionSetting>,
            &'static str,
            Vec<(i32, &'static str)>,
        );
        let rows: Vec<ListenerCase> = vec![
            (
                "a configuration naming no listener",
                Vec::new(),
                LOAD_BALANCER_TYPE_APPLICATION,
                vec![(80, "HTTP")],
            ),
            (
                "the same on a network balancer",
                Vec::new(),
                LOAD_BALANCER_TYPE_NETWORK,
                vec![(80, "TCP")],
            ),
            (
                "a second listener on its own port",
                vec![setting("aws:elbv2:listener:443", "Protocol", "HTTPS")],
                LOAD_BALANCER_TYPE_APPLICATION,
                vec![(80, "HTTP"), (443, "HTTPS")],
            ),
            (
                "the default listener disabled",
                vec![
                    setting("aws:elbv2:listener:default", "ListenerEnabled", "false"),
                    setting("aws:elbv2:listener:8443", "Protocol", "HTTPS"),
                ],
                LOAD_BALANCER_TYPE_APPLICATION,
                vec![(8443, "HTTPS")],
            ),
            (
                "a further listener disabled",
                vec![setting("aws:elbv2:listener:443", "ListenerEnabled", "false")],
                LOAD_BALANCER_TYPE_APPLICATION,
                vec![(80, "HTTP")],
            ),
            (
                "a scope that is not a port",
                vec![setting("aws:elbv2:listener:edge", "Protocol", "HTTPS")],
                LOAD_BALANCER_TYPE_APPLICATION,
                vec![(80, "HTTP")],
            ),
        ];
        for (case, settings, load_balancer_type, expected) in rows {
            let planned = planned_listeners(&settings, load_balancer_type);
            let reported: Vec<(i32, &str)> = planned
                .iter()
                .map(|listener| (listener.port, listener.protocol.as_str()))
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
