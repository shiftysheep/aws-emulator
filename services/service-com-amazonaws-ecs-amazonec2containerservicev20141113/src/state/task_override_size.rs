// SPDX-License-Identifier: CC0-1.0

//! How much the overrides a PLACEMENT hands its containers may weigh.
//!
//! `RunTask$overrides` and `StartTask$overrides` publish the same bound on them: "A total of
//! 8192 characters are allowed for overrides. This limit includes the JSON formatting
//! characters of the override structure." Three things follow, and all three are RECORDED
//! behaviour of the placements:
//!
//! * what is weighed is the JSON the overrides travel as — the member names, the braces, the
//!   brackets, the quotes and the commas counted beside the values, which is exactly what that
//!   sentence says the limit includes, and not the characters of the values alone;
//! * the structure weighed is the one the refusal NAMES ([`CONTAINER_OVERRIDES_SUBJECT`]): the
//!   overrides ONE container receives. What a container receives is the `containerOverrides`
//!   entry addressed to it, less the `name` that says which container that is —
//!   `ContainerOverride$name` identifies the recipient rather than overriding anything of the
//!   revision, and the list's own brackets and commas belong to the request's framing rather
//!   than to any one override;
//! * and it is "a TOTAL", so what one placement may spend is shared across the containers it
//!   overrides ([`container_overrides_length`]) rather than granted to each of them.
//!
//! The bound is a property of the REQUEST alone: nothing of the account's state is needed to
//! measure it, so both placements weigh it with the other bounds their own members publish,
//! before any reference the request carries is resolved. A caller probing this limit is told
//! which limit it crossed rather than told something about the infrastructure it named.

use serde_json::{Map, Value};

use crate::ops::types::{ContainerOverride, ResourceRequirement, SharingStrategy, TaskOverride};

/// How many characters the overrides of one placement may take in total, counted over the JSON
/// they travel as: the bound both placements publish for that member ("A total of 8192
/// characters are allowed for overrides").
pub const MAX_CONTAINER_OVERRIDES_LENGTH: usize = 8_192;

/// What a refusal of that bound names them: the overrides of the containers a placement runs,
/// as Amazon ECS writes it in this sentence.
pub const CONTAINER_OVERRIDES_SUBJECT: &str = "Container Overrides";

/// `InvalidParameterException$message` for overrides longer than the bound their own member
/// publishes: the subject the refusal names them by and the bound they crossed, with no
/// trailing period and nothing of the request's own values — a caller measures its own payload
/// against the limit the sentence states.
pub fn container_overrides_length_message(subject: &str, max: usize) -> String {
    format!("{subject} length must be at most {max}")
}

/// The refusal a placement's `overrides` earn when they are longer than
/// [`MAX_CONTAINER_OVERRIDES_LENGTH`], or `None` for overrides at the bound or shorter (and
/// for a placement carrying none).
pub fn container_overrides_length_violation(overrides: Option<&TaskOverride>) -> Option<String> {
    let overrides = overrides?;
    (container_overrides_length(overrides) > MAX_CONTAINER_OVERRIDES_LENGTH).then(|| {
        container_overrides_length_message(
            CONTAINER_OVERRIDES_SUBJECT,
            MAX_CONTAINER_OVERRIDES_LENGTH,
        )
    })
}

/// How many characters the overrides a placement hands its containers take as JSON, over all
/// the containers it overrides.
///
/// Counted over the members the request really carried: a member it left out travels as
/// nothing at all, so it adds nothing to the count, exactly as it adds nothing to the document
/// the caller sent. A placement that overrides no container at all carries none of this
/// structure, so there is nothing of it to weigh.
pub fn container_overrides_length(overrides: &TaskOverride) -> usize {
    overrides
        .container_overrides
        .iter()
        .flatten()
        .map(|entry| {
            container_override_document(entry)
                .to_string()
                .chars()
                .count()
        })
        .sum()
}

