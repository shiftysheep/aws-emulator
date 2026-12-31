// SPDX-License-Identifier: CC0-1.0

//! The CAPABILITIES the Amazon ECS container agent publishes about itself when it registers
//! the machine it runs on.
//!
//! `RegisterContainerInstance$attributes` is "the container instance attributes that this
//! container instance supports", and `ContainerInstance$attributes` reports them back — so what
//! a registered instance carries is the instance-derived facts the machine publishes
//! ([`super::ec2_capacity`]) TOGETHER with the capability set of the agent on it.
//!
//! WHICH capabilities that set holds is the other half of a rule this crate already states
//! once: `TaskDefinition$requiresAttributes` is derived from the features a revision declares
//! ([`super::TaskDefinitionRecord::requires_attributes`]), and a revision can only be placed on
//! an instance that registered the capabilities it names. The two have to be the same
//! vocabulary, or a client reading an instance's attributes would find a host that can run
//! nothing while Amazon ECS places such tasks on it all the same. So the agent this emulator
//! provisions publishes exactly the capabilities this service SERVES — every name the
//! requirement side of that rule can ask for — and each name is spelled once, in the constant
//! both sides read.
//!
//! The names themselves are the Amazon ECS container-agent capabilities, as the agent
//! publishes them: the `ecs.capability.<feature>` and
//! `com.amazonaws.ecs.capability.<feature>` families, with one entry per container-runtime API
//! version a feature is served at and one per NAMED member of a modelled set (a log driver, a
//! log router).

use super::*;

/// The container-runtime API versions the agent publishes, lowest first: the versions the
/// features of this service are served at ([`super::TaskDefinitionRecord::requires_attributes`]
/// derives a requirement for each of them), so an instance carries every version a revision of
/// this service can ask of it.
const AGENT_DOCKER_REMOTE_API_VERSIONS: [&str; 8] = [
    ATTRIBUTE_DOCKER_REMOTE_API_1_17,
    ATTRIBUTE_DOCKER_REMOTE_API_1_18,
    ATTRIBUTE_DOCKER_REMOTE_API_1_19,
    ATTRIBUTE_DOCKER_REMOTE_API_1_21,
    ATTRIBUTE_DOCKER_REMOTE_API_1_22,
    ATTRIBUTE_DOCKER_REMOTE_API_1_24,
    ATTRIBUTE_DOCKER_REMOTE_API_1_25,
    ATTRIBUTE_DOCKER_REMOTE_API_1_29,
];

/// The capabilities the agent publishes that are a feature of the AGENT itself rather than of a
/// member of a modelled set: its task networking, the identities it serves to a task's
/// containers and to its own pulls, the secret stores and the environment-file store it reads,
/// the file system it mounts for a task and the authorization it mounts one under, the GPU it
/// shares between containers, the proxy it redirects a task's traffic through, the container it
/// may run privileged, the probes and the startup ordering it runs, the restart policy it
/// applies and the fault-injection requests it accepts.
const AGENT_FEATURE_CAPABILITIES: [&str; 17] = [
    ATTRIBUTE_TASK_ENI,
    ATTRIBUTE_TASK_IAM_ROLE,
    ATTRIBUTE_ECR_AUTH,
    ATTRIBUTE_EXECUTION_ROLE_ECR_PULL,
    ATTRIBUTE_EXECUTION_ROLE_AWSLOGS,
    ATTRIBUTE_SECRETS_ASM_ENVIRONMENT,
    ATTRIBUTE_SECRETS_SSM_ENVIRONMENT,
    ATTRIBUTE_SECRETS_ASM_LOG_DRIVER,
    ATTRIBUTE_SECRETS_SSM_LOG_DRIVER,
    ATTRIBUTE_ENV_FILES_S3,
    ATTRIBUTE_EFS,
    ATTRIBUTE_EFS_AUTH,
    ATTRIBUTE_GPU_SHARING_MPS,
    ATTRIBUTE_APP_MESH,
    ATTRIBUTE_PRIVILEGED_CONTAINER,
    ATTRIBUTE_CONTAINER_HEALTH_CHECK,
    ATTRIBUTE_CONTAINER_ORDERING,
];

/// The rest of the agent's own features, named apart from the list above only because each is
/// spelled in the module that derives the requirement for it: the policy it restarts a
/// container under and the fault-injection endpoint it serves.
const AGENT_LIFECYCLE_CAPABILITIES: [&str; 2] =
    [ATTRIBUTE_CONTAINER_RESTART_POLICY, ATTRIBUTE_FAULT_INJECTION];

