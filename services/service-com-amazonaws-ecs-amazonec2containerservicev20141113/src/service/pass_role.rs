// SPDX-License-Identifier: CC0-1.0

//! Whether the caller may HAND Amazon ECS the IAM roles its request names — the decision
//! taken beside this service's own action gate, before a handler runs.
//!
//! # The rule
//!
//! A request that names a role for Amazon ECS to act under hands that role over:
//!
//! * the task EXECUTION role, which the container agent acts as ("the task execution role
//!   that grants the Amazon ECS container agent permission to make Amazon Web Services API
//!   calls on your behalf", `RegisterTaskDefinition$executionRoleArn`);
//! * the TASK role its containers assume ("the role that containers in this task can assume",
//!   `TaskOverride$taskRoleArn`);
//! * the role a service lets Amazon ECS call a load balancer with ("the name or full Amazon
//!   Resource Name (ARN) of the IAM role that allows Amazon ECS to make calls to your load
//!   balancer on your behalf", `CreateService$role`);
//! * the role a service lets Amazon ECS shift its traffic between two target groups with ("the
//!   IAM role that grants Amazon ECS permission to call the Elastic Load Balancing APIs for
//!   you", `AdvancedConfiguration$roleArn`) and the one it lets Amazon ECS run a deployment
//!   lifecycle hook under ("the IAM role that grants Amazon ECS permission to call Lambda
//!   functions on your behalf", `DeploymentLifecycleHook$roleArn`);
//! * and every INFRASTRUCTURE role Amazon ECS manages a resource of the account with — "the
//!   Amazon ECS infrastructure IAM role that is used to manage your Amazon Web Services
//!   infrastructure": a Managed Instances provider's capacity
//!   (`CreateManagedInstancesProviderConfiguration$infrastructureRoleArn`), a gateway's load
//!   balancers (`CreateGatewayRequest$infrastructureRoleArn`), the Amazon EBS volume a launch
//!   configures (`ServiceManagedEBSVolumeConfiguration$roleArn`,
//!   `TaskManagedEBSVolumeConfiguration$roleArn`) and the VPC Lattice target group a service
//!   binds (`VpcLatticeConfiguration$roleArn`).
//!
//! Handing a role to a service is its own IAM action, `iam:PassRole`, granted on the role
//! being handed over — so a caller whose policies allow this service's action but not that one
//! is refused, and what it asked for is not created.
//!
//! The refusal is the same `AccessDeniedException` this service answers an action no policy
//! allows with, worded by the same shared sentence
//! ([`super::authorization::authorize_action`]): the principal, `iam:PassRole`, the role the
//! request named and which of IAM's rules withheld the grant. The model declares that error
//! on each of these operations (`@httpError 403`,
//! `smithy_query(query="operation",operation="RegisterTaskDefinition")`), which is the status
//! it is answered with.
//!
//! # Which roles, and whose decision
//!
//! The roles come from the REQUEST ([`passed_roles`]) rather than from a stored record, for
//! the reason the action gate beside it reads its resource from the request: a refused call
//! must not tell an unauthorized caller whether what it named exists. The ONE exception is the
//! pair a stored task-definition revision DECLARES: a call that puts a revision to work hands
//! Amazon ECS the roles that revision names — the registration that wrote them handed them over
//! for the registration, and the launch hands them over again for the task — so a launch is
//! judged on the roles it would actually run under, resolved out of the reference the request
//! carries exactly as the action gate resolves the revision it judges
//! ([`revision_roles`]). Each reference is resolved to the role's ARN through this crate's ONE
//! reading of a role reference
//! ([`crate::state::requested_role_arn`]), which is the resource a policy statement about that
//! role names. They are judged in the order Amazon ECS acts under them — the role the resource
//! itself is managed as, then the execution role, then the task role — so a request naming
//! several roles its caller may pass none of is refused on the first of them, and at most
//! [`MAX_PASSED_ROLES`] distinct roles are judged for one request.
//!
//! The decision itself is IAM's, taken through the one evaluation this service takes every
//! authorization decision through ([`super::authorization`]), so a caller the action gate does
//! not bound (the account's own published credential, a principal carrying a grant this
//! emulator cannot read) is not bounded here either.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::smithy_server_runtime::ServerHttpProtocol;