/// What one container is overridden with, as the document those overrides travel as: the
/// entry's members other than the `name` that says which container receives them, each spelled
/// the way the model spells it on the wire.
fn container_override_document(entry: &ContainerOverride) -> Value {
    let mut document = Map::new();
    if let Some(command) = entry.command.as_deref() {
        let words = command
            .iter()
            .map(|word| Value::from(word.as_str()))
            .collect();
        document.insert("command".to_string(), Value::Array(words));
    }
    if let Some(environment) = entry.environment.as_deref() {
        let pairs = environment
            .iter()
            .map(|pair| {
                let mut pair_document = Map::new();
                insert_text(&mut pair_document, "name", pair.name.as_deref());
                insert_text(&mut pair_document, "value", pair.value.as_deref());
                Value::Object(pair_document)
            })
            .collect();
        document.insert("environment".to_string(), Value::Array(pairs));
    }
    if let Some(files) = entry.environment_files.as_deref() {
        let files = files
            .iter()
            .map(|file| {
                let mut file_document = Map::new();
                insert_text(&mut file_document, "value", Some(file.value.as_str()));
                insert_text(&mut file_document, "type", Some(file.r#type.as_str()));
                Value::Object(file_document)
            })
            .collect();
        document.insert("environmentFiles".to_string(), Value::Array(files));
    }
    insert_number(&mut document, "cpu", entry.cpu);
    insert_number(&mut document, "memory", entry.memory);
    insert_number(&mut document, "memoryReservation", entry.memory_reservation);
    if let Some(requirements) = entry.resource_requirements.as_deref() {
        let requirements = requirements
            .iter()
            .map(resource_requirement_document)
            .collect();
        document.insert(
            "resourceRequirements".to_string(),
            Value::Array(requirements),
        );
    }
    Value::Object(document)
}

/// One `resourceRequirements` entry of such an override as the document it travels as.
fn resource_requirement_document(requirement: &ResourceRequirement) -> Value {
    let mut document = Map::new();
    insert_text(&mut document, "value", requirement.value.as_deref());
    insert_text(&mut document, "type", Some(requirement.r#type.as_str()));
    if let Some(SharingStrategy::nvidiaMps(allocation)) = requirement.sharing_strategy.as_ref() {
        let mut allocation_document = Map::new();
        allocation_document.insert("memory".to_string(), Value::from(allocation.memory));
        insert_number(
            &mut allocation_document,
            "maxComputePercent",
            allocation.max_compute_percent,
        );
        let mut strategy_document = Map::new();
        strategy_document.insert("nvidiaMps".to_string(), Value::Object(allocation_document));
        document.insert(
            "sharingStrategy".to_string(),
            Value::Object(strategy_document),
        );
    }
    Value::Object(document)
}

/// Put `member` in `document` when the request carried a value for it, and leave the member
/// out entirely when it did not.
fn insert_text(document: &mut Map<String, Value>, member: &str, value: Option<&str>) {
    if let Some(value) = value {
        document.insert(member.to_string(), Value::from(value));
    }
}

/// The same for a member whose value is a number.
fn insert_number(document: &mut Map<String, Value>, member: &str, value: Option<i32>) {
    if let Some(value) = value {
        document.insert(member.to_string(), Value::from(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::KeyValuePair;

    /// One container override: the container `name` receives an environment variable whose
    /// value is `value_length` characters long.
    fn container_override(name: &str, value_length: usize) -> ContainerOverride {
        ContainerOverride {
            name: Some(name.to_string()),
            environment: Some(vec![KeyValuePair {
                name: Some("PAYLOAD".to_string()),
                value: Some("v".repeat(value_length)),
            }]),
            ..ContainerOverride::default()
        }
    }

    /// The overrides of a placement that overrides each of `entries`.
    fn overrides_of(entries: Vec<ContainerOverride>) -> TaskOverride {
        TaskOverride {
            container_overrides: Some(entries),
            ..TaskOverride::default()
        }
    }

    #[test]
    fn the_length_counts_the_json_the_overrides_travel_as() {
        // The document of the override above, written out: the members, the punctuation and
        // the one value, which is what the member's own sentence says the limit counts. The
        // container's own name is not part of it: it says WHICH container is overridden.
        let overrides = overrides_of(vec![container_override("app", 3)]);
        let expected = r#"{"environment":[{"name":"PAYLOAD","value":"vvv"}]}"#
            .chars()
            .count();
        let measured = container_overrides_length(&overrides);
        assert_eq!(
            measured, expected,
            "case \"one environment entry\": expected the JSON's own length, got {measured}"
        );
    }

    #[test]
    fn a_placement_at_the_bound_is_accepted_and_one_past_it_is_refused() {
        // The value is sized so the overrides land exactly on the bound, which is what the
        // member publishes a limit on.
        let framing = container_overrides_length(&overrides_of(vec![container_override("app", 0)]));
        let at_bound = overrides_of(vec![container_override(
            "app",
            MAX_CONTAINER_OVERRIDES_LENGTH - framing,
        )]);
        assert_eq!(
            container_overrides_length(&at_bound),
            MAX_CONTAINER_OVERRIDES_LENGTH,
            "the fixture must land on the bound itself"
        );
        assert_eq!(
            container_overrides_length_violation(Some(&at_bound)),
            None,
            "case \"at the bound\": overrides of exactly the published length are accepted"
        );

        let past_bound = overrides_of(vec![container_override(
            "app",
            MAX_CONTAINER_OVERRIDES_LENGTH - framing + 1,
        )]);
        assert_eq!(
            container_overrides_length_violation(Some(&past_bound)).as_deref(),
            Some("Container Overrides length must be at most 8192"),
            "case \"one character past the bound\": expected the published bound's sentence"
        );

        assert_eq!(
            container_overrides_length_violation(None),
            None,
            "case \"no overrides at all\": a placement carrying none crosses nothing"
        );

        // A LONGER container name does not change what the overrides weigh: the name says
        // which container receives them, and overrides nothing of the revision itself.
        let renamed = overrides_of(vec![container_override(
            &"c".repeat(64),
            MAX_CONTAINER_OVERRIDES_LENGTH - framing,
        )]);
        assert_eq!(
            container_overrides_length_violation(Some(&renamed)),
            None,
            "case \"the same overrides for a longer container name\": the name weighs nothing"
        );

        // The bound is a TOTAL: two containers each inside it, together past it, cross it.
        let halves = overrides_of(vec![
            container_override("app", MAX_CONTAINER_OVERRIDES_LENGTH / 2),
            container_override("sidecar", MAX_CONTAINER_OVERRIDES_LENGTH / 2),
        ]);
        assert_eq!(
            container_overrides_length_violation(Some(&halves)).as_deref(),
            Some("Container Overrides length must be at most 8192"),
            "case \"two containers sharing the total\": the bound spans the whole placement"
        );
    }

    #[test]
    fn a_task_level_member_beside_the_containers_is_bounded_by_its_own_rules() {
        // A role, a task size or an ephemeral volume names ONE value each and is weighed
        // against its own member's rules, so it is not part of what this sentence counts.
        let framing = container_overrides_length(&overrides_of(vec![container_override("app", 0)]));
        let mut overrides = overrides_of(vec![container_override(
            "app",
            MAX_CONTAINER_OVERRIDES_LENGTH - framing,
        )]);
        overrides.task_role_arn = Some("r".repeat(256));
        overrides.execution_role_arn = Some("e".repeat(256));
        overrides.cpu = Some("1024".to_string());
        assert_eq!(
            container_overrides_length_violation(Some(&overrides)),
            None,
            "case \"task-level members beside the containers\": only the overrides are weighed"
        );
    }
}
