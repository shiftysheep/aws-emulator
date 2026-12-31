// SPDX-License-Identifier: CC0-1.0

//! The TASK DEFINITION one configuration of an Express service runs: the revision Amazon ECS
//! registers for a configuration that states a container, and what a revision the CALLER
//! manages has to say for itself before a configuration may run it.
//!
//! # The rule
//!
//! `ExpressGatewayServiceConfiguration$taskDefinitionArn`: "The ARN of the task definition
//! used by this service revision. This is present for all Express services and reflects the
//! task definition in use, whether managed by Amazon ECS or provided by the customer." So
//! EVERY configuration an Express service reports names a task definition — the one the
//! request named, or the one Amazon ECS registered for the container the request described —
//! and a client can read which revision each configuration serves.
//!
//! The revision Amazon ECS registers is a REGISTERED revision, held in the same map
//! `RegisterTaskDefinition` writes to ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::task_definitions`]),
//! so `DescribeTaskDefinition` and `ListTaskDefinitions` answer for the ARN a configuration
//! reports rather than the ARN naming nothing. It is rendered from the configuration the
//! service runs: the container is the one the Express API publishes the service port on
//! ([`EXPRESS_MAIN_CONTAINER_NAME`]), the task size and the roles are the configuration's,
//! and the platform is the architecture it states on the one operating system an Express
//! service runs ("The operating system family for an Express service is always LINUX").
//!
//! # The revision a CALLER manages
//!
//! `CreateExpressGatewayService$taskDefinitionArn`: "The task definition must have a
//! container named Main with a single TCP port mapping that includes a container port and
//! port name. The task definition must also have FARGATE compatibility." An Express service
//! routes the load balancer's traffic to that container's port, so a revision that publishes
//! no such port is one the service would have nothing to route to — which is why it is
//! refused at the call that would run it ([`express_task_definition_violation`]) rather than
//! discovered when traffic fails.

use super::*;

use crate::ops::types::{
    ExpressGatewayServiceAwsLogsConfiguration, LogConfiguration, RepositoryCredentials,
};

/// The container an Express service's task definition publishes the service port on, as
/// `CreateExpressGatewayService$taskDefinitionArn` names it: "The task definition must have a
/// container named Main".
///
/// Read where a caller-managed revision is checked and where Amazon ECS renders one of its
/// own, so both say the same name.
pub const EXPRESS_MAIN_CONTAINER_NAME: &str = "Main";

/// The `PortMapping$name` of the mapping that container publishes in a revision Amazon ECS
/// renders: the rule it is rendered to satisfy requires "a single TCP port mapping that
/// includes a container port and port name", and the name is not a value any request carries,
/// so it is derived from the container's own name in the alphabet a port name is spelled in
/// ("lowercase letters, numbers, underscores (_), and hyphens (-)").
pub const EXPRESS_MAIN_PORT_NAME: &str = "main";

/// The refusal a `taskDefinitionArn` naming a revision that publishes no service port earns:
/// ONE fixed sentence carrying nothing from the request — what the caller has to change is
/// the revision, not a value of this call. RECORDED wording.
pub const EXPRESS_MAIN_CONTAINER_MESSAGE: &str =
    "Task definition must have a container named Main";

/// The refusal a `taskDefinitionArn` naming a revision Fargate could not run earns: "The task
/// definition must also have FARGATE compatibility", which an Express service's tasks are run
/// on.
pub const EXPRESS_FARGATE_COMPATIBILITY_MESSAGE: &str =
    "The task definition must have FARGATE compatibility.";

/// The refusal every writer of the revision map answers when the store has no room for
/// another revision.
///
/// THE EMULATOR'S OWN bound, not an AWS quota ([`MAX_TASK_DEFINITIONS`]): the revisions are
/// held in this process, so a caller that registered without end would grow this store
/// without end. Worded once, because two writers of one map refuse its ceiling the same way —
/// `RegisterTaskDefinition`, and the revision an Express service's configuration is rendered
/// onto ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::express_configuration`]).
pub fn task_definition_ceiling_message() -> String {
    format!("this emulator holds at most {MAX_TASK_DEFINITIONS} task-definition revisions")
}

/// Why `record` cannot be the task definition of an Express service's configuration, or
/// `None` when it can.
///
/// The two conditions the member states, in the order it states them: the MAIN container with
/// its one TCP port mapping, and the Fargate compatibility the stored revision's own
/// parameters decide ([`TaskDefinitionRecord::compatibilities`], the same list
/// `DescribeTaskDefinition` reports — never the `requiresCompatibilities` the registration
/// asked for).
pub fn express_task_definition_violation(record: &TaskDefinitionRecord) -> Option<&'static str> {
    let publishes_service_port = record
        .container_definitions
        .iter()
        .find(|container| container.name.as_deref() == Some(EXPRESS_MAIN_CONTAINER_NAME))
        .is_some_and(express_main_port_mapping);
    if !publishes_service_port {
        return Some(EXPRESS_MAIN_CONTAINER_MESSAGE);
    }
    if !record
        .compatibilities()
        .iter()
        .any(|launch_type| launch_type == LAUNCH_TYPE_FARGATE)
    {
        return Some(EXPRESS_FARGATE_COMPATIBILITY_MESSAGE);
    }
    None
}