use crate::ops::types::*;
use crate::service::read_input;

/// The IAM action that hands one of the caller's roles to a service, as the IAM Service
/// Authorization Reference names it — granted on the role being handed over.
pub const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The IAM condition key naming the SERVICE a role is being handed to, which is what an
/// `iam:PassRole` grant is narrowed by ("iam:PassedToService — the service principal of the
/// service to which a role can be passed", IAM, *condition keys*): the way AWS's own
/// documentation writes a pass-role grant is to allow the action on the role and condition it on
/// the service it may be passed to, so a decision that states no value for the key refuses the
/// grant AWS admits the call under.
pub const PASSED_TO_SERVICE_CONDITION_KEY: &str = "iam:PassedToService";

/// The keys a pass decision DECLARES it models: the service the role is handed to is a fact of
/// WHICH member carried the reference, so the request determines it in full and a clause over it
/// is decided rather than left unanswered.
const PASS_ROLE_PUBLISHED_CONDITION_KEYS: &[&str] = &[PASSED_TO_SERVICE_CONDITION_KEY];

/// How many DISTINCT roles ONE request has judged.
///
/// A bound on the work one call costs rather than an Amazon ECS quota: a request hands over a
/// handful of roles — the two a task runs under, the one Amazon ECS manages the resource with,
/// the one a volume is created with, and one per VPC Lattice target group a service binds — so
/// the first this many DISTINCT roles a request names are judged and no more. The figure is
/// this service's rather than one a request chose, which is what keeps the decisions one call
/// takes independent of the length of a list a caller sent, exactly as the registrations'
/// `MAX_GUARDING_GROUPS` holds the groups a placement declares. A role named twice is one
/// decision, and a refusal among the roles judged refuses the call.
pub const MAX_PASSED_ROLES: usize = 16;

/// One role a request hands over, and the service it is handed TO — which is what narrows an
/// `iam:PassRole` grant written the way AWS documents one
/// ([`PASSED_TO_SERVICE_CONDITION_KEY`]).
///
/// The service follows from the MEMBER the reference came from rather than from any value the
/// request chose: the roles a task runs under are handed to the principal Amazon ECS assumes
/// them as for a task ([`crate::state::ECS_TASKS_SERVICE_PRINCIPAL`]), and a role Amazon ECS
/// manages a resource of the account with is handed to Amazon ECS itself
/// ([`crate::state::ECS_SERVICE_PRINCIPAL`]).
#[derive(Debug, Clone)]
pub struct PassedRole {
    /// The ARN of the role being handed over, which is the resource the decision is about.
    pub role_arn: String,
    /// The service principal that role is handed to.
    pub service: &'static str,
}

/// One role REFERENCE as the request spelled it, with the service it is handed to.
struct PassedReference {
    reference: Option<String>,
    service: &'static str,
}

/// Tag every reference of `references` as handed to `service`.
fn passed_to(references: Vec<Option<String>>, service: &'static str) -> Vec<PassedReference> {
    references
        .into_iter()
        .map(|reference| PassedReference { reference, service })
        .collect()
}

/// The roles the request `operation` hands Amazon ECS, as the ARNs IAM judges `iam:PassRole`
/// against and in the order Amazon ECS acts under them — empty for an operation whose request
/// names none, and for a body that cannot be read at all (which is the framework's own
/// refusal, not this layer's question).
///
/// Every value is read out of the request through the SAME protocol and generated input schema
/// the dispatch sequence will hand the handler ([`read_input`]), so this layer cannot judge a
/// different role from the one the operation would act under. `engine` is the shared store, read
/// for the one pair a request does not spell: the roles the task-definition revision a call puts
/// to work DECLARES ([`revision_roles`]).
pub fn passed_roles<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    region: &str,
) -> Vec<PassedRole> {
    resolved(references_of(engine, operation, protocol, req, region))
}

