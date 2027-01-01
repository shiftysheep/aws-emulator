// SPDX-License-Identifier: CC0-1.0

//! The members a TASK DEFINITION is registered with whose value is a closed set, and the
//! sentence Amazon ECS refuses a value outside one with.
//!
//! RECORDED behaviour of `RegisterTaskDefinition`: a member of the registration carrying a value
//! its own set does not publish is answered as the CLIENT ERROR it is — the registration as a
//! whole names something Amazon ECS runs no task from — in a sentence about that member rather
//! than in the model's generic clause about a member's value set
//! ([`super::enum_value_message`]). Each member publishes its own sentence, and what a sentence
//! takes from the request is stated on its row below.
//!
//! The members of the registration whose own sentence is owned by the module that owns the member
//! — an Amazon EFS volume configuration's ([`super::efs_volume_enum_value_message`]), the proxy
//! kind ([`super::proxy_type_value_message`]) and the isolation a task is run under
//! ([`super::isolation_mode_value_message`]) — are not among the rows here.
//!
//! A member is matched by its own name TOGETHER WITH the value set the walk reported for it
//! ([`super::publishes_exactly`]), so a member another resource of this API spells the same way —
//! a daemon task definition's namespace modes, which publish their own pair of values
//! ([`super::daemon_namespace_mode_value_message`]) — is never answered in one of these sentences.

use super::*;