/// The capabilities the agent publishes for the NAMED members of the two modelled sets a
/// revision addresses it by: one log driver (`LogConfiguration$logDriver`,
/// [`crate::ops::types::LOG_DRIVER_VALUES`]) and one log router (`FirelensConfiguration$type`,
/// [`crate::ops::types::FIRELENS_CONFIGURATION_TYPE_VALUES`]) per entry, each completing the
/// prefix its family is published under ([`ATTRIBUTE_LOGGING_DRIVER_PREFIX`],
/// [`ATTRIBUTE_FIRELENS_PREFIX`]). Written out rather than assembled, so the published set
/// costs no formatting at all; the test below holds them to those two sets member for member,
/// so a name added to either set and missing here fails rather than passing unnoticed.
const AGENT_LOG_CAPABILITIES: [&str; 10] = [
    "com.amazonaws.ecs.capability.logging-driver.awsfirelens",
    "com.amazonaws.ecs.capability.logging-driver.awslogs",
    "com.amazonaws.ecs.capability.logging-driver.fluentd",
    "com.amazonaws.ecs.capability.logging-driver.gelf",
    "com.amazonaws.ecs.capability.logging-driver.journald",
    "com.amazonaws.ecs.capability.logging-driver.json-file",
    "com.amazonaws.ecs.capability.logging-driver.splunk",
    "com.amazonaws.ecs.capability.logging-driver.syslog",
    "ecs.capability.firelens.fluentbit",
    "ecs.capability.firelens.fluentd",
];

/// Every capability the container agent on a registered instance publishes, in a FIXED order:
/// the runtime API versions it serves, its own features, and the log driver and log router
/// capabilities ([`AGENT_LOG_CAPABILITIES`]).
///
/// The order is this list's own and never a request's, so two registrations of one machine
/// report the same attributes in the same order.
pub fn agent_capability_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = Vec::new();
    names.extend(AGENT_DOCKER_REMOTE_API_VERSIONS);
    names.extend(AGENT_FEATURE_CAPABILITIES);
    names.extend(AGENT_LIFECYCLE_CAPABILITIES);
    names.extend(AGENT_LOG_CAPABILITIES);
    names
}