/// The role REFERENCES the request `operation` carries, in the order Amazon ECS acts under
/// them, exactly as the request spelled them and each with the service it is handed to.
fn references_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    region: &str,
) -> Vec<PassedReference> {
    // The roles a task RUNS under, handed to the principal Amazon ECS assumes them as.
    let run_as = |references: Vec<Option<String>>| {
        passed_to(references, crate::state::ECS_TASKS_SERVICE_PRINCIPAL)
    };
    // The roles Amazon ECS MANAGES a resource of the account with, handed to Amazon ECS itself.
    let managed_by =
        |references: Vec<Option<String>>| passed_to(references, crate::state::ECS_SERVICE_PRINCIPAL);
    // The roles a LAUNCH's own `overrides` may name — the execution role first, because Amazon
    // ECS acts as it before the containers are given the task role.
    let overridden = |overrides: Option<TaskOverride>| {
        let (execution, task) = overrides.map_or((None, None), |overrides| {
            (overrides.execution_role_arn, overrides.task_role_arn)
        });
        vec![execution, task]
    };
    // And the one the Amazon EBS volume it configures at launch is created with, which Amazon
    // ECS manages rather than runs as.
    let launch_volumes = |volumes: Option<Vec<TaskVolumeConfiguration>>| {
        configured_volumes(volumes)
            .filter_map(|volume| volume.managed_ebs_volume)
            .map(|volume| Some(volume.role_arn))
            .collect::<Vec<Option<String>>>()
    };
    match operation {
        // The revision being registered declares the roles every task of it runs under, so
        // the registration is where they are handed over — for a task definition of the
        // account's own and for a daemon's alike.
        "RegisterTaskDefinition" => read_input::<RegisterTaskDefinitionInput>(
            protocol,
            REGISTER_TASK_DEFINITION_INPUT_SCHEMA,
            req,
        )
        .map_or_else(Vec::new, |input| {
            run_as(vec![input.execution_role_arn, input.task_role_arn])
        }),
        "RegisterDaemonTaskDefinition" => read_input::<RegisterDaemonTaskDefinitionInput>(
            protocol,
            REGISTER_DAEMON_TASK_DEFINITION_INPUT_SCHEMA,
            req,
        )
        .map_or_else(Vec::new, |input| {
            run_as(vec![input.execution_role_arn, input.task_role_arn])
        }),
        // A launch hands over the roles its own `overrides` name, the one its volume
        // configuration names, and the pair the revision it RUNS declares — Amazon ECS acts
        // as the execution role and hands the containers the task role whichever of the two
        // fixed them.
        "RunTask" => read_input::<RunTaskInput>(protocol, RUN_TASK_INPUT_SCHEMA, req)
            .map_or_else(Vec::new, |input| {
                let mut references = run_as(revision_roles(
                    engine,
                    region,
                    Some(&input.task_definition),
                ));
                references.extend(run_as(overridden(input.overrides)));
                references.extend(managed_by(launch_volumes(input.volume_configurations)));
                references
            }),
        "StartTask" => read_input::<StartTaskInput>(protocol, START_TASK_INPUT_SCHEMA, req)
            .map_or_else(Vec::new, |input| {
                let mut references = run_as(revision_roles(
                    engine,
                    region,
                    Some(&input.task_definition),
                ));
                references.extend(run_as(overridden(input.overrides)));
                references.extend(managed_by(launch_volumes(input.volume_configurations)));
                references
            }),
        // A service hands over the role Amazon ECS reaches its load balancer with, the
        // infrastructure roles its volume and VPC Lattice configurations name, the roles its
        // blue/green bindings and deployment lifecycle hooks name, and the pair the revision its
        // tasks run declares.
        "CreateService" => {
            read_input::<CreateServiceInput>(protocol, CREATE_SERVICE_INPUT_SCHEMA, req)
                .map_or_else(Vec::new, |input| {
                    let mut references = run_as(revision_roles(
                        engine,
                        region,
                        input.task_definition.as_deref(),
                    ));
                    let mut managed = vec![input.role];
                    managed.extend(service_infrastructure_roles(
                        input.volume_configurations,
                        input.vpc_lattice_configurations,
                    ));
                    managed.extend(deployment_managed_roles(
                        input.load_balancers,
                        input.deployment_configuration,
                    ));
                    references.extend(managed_by(managed));
                    references
                })
        }
        // An update hands over the same infrastructure, blue/green and lifecycle-hook roles for
        // the configurations it replaces, and the revision's pair when it moves the service onto
        // one; it names no `role` of its own — the role a service registers its targets through
        // is fixed when it is made.
        "UpdateService" => {
            read_input::<UpdateServiceInput>(protocol, UPDATE_SERVICE_INPUT_SCHEMA, req)
                .map_or_else(Vec::new, |input| {
                    let mut references = run_as(revision_roles(
                        engine,
                        region,
                        input.task_definition.as_deref(),
                    ));
                    references.extend(managed_by(service_infrastructure_roles(
                        input.volume_configurations,
                        input.vpc_lattice_configurations,
                    )));
                    references.extend(managed_by(deployment_managed_roles(
                        input.load_balancers,
                        input.deployment_configuration,
                    )));
                    references
                })
        }
        // A task set runs a revision of its own, so it hands over that revision's pair — and
        // the role each of its own load-balancer bindings names for the traffic shift.
        "CreateTaskSet" => {
            read_input::<CreateTaskSetInput>(protocol, CREATE_TASK_SET_INPUT_SCHEMA, req)
                .map_or_else(Vec::new, |input| {
                    let mut references =
                        run_as(revision_roles(engine, region, Some(&input.task_definition)));
                    references.extend(managed_by(deployment_managed_roles(
                        input.load_balancers,
                        None,
                    )));
                    references
                })
        }
        // The role Amazon ECS manages a Managed Instances provider's capacity as.
        "CreateCapacityProvider" => read_input::<CreateCapacityProviderInput>(
            protocol,
            CREATE_CAPACITY_PROVIDER_INPUT_SCHEMA,
            req,
        )
        .map_or_else(Vec::new, |input| {
            managed_by(vec![input
                .managed_instances_provider
                .map(|provider| provider.infrastructure_role_arn)])
        }),
        "UpdateCapacityProvider" => read_input::<UpdateCapacityProviderInput>(
            protocol,
            UPDATE_CAPACITY_PROVIDER_INPUT_SCHEMA,
            req,
        )
        .map_or_else(Vec::new, |input| {
            managed_by(vec![input
                .managed_instances_provider
                .map(|provider| provider.infrastructure_role_arn)])
        }),
        // The role Amazon ECS manages a gateway's infrastructure as.
        "CreateGateway" => {
            read_input::<CreateGatewayInput>(protocol, CREATE_GATEWAY_INPUT_SCHEMA, req)
                .map_or_else(Vec::new, |input| {
                    managed_by(vec![Some(input.infrastructure_role_arn)])
                })
        }
        "UpdateGateway" => {
            read_input::<UpdateGatewayInput>(protocol, UPDATE_GATEWAY_INPUT_SCHEMA, req)
                .map_or_else(Vec::new, |input| {
                    managed_by(vec![input.infrastructure_role_arn])
                })
        }
        // A gateway service hands over all three: the infrastructure role Amazon ECS manages
        // it as, and the execution and task roles its own task runs under.
        "CreateExpressGatewayService" => read_input::<CreateExpressGatewayServiceInput>(
            protocol,
            CREATE_EXPRESS_GATEWAY_SERVICE_INPUT_SCHEMA,
            req,
        )
        .map_or_else(Vec::new, |input| {
            let mut references = managed_by(vec![Some(input.infrastructure_role_arn)]);
            references.extend(run_as(vec![
                input.execution_role_arn,
                input.task_role_arn,
            ]));
            references
        }),
        "UpdateExpressGatewayService" => read_input::<UpdateExpressGatewayServiceInput>(
            protocol,
            UPDATE_EXPRESS_GATEWAY_SERVICE_INPUT_SCHEMA,
            req,
        )
        .map_or_else(Vec::new, |input| {
            run_as(vec![input.execution_role_arn, input.task_role_arn])
        }),
        // Every other operation of this service names no role for Amazon ECS to act under.
        _ => Vec::new(),
    }
}