/// How Amazon ECS words the refusal of one of these members.
enum Wording {
    /// One fixed sentence naming the SUBJECT the member is about, and the values it does take
    /// where the recorded sentence states them ([`invalid_parameter_message`]).
    InvalidParameterFor(&'static str, &'static [&'static str]),
    /// The member as the API spells it with the values it does support, stated in the order the
    /// row gives them ([`supported_values_message`]) and nothing of the request.
    SupportedValues(&'static [&'static str]),
    /// The member under the name the sentence gives it, with the value the request carried quoted
    /// back and nothing else ([`not_supported_message`]).
    NotSupported(&'static str),
    /// The value the request carried, the member as the API spells it and the values it does take,
    /// stated in the order the row gives them ([`not_a_valid_value_message`]).
    NotAValidValue(&'static [&'static str]),
    /// The clause the member's own rule opens with and the values it does take, stated in the
    /// order the row gives them ([`must_be_one_of_message`]) and nothing of the request.
    MustBeOneOf(&'static str, &'static [&'static str]),
    /// The member under the name the sentence gives it with the value the request carried quoted
    /// back, and nothing else ([`unsupported_opening`]).
    Unsupported(&'static str),
}

/// One member of a task-definition registration whose value is a closed set: the name the
/// validation path ends with, the values the MODEL publishes for it — which is what tells this
/// member from one another shape of this API spells the same way — and how the refusal is worded.
struct RegistrationValueSet {
    /// The member as the API spells it, which is the last segment of the validation path the
    /// walk reported.
    member: &'static str,
    /// The values the member's own enum publishes, in any order: the set the walk reports for
    /// the member is compared with this one, so a member of another shape carrying the same
    /// name but a different set is not this row.
    published: &'static [&'static str],
    /// The sentence this member's refusal carries.
    wording: Wording,
}

/// The members of a task-definition registration this service words a closed-set refusal of.
///
/// `RegisterTaskDefinition$requiresCompatibilities` is "the task launch type that Amazon ECS
/// validates the task definition against" (`smithy_query(query="shape",
/// shape="com.amazonaws.ecs#Compatibility")`), and is refused in ONE fixed sentence about the
/// COMPATIBILITIES the registration is validated against — the subject Amazon ECS states that
/// member's condition under, rather than the member's own spelling.
///
/// `DockerVolumeConfiguration$scope` is "the scope for the Docker volume that determines its
/// lifecycle. Docker volumes that are scoped to a `task` are automatically provisioned when the
/// task starts and destroyed when the task stops. Docker volumes that are scoped as `shared`
/// persist after the task stops" (`smithy_query(query="shape", shape="com.amazonaws.ecs#Scope")`),
/// and is refused naming the member and the two lifecycles it serves, in the order the member's
/// own doc introduces them — which is the order the recorded sentence states them in.
///
/// `TaskDefinitionPlacementConstraint$type` is "the type of constraint. The `MemberOf` constraint
/// restricts selection to be from a group of valid candidates"
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#TaskDefinitionPlacementConstraintType")`
/// publishes that one type, where a PLACEMENT's own constraint type publishes `distinctInstance`
/// as well), and is refused naming the member UNDER THE SHAPE it came in on — a constraint's
/// `type` — with the value quoted back.
///
/// `RegisterTaskDefinition$pidMode` is the process namespace "to use for the containers in the
/// task" (`smithy_query(query="shape", shape="com.amazonaws.ecs#PidMode")`: `host`, `task`), and is
/// refused in the sentence a NAMESPACE MODE of this API carries — the value, the member and the
/// modes it takes — the same shape of sentence a daemon task definition's own namespace modes
/// carry ([`super::daemon_namespace_mode_value_message`]), which name the kind of definition the
/// rule is about as well.
///
/// `RegisterTaskDefinition$ipcMode` is the IPC namespace "to use for the containers in the task"
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#IpcMode")`: `host`, `task`, `none`), and
/// is refused in that same namespace-mode sentence over its own three modes.
///
/// `RegisterTaskDefinition$networkMode` is "the Docker networking mode to use for the containers
/// in the task" (`smithy_query(query="shape", shape="com.amazonaws.ecs#NetworkMode")`: `bridge`,
/// `host`, `awsvpc`, `none`), and is refused in the sentence about the NETWORK MODE the
/// registration asked for, with the modes it does take.
///
/// `PortMapping$appProtocol` is "the application protocol that's used for the port mapping. This
/// parameter only applies to Service Connect" — a feature of the network mode that allocates the
/// task its own interface — (`smithy_query(query="shape",
/// shape="com.amazonaws.ecs#ApplicationProtocol")`: `http`, `http2`, `grpc`), and is refused in the
/// sentence that states that rule: the mode the member applies under, and the protocols it takes.
///
/// `ResourceRequirement$type` is "the type of resource to assign to a container"
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#ResourceType")`: `GPU`,
/// `InferenceAccelerator`, `NeuronDevice`), and is refused naming the member as the sentence calls
/// it — a RESOURCE TYPE — with the value quoted back and no value set stated, where the PROXY
/// configuration's own `type`, which the same opening names, goes on to state the kinds it serves
/// ([`super::proxy_type_value_message`]).
const REGISTRATION_VALUE_SETS: [RegistrationValueSet; 8] = [
    RegistrationValueSet {
        member: "requiresCompatibilities",
        published: crate::ops::types::COMPATIBILITY_VALUES,
        wording: Wording::InvalidParameterFor("Compatibilities", &[]),
    },
    RegistrationValueSet {
        member: SCOPE_MEMBER,
        published: crate::ops::types::SCOPE_VALUES,
        wording: Wording::SupportedValues(&STATED_VOLUME_SCOPES),
    },
    RegistrationValueSet {
        member: "type",
        published: crate::ops::types::TASK_DEFINITION_PLACEMENT_CONSTRAINT_TYPE_VALUES,
        wording: Wording::NotSupported("constraint.type"),
    },
    RegistrationValueSet {
        member: "pidMode",
        published: crate::ops::types::PID_MODE_VALUES,
        wording: Wording::NotAValidValue(&STATED_PID_MODES),
    },
    RegistrationValueSet {
        member: "ipcMode",
        published: crate::ops::types::IPC_MODE_VALUES,
        wording: Wording::NotAValidValue(&STATED_IPC_MODES),
    },
    RegistrationValueSet {
        member: "networkMode",
        published: crate::ops::types::NETWORK_MODE_VALUES,
        wording: Wording::InvalidParameterFor("NetworkMode", &STATED_NETWORK_MODES),
    },
    RegistrationValueSet {
        member: "appProtocol",
        published: crate::ops::types::APPLICATION_PROTOCOL_VALUES,
        wording: Wording::MustBeOneOf(
            "When networkMode=awsvpc, the application protocol",
            &STATED_APPLICATION_PROTOCOLS,
        ),
    },
    RegistrationValueSet {
        member: "type",
        published: crate::ops::types::RESOURCE_TYPE_VALUES,
        wording: Wording::Unsupported("resource type"),
    },
];

/// The application protocols a port mapping may name, as the refusal of a value outside them LISTS
/// them — the order the model declares them in, which is not the sorted order the generated value
/// set (`crate::ops::types::APPLICATION_PROTOCOL_VALUES`) holds. The test below holds these to be
/// exactly that set.
const STATED_APPLICATION_PROTOCOLS: [&str; 3] = ["http", "http2", "grpc"];

/// The Docker networking modes a task's containers run under, as the refusal of a value outside
/// them LISTS them — RECORDED order, which is neither the order the model declares them in nor the
/// sorted order the generated value set (`crate::ops::types::NETWORK_MODE_VALUES`) holds. The test
/// below holds these to be exactly that set.
const STATED_NETWORK_MODES: [&str; 4] = ["bridge", "host", "none", "awsvpc"];

/// The process namespaces a task's containers may share, as the refusal of a value outside them
/// LISTS them — RECORDED order, which is not the order the model declares the two in (the
/// generated value set `crate::ops::types::PID_MODE_VALUES` holds them sorted). The test below
/// holds these to be exactly that set, so the two cannot come to disagree about what the member
/// takes.
const STATED_PID_MODES: [&str; 2] = ["task", "host"];

/// The IPC namespaces a task's containers may share, as the refusal of a value outside them LISTS
/// them — RECORDED order, the namespace confined to the task first, as the process namespace's own
/// sentence states its two. The test below holds these to be exactly the member's published set.
const STATED_IPC_MODES: [&str; 3] = ["task", "host", "none"];

/// The member a Docker volume's lifecycle is declared through, as the sentence below spells it.
const SCOPE_MEMBER: &str = "scope";

/// The lifecycles that member serves, in the order its own doc introduces them — `task` before
/// `shared` — which is the order the recorded sentence states them in. The generated value set
/// (`crate::ops::types::SCOPE_VALUES`) holds the same two sorted, which is not that order, and the
/// test below holds these to be exactly that set so the two cannot come to disagree.
const STATED_VOLUME_SCOPES: [&str; 2] = ["task", "shared"];

/// `ClientException$message` for a member of a task-definition registration carrying a value its
/// own set does not publish, or `None` when `member_path` names no such member.
pub fn task_definition_enum_value_message(
    member_path: &str,
    value: &str,
    accepted: &[String],
) -> Option<String> {
    let member = member_named(member_path);
    REGISTRATION_VALUE_SETS
        .into_iter()
        .find(|row| row.member == member && publishes_exactly(row.published, accepted))
        .map(|row| match row.wording {
            Wording::InvalidParameterFor(subject, stated) => {
                invalid_parameter_message(subject, stated)
            }
            Wording::SupportedValues(stated) => supported_values_message(member, stated),
            Wording::NotSupported(named) => not_supported_message(named, value),
            Wording::NotAValidValue(stated) => not_a_valid_value_message(member, value, stated),
            Wording::MustBeOneOf(opening, stated) => must_be_one_of_message(opening, stated),
            Wording::Unsupported(named) => unsupported_opening(named, value),
        })
}

/// The clause this API closes such a refusal with: the guidance a caller is pointed at for the
/// condition, which names no value of the request at all.
///
/// RECORDED text, stated once here so every member refused this way closes alike.
const TROUBLESHOOTING_GUIDANCE: &str = "If the problem persists, see \u{2018}Amazon ECS \
                                        Troubleshooting\u{2019} in the Amazon Elastic Container \
                                        Service Developer Guide.";

/// The sentence a member whose value Amazon ECS states in its OWN words carries: the member in
/// those words, the value the request carried, and the guidance this API points a caller at for
/// the condition ([`TROUBLESHOOTING_GUIDANCE`]). Those two are the variable parts; everything
/// else is fixed text, and no value set is stated.
///
/// The sentence a container's image resolution earns
/// ([`container_version_consistency_violation`]).
fn unsupported_member_value_message(member: &str, value: &str) -> String {
    format!(
        "{} Check that you have specified a supported {member}. {TROUBLESHOOTING_GUIDANCE}",
        unsupported_opening(member, value)
    )
}

/// How a refusal of this family OPENS: the member under the name the sentence gives it and the
/// value the request carried, quoted back so the caller can see which of its values was refused.
/// The whole sentence for a member refused by [`Wording::Unsupported`], and the opening of the
/// one above.
fn unsupported_opening(named: &str, value: &str) -> String {
    format!("An unsupported {named} '{value}' was specified.")
}

/// The member a container declares whether Amazon ECS resolves its image tag through, as the
/// refusal below names it: `ContainerDefinition$versionConsistency` "specifies whether Amazon ECS
/// will resolve the container image tag provided in the container definition to an image digest"
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#VersionConsistency")`: `enabled`,
/// `disabled`).
const VERSION_CONSISTENCY_MEMBER: &str = "versionConsistency";

/// The published spelling `declared` names for that member, read the way this store reads every
/// enum value it resolves ([`published_spelling`]), or `None` when it names neither resolution.
///
/// RECORDED behaviour of `RegisterTaskDefinition`: a registration naming one of the two in another
/// case is SERVED, so the member names the resolution whichever case it is spelled in.
fn published_version_consistency(declared: &str) -> Option<&'static str> {
    published_spelling(declared, crate::ops::types::VERSION_CONSISTENCY_VALUES)
}

/// The value that member is STORED with: the published spelling the registration's value names
/// ([`published_version_consistency`]), so every later read of the revision reports one spelling
/// however the registration spelled it. A container that declared none stores none.
///
/// A value naming neither resolution is left as it was declared: such a registration is refused
/// before it is stored ([`container_version_consistency_violation`]).
pub fn stored_version_consistency(declared: Option<&str>) -> Option<String> {
    let declared = declared?;
    Some(
        published_version_consistency(declared)
            .map_or_else(|| declared.to_string(), str::to_string),
    )
}

/// The refusal a registration earns for a container whose `versionConsistency` names neither
/// resolution the member publishes, or `None` when every container of the list names one.
///
/// The containers are walked in the order the request lists them, so the refusal a list earns
/// never depends on anything but its values, and the sentence is the one this API states such a
/// value in ([`unsupported_member_value_message`]). The member is read where the registration
/// reads it rather than at the dispatch boundary, because the value names the resolution in any
/// case ([`published_version_consistency`]).
pub fn container_version_consistency_violation(
    containers: &[ContainerDefinition],
) -> Option<String> {
    containers.iter().find_map(|container| {
        let declared = container.version_consistency.as_deref()?;
        published_version_consistency(declared).is_none().then(|| {
            unsupported_member_value_message(&member_words(VERSION_CONSISTENCY_MEMBER), declared)
        })
    })
}

/// The sentence a member refused by [`Wording::InvalidParameterFor`] carries: the subject the
/// member is about and, where the recorded sentence states them, the values it does take — between
/// brackets and comma-separated with no spaces. Nothing of the request is stated.
fn invalid_parameter_message(subject: &str, stated: &[&str]) -> String {
    let opening = format!("Invalid parameter for {subject}");
    if stated.is_empty() {
        return opening;
    }
    format!("{opening}. Must be one of [{}]", stated.join(","))
}

/// The sentence a member refused by [`Wording::SupportedValues`] carries: the member as the API
/// spells it and the values it does support, each quoted and joined by `and` before the last —
/// and nothing of the request at all.
fn supported_values_message(member: &str, stated: &[&str]) -> String {
    let quoted: Vec<String> = stated.iter().map(|value| format!("'{value}'")).collect();
    let listed = match quoted.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [leading @ .., last] => format!("{} and {last}", leading.join(", ")),
    };
    format!("Supported values for '{member}' are {listed}.")
}

/// The sentence a member refused by [`Wording::NotSupported`] carries: the member under the name
/// the sentence gives it and the value the request carried, which is its one variable part.
fn not_supported_message(named: &str, value: &str) -> String {
    format!("{named} '{value}' is not supported.")
}

/// The sentence a member refused by [`Wording::NotAValidValue`] carries: the value the request
/// carried, the member as the API spells it and the values it does take, between brackets and
/// comma-separated with no spaces — the form this API states a NAMESPACE MODE's own set in, with
/// no trailing period.
fn not_a_valid_value_message(member: &str, value: &str, stated: &[&str]) -> String {
    format!(
        "{value} is not a valid value for {member}. The value must be one of [{}]",
        stated.join(",")
    )
}

/// The sentence a member refused by [`Wording::MustBeOneOf`] carries: the clause the member's own
/// rule opens with and the values it does take, between brackets and comma-separated WITH a space
/// after each comma — the form this sentence lists them in — and nothing of the request.
fn must_be_one_of_message(opening: &str, stated: &[&str]) -> String {
    format!("{opening} must be one of [{}]", stated.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value set the walk reports for a member, as a refusal is handed it.
    fn reported(published: &[&str]) -> Vec<String> {
        published.iter().map(|value| (*value).to_string()).collect()
    }

    /// One row of the table below: the case, the validation path the walk reported, the value set
    /// it reported for the member, the value the request carried, and the sentence it earns.
    type ValueSetRow<'a> = (&'a str, &'a str, &'a [String], &'a str, Option<&'a str>);

    /// RULE: the sentence is stated about the member the path names, whichever container or
    /// position of the registration it came in on — and a member outside the rows above earns
    /// none of it.
    #[test]
    fn a_registrations_own_value_set_is_stated_about_the_member() {
        let version_consistency = reported(crate::ops::types::VERSION_CONSISTENCY_VALUES);
        let compatibilities = reported(crate::ops::types::COMPATIBILITY_VALUES);
        let scopes = reported(crate::ops::types::SCOPE_VALUES);
        let constraint_types =
            reported(crate::ops::types::TASK_DEFINITION_PLACEMENT_CONSTRAINT_TYPE_VALUES);
        let pid_modes = reported(crate::ops::types::PID_MODE_VALUES);
        let ipc_modes = reported(crate::ops::types::IPC_MODE_VALUES);
        let network_modes = reported(crate::ops::types::NETWORK_MODE_VALUES);
        let application_protocols = reported(crate::ops::types::APPLICATION_PROTOCOL_VALUES);
        let resource_types = reported(crate::ops::types::RESOURCE_TYPE_VALUES);
        let firelens_types = reported(crate::ops::types::FIRELENS_CONFIGURATION_TYPE_VALUES);
        // (case, the validation path, the value set the walk reported, the value it carried,
        //  the sentence it earns)
        let rows: &[ValueSetRow<'_>] = &[
            (
                "a compatibility the task definition cannot be validated against",
                "requiresCompatibilities.0.member",
                &compatibilities,
                "SERVERLESS",
                Some("Invalid parameter for Compatibilities"),
            ),
            (
                "a later entry of the same list",
                "requiresCompatibilities.2.member",
                &compatibilities,
                "fargate",
                Some("Invalid parameter for Compatibilities"),
            ),
            (
                "the lifecycle of a Docker volume",
                "volumes.0.member.dockerVolumeConfiguration.scope",
                &scopes,
                "global",
                Some("Supported values for 'scope' are 'task' and 'shared'."),
            ),
            (
                "the same member on a later volume of the list",
                "volumes.4.member.dockerVolumeConfiguration.scope",
                &scopes,
                "Task",
                Some("Supported values for 'scope' are 'task' and 'shared'."),
            ),
            (
                "a placement constraint of a kind a task definition cannot state",
                "placementConstraints.0.member.type",
                &constraint_types,
                "distinctInstance",
                Some("constraint.type 'distinctInstance' is not supported."),
            ),
            (
                "the process namespace a task's containers share",
                "pidMode",
                &pid_modes,
                "container",
                Some("container is not a valid value for pidMode. The value must be one of \
                      [task,host]"),
            ),
            (
                "the IPC namespace a task's containers share, spelled in another case",
                "ipcMode",
                &ipc_modes,
                "Task",
                Some("Task is not a valid value for ipcMode. The value must be one of \
                      [task,host,none]"),
            ),
            (
                "the Docker networking mode a task runs under",
                "networkMode",
                &network_modes,
                "AWSVPC",
                Some("Invalid parameter for NetworkMode. Must be one of [bridge,host,none,awsvpc]"),
            ),
            (
                "the application protocol of a container's port mapping",
                "containerDefinitions.0.member.portMappings.0.member.appProtocol",
                &application_protocols,
                "HTTP",
                Some(
                    "When networkMode=awsvpc, the application protocol must be one of [http, \
                     http2, grpc]",
                ),
            ),
            (
                "the kind of resource a container reserves",
                "containerDefinitions.0.member.resourceRequirements.0.member.type",
                &resource_types,
                "gpu",
                Some("An unsupported resource type 'gpu' was specified."),
            ),
            (
                "a member this service words no sentence of its own for",
                "containerDefinitions.0.member.versionConsistency",
                &version_consistency,
                "strict",
                None,
            ),
            (
                "a member of another shape entirely",
                "containerDefinitions.0.member.firelensConfiguration.type",
                &firelens_types,
                "fluentbit",
                None,
            ),
        ];
        for (case, path, accepted, value, expected) in rows {
            let actual = task_definition_enum_value_message(path, value, accepted);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a member another shape of this API spells the same way but publishes another set for
    /// is not answered in these sentences — the set the walk reported is part of what names the
    /// row.
    #[test]
    fn a_member_publishing_another_set_earns_none_of_the_sentence() {
        let other_set = reported(&["ENABLED", "DISABLED"]);
        for path in [
            "requiresCompatibilities.0.member",
            "volumes.0.member.dockerVolumeConfiguration.scope",
        ] {
            let actual = task_definition_enum_value_message(path, "strict", &other_set);
            assert_eq!(
                actual, None,
                "case {path:?}: expected another value set under the same member name to earn \
                 none of the sentence, got {actual:?}"
            );
        }
    }

    /// RULE: a container's `versionConsistency` names the image resolution it asks for in ANY
    /// case, so every spelling of a published value is served; a value naming neither resolution
    /// is refused in the sentence this API states such a value in, naming the member and quoting
    /// the value — whichever container of the list carried it.
    #[test]
    fn a_containers_version_consistency_is_read_in_any_case() {
        /// One container declaring `version_consistency`, whatever it spells.
        fn declaring(name: &str, version_consistency: Option<&str>) -> ContainerDefinition {
            ContainerDefinition {
                name: Some(name.to_string()),
                version_consistency: version_consistency.map(str::to_string),
                ..ContainerDefinition::default()
            }
        }

        // (case, the value the container declared, the spelling the revision stores, refused)
        let rows: &[(&str, Option<&str>, Option<&str>, bool)] = &[
            ("no value at all", None, None, false),
            ("the published spelling", Some("enabled"), Some("enabled"), false),
            ("the other published spelling", Some("disabled"), Some("disabled"), false),
            ("a published value upper-cased", Some("DISABLED"), Some("disabled"), false),
            ("a published value in mixed case", Some("Enabled"), Some("enabled"), false),
            ("a published value padded with spaces", Some(" enabled "), Some("enabled"), false),
            ("a value naming neither resolution", Some("strict"), Some("strict"), true),
            ("a truncation of a published value", Some("enable"), Some("enable"), true),
            ("a value that spells nothing", Some(""), Some(""), true),
        ];
        for (case, declared, stored, refused) in rows {
            let containers = [declaring("web", *declared)];
            let answer = container_version_consistency_violation(&containers);
            let expected = refused.then(|| {
                unsupported_member_value_message(
                    "version consistency",
                    declared.unwrap_or_default(),
                )
            });
            assert_eq!(
                answer, expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
            let resolved = stored_version_consistency(*declared);
            assert_eq!(
                resolved.as_deref(),
                *stored,
                "case {case:?}: expected the revision to store {stored:?}, got {resolved:?}"
            );
        }

        // The whole list is read, so a container behind one that named a resolution is judged too.
        let later = [declaring("web", Some("ENABLED")), declaring("sidecar", Some("strict"))];
        let answer = container_version_consistency_violation(&later);
        assert_eq!(
            answer,
            Some(unsupported_member_value_message(
                "version consistency",
                "strict"
            )),
            "case \"a later container of the list\": expected the refusal to name the value it \
             carried, got {answer:?}"
        );
    }

    /// RULE: the lifecycles the Docker volume sentence states are exactly the set the member
    /// publishes, so a lifecycle added to the model is not left out of the sentence.
    #[test]
    fn the_stated_volume_scopes_are_the_members_published_set() {
        assert!(
            publishes_exactly(
                &STATED_VOLUME_SCOPES,
                &reported(crate::ops::types::SCOPE_VALUES)
            ),
            "case \"the scopes the sentence states\": expected {:?} to be exactly {:?}",
            STATED_VOLUME_SCOPES,
            crate::ops::types::SCOPE_VALUES
        );
        assert!(
            publishes_exactly(
                &STATED_PID_MODES,
                &reported(crate::ops::types::PID_MODE_VALUES)
            ),
            "case \"the process namespaces the sentence states\": expected {:?} to be exactly \
             {:?}",
            STATED_PID_MODES,
            crate::ops::types::PID_MODE_VALUES
        );
        assert!(
            publishes_exactly(
                &STATED_IPC_MODES,
                &reported(crate::ops::types::IPC_MODE_VALUES)
            ),
            "case \"the IPC namespaces the sentence states\": expected {:?} to be exactly {:?}",
            STATED_IPC_MODES,
            crate::ops::types::IPC_MODE_VALUES
        );
        assert!(
            publishes_exactly(
                &STATED_NETWORK_MODES,
                &reported(crate::ops::types::NETWORK_MODE_VALUES)
            ),
            "case \"the networking modes the sentence states\": expected {:?} to be exactly {:?}",
            STATED_NETWORK_MODES,
            crate::ops::types::NETWORK_MODE_VALUES
        );
        assert!(
            publishes_exactly(
                &STATED_APPLICATION_PROTOCOLS,
                &reported(crate::ops::types::APPLICATION_PROTOCOL_VALUES)
            ),
            "case \"the application protocols the sentence states\": expected {:?} to be exactly \
             {:?}",
            STATED_APPLICATION_PROTOCOLS,
            crate::ops::types::APPLICATION_PROTOCOL_VALUES
        );
    }
}