/// Whether `container` publishes the service port: "a single TCP port mapping that includes a
/// container port and port name".
///
/// A mapping's protocol is read with the default a mapping that declares none carries
/// ([`DEFAULT_PORT_PROTOCOL`], "The default is tcp"), so a revision that left the member out
/// publishes a TCP port.
fn express_main_port_mapping(container: &ContainerDefinition) -> bool {
    let mappings = container.port_mappings.as_deref().unwrap_or_default();
    let [mapping] = mappings else {
        return false;
    };
    mapping.container_port.is_some()
        && mapping.name.as_deref().is_some_and(|name| !name.is_empty())
        && mapping
            .protocol
            .as_deref()
            .unwrap_or(DEFAULT_PORT_PROTOCOL)
            .eq_ignore_ascii_case(DEFAULT_PORT_PROTOCOL)
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Why the `taskDefinitionArn` an Express request names cannot be the task definition of
    /// one of its configurations, or `None` when it can.
    ///
    /// Both Express operations that take the member answer the same question the same way:
    /// the value has to name a revision this Region holds and can still run work with
    /// ([`Self::usable_revision`], the one resolution every call that puts a revision to
    /// work goes through), and that revision has to publish the service port
    /// ([`express_task_definition_violation`]). A value naming no revision at all is
    /// reported as the Express surface reports an identifier that resolves to nothing
    /// ([`express_resource_not_found_message`]).
    pub fn express_task_definition_refusal(&self, region: &str, reference: &str) -> Option<String> {
        let Some((family, revision)) = parse_task_definition_reference(reference) else {
            return Some(express_resource_not_found_message(reference));
        };
        match self.usable_revision(region, &family, revision) {
            Err(TaskDefinitionRefusal::NotFound) => {
                Some(express_resource_not_found_message(reference))
            }
            Err(refusal) => Some(refusal.message()),
            Ok(record) => express_task_definition_violation(record).map(str::to_string),
        }
    }

    /// The configuration `requested` produces for the Express service `service_name`, given
    /// the configuration that service runs NOW (`None` for a create) — with the task
    /// definition it runs NAMED, whichever of the two it is — or the refusal for a store that
    /// has no room to register one.
    ///
    /// The one place both Express operations render a configuration, so the create's first
    /// configuration and every revision an update rolls out report a `taskDefinitionArn`
    /// the same way: the caller's own where the request named one
    /// ([`ExpressGatewayConfigurationRequest::resolve`] carries it through), and otherwise
    /// the revision Amazon ECS registers here for the container it describes.
    ///
    /// Registering one GROWS the revision map, so it is held to the same ceiling every other
    /// registration of this store is ([`MAX_TASK_DEFINITIONS`], the bound
    /// `RegisterTaskDefinition` refuses at): a call that would have to mint a revision the
    /// store has no room for is refused and writes nothing, rather than leaving the map to
    /// grow with every update.
    pub fn express_configuration(
        &mut self,
        region: &str,
        service_name: &str,
        requested: &ExpressGatewayConfigurationRequest,
        current: Option<&ExpressGatewayServiceConfiguration>,
        service_revision_arn: String,
        at: DateTime,
    ) -> Result<ExpressGatewayServiceConfiguration, String> {
        let mut configuration = requested.resolve(current, service_revision_arn, at);
        if configuration.task_definition_arn.is_none() {
            if self.task_definitions.len() >= MAX_TASK_DEFINITIONS {
                return Err(task_definition_ceiling_message());
            }
            configuration.task_definition_arn =
                Some(self.register_express_revision(region, service_name, &configuration, at));
        }
        Ok(configuration)
    }

    /// REGISTER the task definition `configuration` runs and answer its ARN: one revision of
    /// the family this Express service's revisions are registered under, stored in the same
    /// map a `RegisterTaskDefinition` writes to.
    ///
    /// The family is the service's own name — the name "becomes part of the service ARN and
    /// cannot be changed after the service is created", so every revision Amazon ECS
    /// registers for that service belongs to one family, and each update of the service adds
    /// the next revision of it ("Each time that you register a new revision of a task
    /// definition in the same family, the revision value always increases by one"), off the
    /// same per-family counter every other registration of this Region uses.
    fn register_express_revision(
        &mut self,
        region: &str,
        service_name: &str,
        configuration: &ExpressGatewayServiceConfiguration,
        at: DateTime,
    ) -> String {
        let family_key = (region.to_string(), service_name.to_string());
        let revision = self.next_revision.get(&family_key).copied().unwrap_or(1);
        let record = TaskDefinitionRecord {
            arn: task_definition_arn(region, service_name, revision),
            family: service_name.to_string(),
            revision,
            status: TASK_DEFINITION_ACTIVE.to_string(),
            container_definitions: vec![express_main_container(configuration, region)],
            // An Express service's tasks run on Fargate, which "only supports" the `awsvpc`
            // network mode, so that is the mode the revision declares and the mode its task
            // runs in.
            network_mode: NETWORK_MODE_AWSVPC.to_string(),
            declared_network_mode: Some(NETWORK_MODE_AWSVPC.to_string()),
            cpu: stored_task_cpu(configuration.cpu.as_deref()),
            memory: stored_task_memory(configuration.memory.as_deref()),
            volumes: Vec::new(),
            placement_constraints: Vec::new(),
            requires_compatibilities: vec![LAUNCH_TYPE_FARGATE.to_string()],
            task_role_arn: configuration.task_role_arn.clone(),
            execution_role_arn: configuration.execution_role_arn.clone(),
            pid_mode: None,
            ipc_mode: None,
            proxy_configuration: None,
            ephemeral_storage: None,
            // "Ensure that the container image you specify supports the architecture you
            // choose. The operating system family for an Express service is always LINUX."
            runtime_platform: Some(RuntimePlatform {
                cpu_architecture: configuration.cpu_architecture.clone(),
                operating_system_family: Some(DEFAULT_OS_FAMILY.to_string()),
            }),
            enable_fault_injection: None,
            trusted_execution_configuration: None,
            // The tags of an Express service are the SERVICE's own: nothing in the Express
            // API tags the revision it registers.
            tags: Vec::new(),
            registered_by: caller_identity_arn(),
            registered_at: at,
            deregistered_at: None,
            delete_requested_at: None,
        };
        let arn = record.arn.clone();
        self.next_revision.insert(family_key, revision + 1);
        self.task_definitions
            .insert((region.to_string(), service_name.to_string(), revision), record);
        arn
    }
}