/// The roles the task-definition revision a `taskDefinition` reference addresses DECLARES —
/// its execution role first, because Amazon ECS acts as it before the containers are given the
/// task role.
///
/// A call that puts a revision to work hands Amazon ECS those roles: `RunTask` runs "the task
/// execution role that grants the Amazon ECS container agent permission to make Amazon Web
/// Services API calls on your behalf" and gives its containers "the role that containers in
/// this task can assume", both of which the REVISION fixed, so the caller has to be allowed to
/// hand them over at the launch and not only at the registration that wrote them.
///
/// The revision is resolved out of the reference the request carries exactly as the action gate
/// resolves the one it judges — the revision a reference SPELLS, else "the latest ACTIVE
/// revision" of the family it names
/// ([`crate::state::ComAmazonawsEcsAmazonec2containerservicev20141113State::referenced_revision`])
/// — so the roles judged are the ones the task would run under. Empty for a request naming no
/// revision of this account's at all: there is no revision for the call to act on, and the
/// operation's own not-found refusal is what such a call earns.
///
/// Read under this service's own lock, which is given up before any decision is taken: only
/// owned values leave it, the same contract every cross-store step of this crate keeps.
fn revision_roles<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    reference: Option<&str>,
) -> Vec<Option<String>> {
    let Some((family, revision)) =
        reference.and_then(crate::state::parse_task_definition_reference)
    else {
        return Vec::new();
    };
    let Some(state) = crate::state::service_state(engine) else {
        return Vec::new();
    };
    let held = state.lock();
    held.referenced_revision(region, &family, revision)
        .map_or_else(Vec::new, |definition| {
            vec![
                definition.execution_role_arn.clone(),
                definition.task_role_arn.clone(),
            ]
        })
}