/// Those capabilities as the `Attribute` list a registration reports them in: a capability is a
/// NAME the agent publishes and carries no value ("the value of the attribute" is what a
/// client's own attribute states), which is how `requiresAttributes` names one too.
pub fn agent_capability_attributes() -> Vec<Attribute> {
    let mut attributes: Vec<Attribute> = Vec::new();
    for name in agent_capability_names() {
        attributes.push(Attribute {
            name: name.to_string(),
            ..Attribute::default()
        });
    }
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{FirelensConfiguration, HealthCheck, LogConfiguration};

    /// RULE: the agent publishes every capability a revision of this service can REQUIRE of
    /// the instance it is placed on, so the attribute set a host registers and the requirement
    /// a revision reads back speak one vocabulary.
    ///
    /// The rows are revisions that differ along the feature the requirement is derived from —
    /// the network mode, a task role, a probe, a privileged container, the fault-injection
    /// endpoint, and every log driver and log router the modelled sets hold — and every
    /// attribute each of them requires has to be one the agent's set holds.
    #[test]
    fn the_agent_publishes_every_capability_a_revision_can_require() {
        /// A revision in `network_mode` whose single container is `container`, carrying the
        /// task-level members `task_role` and `fault_injection`.
        fn revision(
            network_mode: &str,
            container: ContainerDefinition,
            task_role: Option<&str>,
            fault_injection: bool,
        ) -> TaskDefinitionRecord {
            TaskDefinitionRecord {
                arn: "arn:aws:ecs:us-west-2:000000000000:task-definition/capabilities:1"
                    .to_string(),
                family: "capabilities".to_string(),
                revision: 1,
                status: TASK_DEFINITION_ACTIVE.to_string(),
                container_definitions: vec![container],
                network_mode: network_mode.to_string(),
                declared_network_mode: None,
                cpu: None,
                memory: None,
                volumes: Vec::new(),
                placement_constraints: Vec::new(),
                requires_compatibilities: Vec::new(),
                task_role_arn: task_role.map(str::to_string),
                execution_role_arn: Some("arn:aws:iam::000000000000:role/execution".to_string()),
                pid_mode: None,
                ipc_mode: None,
                proxy_configuration: None,
                ephemeral_storage: None,
                runtime_platform: None,
                enable_fault_injection: fault_injection.then_some(true),
                trusted_execution_configuration: None,
                tags: Vec::new(),
                registered_by: "arn:aws:iam::000000000000:user/emulator".to_string(),
                registered_at: reported_instant(::std::time::UNIX_EPOCH),
                deregistered_at: None,
                delete_requested_at: None,
            }
        }

        /// A container named `app` declaring nothing else.
        fn plain() -> ContainerDefinition {
            ContainerDefinition {
                name: Some("app".to_string()),
                ..ContainerDefinition::default()
            }
        }

        let probed = ContainerDefinition {
            health_check: Some(HealthCheck {
                command: vec!["CMD-SHELL".to_string(), "true".to_string()],
                ..HealthCheck::default()
            }),
            ..plain()
        };
        let privileged = ContainerDefinition {
            privileged: Some(true),
            ..plain()
        };
        let logging = |driver: &str| ContainerDefinition {
            log_configuration: Some(LogConfiguration {
                log_driver: driver.to_string(),
                ..LogConfiguration::default()
            }),
            ..plain()
        };
        let routed = |router: &str| ContainerDefinition {
            firelens_configuration: Some(FirelensConfiguration {
                r#type: router.to_string(),
                ..FirelensConfiguration::default()
            }),
            ..plain()
        };

        let mut rows: Vec<(String, TaskDefinitionRecord)> = vec![
            (
                "a task with its own interface".to_string(),
                revision(NETWORK_MODE_AWSVPC, plain(), None, false),
            ),
            (
                "a task sharing the host's network".to_string(),
                revision("host", plain(), None, false),
            ),
            (
                "a task role".to_string(),
                revision(
                    NETWORK_MODE_BRIDGE,
                    plain(),
                    Some("arn:aws:iam::000000000000:role/task"),
                    false,
                ),
            ),
            (
                "a probed container".to_string(),
                revision(NETWORK_MODE_BRIDGE, probed, None, false),
            ),
            (
                "a privileged container".to_string(),
                revision(NETWORK_MODE_BRIDGE, privileged, None, false),
            ),
            (
                "fault injection".to_string(),
                revision("host", plain(), None, true),
            ),
        ];
        // Every NAMED member of the two modelled sets, so a driver or router the catalog holds
        // that no row above cites is covered too.
        for driver in crate::ops::types::LOG_DRIVER_VALUES {
            rows.push((
                format!("the {driver} log driver"),
                revision(NETWORK_MODE_BRIDGE, logging(driver), None, false),
            ));
        }
        for router in crate::ops::types::FIRELENS_CONFIGURATION_TYPE_VALUES {
            rows.push((
                format!("the {router} log router"),
                revision(NETWORK_MODE_BRIDGE, routed(router), None, false),
            ));
        }

        let published = agent_capability_names();
        for (case, definition) in rows {
            let required = definition.requires_attributes().unwrap_or_default();
            assert!(
                !required.is_empty(),
                "case {case:?}: expected the revision to require a capability, got none"
            );
            for attribute in required {
                assert!(
                    published.contains(&attribute.name.as_str()),
                    "case {case:?}: the agent publishes no {:?}, it publishes {published:?}",
                    attribute.name
                );
            }
        }
    }

    /// RULE: the log driver and log router capabilities the agent publishes are exactly the
    /// NAMED members of the two modelled sets, each under its own family's prefix — so a value
    /// added to either set and missing from the published catalog is caught here.
    #[test]
    fn the_published_log_capabilities_are_the_modelled_sets_own_members() {
        let published = agent_capability_names();
        for driver in crate::ops::types::LOG_DRIVER_VALUES {
            let wanted = format!("{ATTRIBUTE_LOGGING_DRIVER_PREFIX}{driver}");
            assert!(
                published.contains(&wanted.as_str()),
                "case {driver:?}: expected the agent to publish {wanted:?}, got {published:?}"
            );
        }
        for router in crate::ops::types::FIRELENS_CONFIGURATION_TYPE_VALUES {
            let wanted = format!("{ATTRIBUTE_FIRELENS_PREFIX}{router}");
            assert!(
                published.contains(&wanted.as_str()),
                "case {router:?}: expected the agent to publish {wanted:?}, got {published:?}"
            );
        }
        let log_capabilities = published
            .iter()
            .filter(|name| {
                name.starts_with(ATTRIBUTE_LOGGING_DRIVER_PREFIX)
                    || name.starts_with(ATTRIBUTE_FIRELENS_PREFIX)
            })
            .count();
        assert_eq!(
            log_capabilities,
            crate::ops::types::LOG_DRIVER_VALUES.len()
                + crate::ops::types::FIRELENS_CONFIGURATION_TYPE_VALUES.len(),
            "case the published catalog: expected one entry per member of the two sets, got \
             {published:?}"
        );
    }

    /// RULE: a capability is a NAME the agent publishes, reported once each.
    #[test]
    fn every_published_capability_is_one_valueless_name() {
        let attributes = agent_capability_attributes();
        let mut seen: Vec<&str> = Vec::new();
        for attribute in &attributes {
            assert_eq!(
                attribute.value, None,
                "case {:?}: a published capability carries no value, got {:?}",
                attribute.name, attribute.value
            );
            assert!(
                !seen.contains(&attribute.name.as_str()),
                "case {:?}: expected one entry per capability, got it twice",
                attribute.name
            );
            seen.push(&attribute.name);
        }
        assert!(
            seen.contains(&ATTRIBUTE_TASK_ENI),
            "case the task-networking capability: expected it among {seen:?}"
        );
    }
}