/// The ONE container a revision Amazon ECS renders for an Express service holds: the primary
/// container of the configuration, under the name the Express API publishes the service port
/// on, with the mapping that publishes it.
///
/// Every member of `ExpressGatewayContainer` is carried onto the container definition the
/// revision stores, so what the service runs is what the request described: the image, the
/// command, the environment, the secrets, the registry credentials and the log configuration.
/// A configuration that describes no container at all renders one with no image, which is
/// the request's own `primaryContainer$image` being absent — never an image invented for it.
fn express_main_container(
    configuration: &ExpressGatewayServiceConfiguration,
    region: &str,
) -> ContainerDefinition {
    let container = configuration.primary_container.clone().unwrap_or_default();
    // "The port number on the container that receives traffic from the load balancer", with
    // the documented default already applied where the request named none
    // ([`express_primary_container`]).
    let container_port = container
        .container_port
        .unwrap_or(DEFAULT_EXPRESS_CONTAINER_PORT);
    ContainerDefinition {
        name: Some(EXPRESS_MAIN_CONTAINER_NAME.to_string()),
        image: Some(container.image.clone()),
        port_mappings: Some(vec![PortMapping {
            container_port: Some(container_port),
            // The `awsvpc` mode maps a container port onto the same host port
            // ([`is_static_port_mapping`]).
            host_port: Some(container_port),
            protocol: Some(DEFAULT_PORT_PROTOCOL.to_string()),
            name: Some(EXPRESS_MAIN_PORT_NAME.to_string()),
            app_protocol: None,
            container_port_range: None,
        }]),
        // The one container of the task is the one whose failure ends it.
        essential: Some(DEFAULT_CONTAINER_ESSENTIAL),
        command: container.command.clone(),
        environment: container.environment.clone(),
        secrets: container.secrets.clone(),
        repository_credentials: container
            .repository_credentials
            .as_ref()
            .and_then(|credentials| credentials.credentials_parameter.clone())
            .map(|credentials_parameter| RepositoryCredentials {
                credentials_parameter,
            }),
        log_configuration: container
            .aws_logs_configuration
            .as_ref()
            .map(|logs| express_log_configuration(logs, region)),
        ..ContainerDefinition::default()
    }
}

/// The `awslogs` configuration the container of such a revision carries for the log group
/// and stream prefix the Express request named
/// (`ExpressGatewayServiceAwsLogsConfiguration`), as the driver's own options spell them —
/// so the output of a task of this revision is delivered exactly as any other task's is
/// ([`super::container_logs`]).
fn express_log_configuration(
    logs: &ExpressGatewayServiceAwsLogsConfiguration,
    region: &str,
) -> LogConfiguration {
    let mut options = ::std::collections::HashMap::new();
    options.insert(
        super::container_logs::OPTION_LOG_GROUP.to_string(),
        logs.log_group.clone(),
    );
    options.insert(
        OPTION_STREAM_PREFIX.to_string(),
        logs.log_stream_prefix.clone(),
    );
    options.insert(
        super::container_logs::OPTION_LOG_REGION.to_string(),
        region.to_string(),
    );
    LogConfiguration {
        log_driver: LOG_DRIVER_AWSLOGS.to_string(),
        options: Some(options),
        secret_options: None,
    }
}