/// The infrastructure roles a SERVICE's own configurations name: the one the Amazon EBS volume
/// it configures at launch is created with, then the one it binds each VPC Lattice target
/// group with.
fn service_infrastructure_roles(
    volumes: Option<Vec<ServiceVolumeConfiguration>>,
    lattice: Option<Vec<VpcLatticeConfiguration>>,
) -> Vec<Option<String>> {
    configured_volumes(volumes)
        .filter_map(|volume| volume.managed_ebs_volume)
        .map(|volume| Some(volume.role_arn))
        .chain(
            lattice
                .unwrap_or_default()
                .into_iter()
                .take(MAX_PASSED_ROLES)
                .map(|configuration| Some(configuration.role_arn)),
        )
        .collect()
}

/// The roles a service's own LOAD-BALANCER and DEPLOYMENT settings hand Amazon ECS: the one each
/// `loadBalancers` entry's blue/green configuration names ("the IAM role that grants Amazon ECS
/// permission to call the Elastic Load Balancing APIs for you", `AdvancedConfiguration$roleArn`),
/// then the one each deployment lifecycle hook names ("the IAM role that grants Amazon ECS
/// permission to call Lambda functions on your behalf", `DeploymentLifecycleHook$roleArn`).
///
/// Both are roles AMAZON ECS acts under rather than roles a task runs as — it shifts the traffic
/// and invokes the hook's function itself — so they are handed to Amazon ECS, exactly as the
/// load-balancer role of `CreateService$role` is. At most [`MAX_PASSED_ROLES`] entries of each
/// list are read, so the work one request costs stays this service's figure rather than the
/// length of a list a caller sent.
fn deployment_managed_roles(
    load_balancers: Option<Vec<LoadBalancer>>,
    deployment: Option<DeploymentConfiguration>,
) -> Vec<Option<String>> {
    load_balancers
        .unwrap_or_default()
        .into_iter()
        .take(MAX_PASSED_ROLES)
        .filter_map(|balancer| balancer.advanced_configuration)
        .map(|advanced| advanced.role_arn)
        .chain(
            deployment
                .and_then(|configuration| configuration.lifecycle_hooks)
                .unwrap_or_default()
                .into_iter()
                .take(MAX_PASSED_ROLES)
                .map(|hook| hook.role_arn),
        )
        .collect()
}

/// The volume configurations of a request the gate reads: the first
/// [`crate::state::MAX_VOLUME_CONFIGURATIONS`] of them, because "the volume configuration may
/// contain multiple volumes but only one volume configured at launch is supported" — a longer
/// list configures volumes no revision could hold and is refused by the operation itself.
fn configured_volumes<Volume>(
    volumes: Option<Vec<Volume>>,
) -> impl Iterator<Item = Volume> {
    volumes
        .unwrap_or_default()
        .into_iter()
        .take(crate::state::MAX_VOLUME_CONFIGURATIONS)
}

/// The distinct roles `references` name, in the order they were named and at most
/// [`MAX_PASSED_ROLES`] of them, each with the service it is handed to.
///
/// Each reference is resolved through this crate's one reading of a role reference
/// ([`crate::state::requested_role_arn`]), which answers the ARN a value already spelling one
/// names and the ARN of the role of that name in this account otherwise, and nothing for a
/// member that is absent or spells nothing but whitespace — so a member naming no role hands
/// nothing over. A role named twice is one decision, taken for the FIRST member that named it.
fn resolved(references: Vec<PassedReference>) -> Vec<PassedRole> {
    let mut roles: Vec<PassedRole> = Vec::new();
    for PassedReference { reference, service } in references {
        if roles.len() >= MAX_PASSED_ROLES {
            break;
        }
        let Some(role_arn) = crate::state::requested_role_arn(reference.as_deref()) else {
            continue;
        };
        if !roles.iter().any(|held| held.role_arn == role_arn) {
            roles.push(PassedRole { role_arn, service });
        }
    }
    roles
}

/// The refusal this request earns for a role its caller may not hand to Amazon ECS, or
/// `None` when IAM permits every role it names (and for every operation and caller the
/// decision does not bound — see the module docs).
///
/// Taken before anything the request names is resolved or written, so a refused call leaves
/// the account exactly as it was.
pub fn pass_role_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    region: &str,
) -> Option<AccessDeniedException> {
    passed_roles(engine, operation, protocol, req, region)
        .into_iter()
        .find_map(|passed| {
            // The hand-over's own condition key travels with the decision: the service the
            // role is handed to is what a grant written the way AWS documents one is narrowed
            // by ([`PASSED_TO_SERVICE_CONDITION_KEY`]), and it follows from the member that
            // carried the reference rather than from any value the request chose.
            super::authorization::authorize_action(
                engine,
                ctx,
                PASS_ROLE_ACTION,
                &passed.role_arn,
                &[(
                    PASSED_TO_SERVICE_CONDITION_KEY.to_string(),
                    passed.service.to_string(),
                )],
                PASS_ROLE_PUBLISHED_CONDITION_KEYS,
            )
            .err()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The roles `references` hand over, as the ARNs IAM is asked about — the test's reading
    /// of what [`resolved`] answered, so a row states the resources and not the shape they
    /// travel in.
    fn judged_arns(references: Vec<PassedReference>) -> Vec<String> {
        resolved(references)
            .into_iter()
            .map(|passed| passed.role_arn)
            .collect()
    }

    /// The same references handed to the principal a task's roles go to, which is the service
    /// every row below is about.
    fn run_as(references: Vec<Option<String>>) -> Vec<PassedReference> {
        passed_to(references, crate::state::ECS_TASKS_SERVICE_PRINCIPAL)
    }

    /// RULE: the resource `iam:PassRole` is judged against is the ARN of the role the request
    /// handed over — the ARN itself when the member carries one, and the ARN of the role of
    /// that name in this account when it carries a name — and a member naming no role hands
    /// nothing over.
    #[test]
    fn a_passed_role_is_judged_on_the_roles_own_arn() {
        let account = ::engine::emulator_account_id();
        // (case, what the request carried, the resource IAM is asked about)
        let rows: &[(&str, Option<&str>, Option<String>)] = &[
            (
                "a full role ARN",
                Some("arn:aws:iam::000000000000:role/execution"),
                Some(format!("arn:aws:iam::{account}:role/execution")),
            ),
            (
                "a role ARN carrying a path",
                Some("arn:aws:iam::000000000000:role/team/execution"),
                Some(format!("arn:aws:iam::{account}:role/team/execution")),
            ),
            (
                "a bare role name",
                Some("ecsLoadBalancerRole"),
                Some(format!("arn:aws:iam::{account}:role/ecsLoadBalancerRole")),
            ),
            (
                "a role name prefixed with its path",
                Some("/foo/bar"),
                Some(format!("arn:aws:iam::{account}:role/foo/bar")),
            ),
            ("a member the request left out", None, None),
            ("an empty value", Some(""), None),
            ("a value spelling nothing but whitespace", Some("   "), None),
        ];
        for (case, carried, expected) in rows {
            let judged = judged_arns(run_as(vec![carried.map(ToString::to_string)]));
            let expected: Vec<String> = expected.clone().into_iter().collect();
            assert_eq!(
                judged, expected,
                "case {case:?}: expected {expected:?}, got {judged:?}"
            );
        }
    }

    /// RULE: the service a role is handed TO follows from the member that carried it — the
    /// roles a task runs under go to the principal Amazon ECS assumes them as, and a role
    /// Amazon ECS manages a resource of the account with goes to Amazon ECS itself — which is
    /// what an `iam:PassRole` grant narrowed by `iam:PassedToService` is decided against.
    #[test]
    fn a_passed_role_carries_the_service_it_is_handed_to() {
        // (case, the references, the service each is handed to)
        let rows: &[(&str, &'static str)] = &[
            ("a role a task runs under", crate::state::ECS_TASKS_SERVICE_PRINCIPAL),
            (
                "a role Amazon ECS manages a resource with",
                crate::state::ECS_SERVICE_PRINCIPAL,
            ),
        ];
        for (case, service) in rows {
            let judged = resolved(passed_to(vec![Some("handed".to_string())], service));
            assert_eq!(
                judged.len(),
                1,
                "case {case:?}: expected the one role handed over, got {judged:?}"
            );
            assert_eq!(
                judged[0].service, *service,
                "case {case:?}: expected the role handed to {service:?}, got {:?}",
                judged[0].service
            );
        }
    }

    /// RULE: one request has at most [`MAX_PASSED_ROLES`] DISTINCT roles judged, and a role
    /// named twice is one decision — so the work one call costs is this service's figure
    /// rather than the length of a list a caller sent.
    #[test]
    fn one_request_has_its_distinct_roles_judged_once_and_bounded() {
        let repeated = vec![Some("one".to_string()), Some("one".to_string())];
        let judged = judged_arns(run_as(repeated));
        assert_eq!(
            judged.len(),
            1,
            "case \"a role named twice\": expected one decision, got {judged:?}"
        );
        let many: Vec<Option<String>> = (0..MAX_PASSED_ROLES * 3)
            .map(|index| Some(format!("role{index}")))
            .collect();
        let judged = judged_arns(run_as(many));
        assert_eq!(
            judged.len(),
            MAX_PASSED_ROLES,
            "case \"a list longer than the bound\": expected {MAX_PASSED_ROLES} roles, got \
             {judged:?}"
        );
    }

    /// One `loadBalancers` entry whose blue/green configuration names `role` — and one that
    /// states no configuration at all when `role` is `None`.
    fn binding(role: Option<&str>) -> LoadBalancer {
        LoadBalancer {
            target_group_arn: Some("a-group".to_string()),
            advanced_configuration: role.map(|role| AdvancedConfiguration {
                role_arn: Some(role.to_string()),
                ..AdvancedConfiguration::default()
            }),
            ..LoadBalancer::default()
        }
    }

    /// A deployment configuration whose lifecycle hooks name `roles`.
    fn hooks(roles: &[&str]) -> DeploymentConfiguration {
        DeploymentConfiguration {
            lifecycle_hooks: Some(
                roles
                    .iter()
                    .map(|role| DeploymentLifecycleHook {
                        role_arn: Some((*role).to_string()),
                        ..DeploymentLifecycleHook::default()
                    })
                    .collect(),
            ),
            ..DeploymentConfiguration::default()
        }
    }

    /// One row of the deployment-settings table: the case, the bindings the request carries, the
    /// deployment configuration it carries, and the references the two hand over.
    type SettingsRow = (
        &'static str,
        Option<Vec<LoadBalancer>>,
        Option<DeploymentConfiguration>,
        Vec<&'static str>,
    );

    /// RULE: a service's own load-balancer and deployment settings hand over every role they
    /// name — the traffic-shift role of each binding's blue/green configuration and the role of
    /// each deployment lifecycle hook — and a setting that names none hands nothing over.
    #[test]
    fn a_services_deployment_settings_hand_over_the_roles_they_name() {
        let rows: Vec<SettingsRow> = vec![
            ("neither member stated", None, None, Vec::new()),
            (
                "a binding with no blue/green configuration",
                Some(vec![binding(None)]),
                None,
                Vec::new(),
            ),
            (
                "a binding whose blue/green configuration names one",
                Some(vec![binding(Some("shift"))]),
                None,
                vec!["shift"],
            ),
            (
                "a lifecycle hook naming one",
                None,
                Some(hooks(&["hook"])),
                vec!["hook"],
            ),
            (
                "both, the binding's first",
                Some(vec![binding(Some("shift"))]),
                Some(hooks(&["hook"])),
                vec!["shift", "hook"],
            ),
            (
                "a hook that names no role",
                None,
                Some(DeploymentConfiguration {
                    lifecycle_hooks: Some(vec![DeploymentLifecycleHook::default()]),
                    ..DeploymentConfiguration::default()
                }),
                Vec::new(),
            ),
        ];
        for (case, load_balancers, deployment, expected) in rows {
            let answered: Vec<String> = deployment_managed_roles(load_balancers, deployment)
                .into_iter()
                .flatten()
                .collect();
            let expected: Vec<String> = expected.into_iter().map(ToString::to_string).collect();
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }

        // And each list is bounded by this service's own figure rather than by the length a
        // caller sent.
        let long: Vec<LoadBalancer> = (0..MAX_PASSED_ROLES * 3)
            .map(|index| binding(Some(&format!("shift{index}"))))
            .collect();
        let answered = deployment_managed_roles(Some(long), None);
        assert_eq!(
            answered.len(),
            MAX_PASSED_ROLES,
            "case \"a list longer than the bound\": expected {MAX_PASSED_ROLES} references, got \
             {answered:?}"
        );
    }
}
