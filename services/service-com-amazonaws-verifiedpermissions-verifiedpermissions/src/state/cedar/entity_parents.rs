// SPDX-License-Identifier: CC0-1.0

//! The quota on how many PARENTS one entity of an authorization request may
//! have, and the hierarchies it is judged over.
//!
//! An entity hierarchy is the one thing an authorization request describes that
//! this emulator walks transitively: `in` is evaluated over the whole ancestor
//! closure, so what bounds that walk is a bound on the closure and not on the
//! parent list one entity happens to write. The quota counts the TRANSITIVE
//! parents of each entity, and it holds for every entity one evaluation knows —
//! the ones the request's `entities` member describes and the action entities
//! the policy store's SCHEMA contributes — because those are the same hierarchy
//! to Cedar.
//!
//! The edges are read out of the Cedar entity JSON a request's `entities` member
//! is converted into and out of the policy store's schema, and the rule is
//! applied once, to those edges, so neither hierarchy is judged by a different
//! reading of one quota.

use super::*;

/// How many TRANSITIVE parents one entity may have, from the published Verified
/// Permissions quota *Parents per entity*
/// (<https://docs.aws.amazon.com/verifiedpermissions/latest/userguide/quotas.html>).
///
/// It counts the ancestor CLOSURE, not the parent list: a chain of entities each
/// naming the next is as many parents for the bottom of the chain as the chain is
/// long.
pub const MAX_ENTITY_PARENTS: usize = 100;

/// The sentence an authorization call answers a hierarchy past that quota with.
///
/// The figure in it is the quota itself and not anything the request carried, so
/// it is interpolated from [`MAX_ENTITY_PARENTS`] rather than written twice; no
/// other part of the sentence varies, and in particular no entity is named in it
/// — an entity's type and id are `@sensitive` members this service does not echo
/// back.
pub fn too_many_parents_message() -> String {
    format!(
        "Could not process the given entities: Entity Id has too many parents, \
         up to {MAX_ENTITY_PARENTS} allowed"
    )
}

/// One entity's uid as the hierarchy is keyed by it, which is Cedar's own
/// spelling of an entity uid: `Type::"id"`.
fn entity_key(entity_type: &str, entity_id: &str) -> String {
    format!("{entity_type}::\"{entity_id}\"")
}

/// The parent edges a Cedar-JSON entity store describes — the form BOTH arms of
/// `EntitiesDefinition` are converted into, so one reading of the hierarchy
/// serves either arm.
///
/// A uid is read in both the forms Cedar's entity JSON writes one in — plainly
/// and behind its `__entity` escape, as a `{type, id}` pair or as the uid text
/// itself — and a store that writes its uids one way keys consistently whichever
/// way that is. An element carrying no readable uid names no entity, so it
/// contributes no edge; what such a payload IS, is decided by Cedar in
/// [`build_entities`].
pub fn cedar_json_parent_edges(entities: &serde_json::Value) -> Vec<(String, Vec<String>)> {
    let Some(store) = entities.as_array() else {
        return Vec::new();
    };
    store
        .iter()
        .filter_map(|entity| {
            let key = uid_key(entity.get("uid")?)?;
            let parents = entity
                .get("parents")
                .and_then(serde_json::Value::as_array)
                .map(|parents| parents.iter().filter_map(uid_key).collect())
                .unwrap_or_default();
            Some((key, parents))
        })
        .collect()
}

/// One uid of a Cedar entity store, in whichever of its forms it was written.
fn uid_key(uid: &serde_json::Value) -> Option<String> {
    let uid = uid.get("__entity").unwrap_or(uid);
    match uid {
        serde_json::Value::String(text) => Some(text.clone()),
        _ => Some(entity_key(
            uid.get("type")?.as_str()?,
            uid.get("id")?.as_str()?,
        )),
    }
}

/// The parent edges a policy store's SCHEMA contributes: one entry per action it
/// declares, naming that action's own entity uid and the action groups it is
/// `memberOf`.
///
/// A schema's actions ARE entities of the hierarchy an evaluation walks — "you
/// can't include actions \[in `entities`\]. You must specify actions in the
/// schema" — so an action in more action groups than an entity may have parents
/// is the same quota breach as an over-deep chain in the slice, and every
/// request evaluated in that store meets it.
///
/// A `memberOf` entry's `type` is resolved the way Cedar resolves a type name in
/// a schema: a name that already qualifies itself with a namespace is taken as
/// written, and a bare one belongs to the namespace that declared the action,
/// whose action type is `Action`. Text that is no schema object contributes no
/// edge — whether the stored schema parses is decided by [`parse_schema`].
pub fn schema_action_parent_edges(schema_json: &str) -> Vec<(String, Vec<String>)> {
    let Ok(schema) = serde_json::from_str::<serde_json::Value>(schema_json) else {
        return Vec::new();
    };
    let Some(namespaces) = schema.as_object() else {
        return Vec::new();
    };
    let mut edges = Vec::new();
    for (namespace, declaration) in namespaces {
        let action_type = qualified(namespace, "Action");
        let Some(actions) = declaration
            .get("actions")
            .and_then(serde_json::Value::as_object)
        else {
            continue;
        };
        for (name, action) in actions {
            let parents = action
                .get("memberOf")
                .and_then(serde_json::Value::as_array)
                .map(|groups| {
                    groups
                        .iter()
                        .filter_map(|group| {
                            let id = group.get("id")?.as_str()?;
                            let group_type = group
                                .get("type")
                                .and_then(serde_json::Value::as_str)
                                .map_or_else(
                                    || action_type.clone(),
                                    |declared| qualified(namespace, declared),
                                );
                            Some(entity_key(&group_type, id))
                        })
                        .collect()
                })
                .unwrap_or_default();
            edges.push((entity_key(&action_type, name), parents));
        }
    }
    edges
}

/// A type name as the hierarchy spells it: qualified by `namespace` unless it
/// already qualifies itself, or the schema declared it in the empty namespace.
fn qualified(namespace: &str, declared: &str) -> String {
    if namespace.is_empty() || declared.contains("::") {
        return declared.to_string();
    }
    format!("{namespace}::{declared}")
}

/// The most steps one request's walks may cost in total.
///
/// It is the product of the three figures that bound ONE entity's walk and the
/// entities a request may carry: a walk expands at most
/// `MAX_ENTITY_PARENTS + 1` nodes before the quota refuses it, each expansion
/// reads at most [`MAX_ENTITY_PARENTS`] parents (a node with more than that many
/// DISTINCT parents is refused the moment it is expanded, and a parent named
/// twice is one parent — [`check_parent_quota`] dedupes each list once), and an
/// authorization request carries at most [`MAX_ENTITIES_PER_BATCH`] entities.
///
/// A hierarchy that exhausts it therefore describes more entities than any
/// operation of this API may carry, and the capacity bound refuses the request
/// whatever this walk would have answered — so the walk stops rather than
/// charging the process for a hierarchy that is refused either way.
const MAX_WALK_STEPS: usize =
    (MAX_ENTITY_PARENTS + 1) * MAX_ENTITY_PARENTS * MAX_ENTITIES_PER_BATCH;

/// Refuse a hierarchy in which some entity has more transitive parents than
/// [`MAX_ENTITY_PARENTS`], naming `path` — the member the hierarchy arrived in.
///
/// THE WORK IS BOUNDED, not just the answer. Each node's parents are deduped
/// once, so reading one node's list costs at most as many steps as the quota
/// admits before the quota itself refuses that node; a walk is abandoned as soon
/// as it passes the quota, so it expands at most a quota's worth of nodes; a
/// parent already reached is not pushed again; and the walks of one request
/// share [`MAX_WALK_STEPS`], which is what the three figures above multiply out
/// to. An entity is not its own parent, so an edge back to the entity the walk
/// started from is not counted; a cycle among others is walked once, because an
/// ancestor already reached is not reached again.
///
/// The refusal is answered as the SENTENCE alone
/// ([`crate::ops::InvalidInput::worded_alone`]): what a caller has to fix is the
/// hierarchy it described, and the entity at fault cannot be named in prose —
/// an entity's type and id are `@sensitive`.
pub fn check_parent_quota(path: &str, edges: &[(String, Vec<String>)]) -> Result<(), InvalidInput> {
    if edges.iter().all(|(_, parents)| parents.is_empty()) {
        return Ok(());
    }
    // Each node's parents, DEDUPED once: a parent a list names twice is one
    // parent of that node, so one reading of a list costs at most as many steps
    // as there are parents to have.
    let mut parents_of: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for (key, parents) in edges {
        parents_of
            .entry(key.as_str())
            .or_default()
            .extend(parents.iter().map(String::as_str));
    }
    let mut steps_left = MAX_WALK_STEPS;
    for (key, _) in edges {
        let key = key.as_str();
        let mut reached: BTreeSet<&str> = BTreeSet::new();
        let mut frontier: Vec<&str> = parents_of
            .get(key)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        while let Some(parent) = frontier.pop() {
            let Some(left) = steps_left.checked_sub(1) else {
                return Ok(());
            };
            steps_left = left;
            if parent == key || !reached.insert(parent) {
                continue;
            }
            if reached.len() > MAX_ENTITY_PARENTS {
                return Err(InvalidInput::new(
                    path,
                    format!(
                        "an entity it describes has more than the {MAX_ENTITY_PARENTS} \
                         transitive parents an entity may have"
                    ),
                )
                .worded_alone(too_many_parents_message()));
            }
            if let Some(grandparents) = parents_of.get(parent) {
                frontier.extend(
                    grandparents
                        .iter()
                        .copied()
                        .filter(|grandparent| !reached.contains(grandparent)),
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One entity and the parents it names, as [`check_parent_quota`] takes them.
    fn edge(key: &str, parents: &[String]) -> (String, Vec<String>) {
        (key.to_string(), parents.to_vec())
    }

    /// `count` distinct parent uids, each repeated `repeats` times — a list whose
    /// LENGTH and whose number of distinct parents differ.
    fn repeated_parents(count: usize, repeats: usize) -> Vec<String> {
        (0..count * repeats)
            .map(|n| format!("Group::\"g{}\"", n % count))
            .collect()
    }

    /// RULE: the quota counts an entity's DISTINCT transitive parents, so a list
    /// that names one parent many times is the one parent — and the duplicates
    /// neither earn a refusal nor are walked again.
    ///
    /// The rows differ in how many distinct parents the list names (one under the
    /// quota, exactly it, one past it) and in how heavily it repeats them
    /// (not at all, and far past the quota), which is what separates the length
    /// of the list from what it means.
    #[test]
    fn the_parent_quota_counts_distinct_parents_however_often_a_list_repeats_them() {
        struct Row {
            case: &'static str,
            distinct: usize,
            repeats: usize,
            refused: bool,
        }
        let rows = [
            Row {
                case: "one parent under the quota, named once each",
                distinct: MAX_ENTITY_PARENTS - 1,
                repeats: 1,
                refused: false,
            },
            Row {
                case: "exactly the quota, named once each",
                distinct: MAX_ENTITY_PARENTS,
                repeats: 1,
                refused: false,
            },
            Row {
                case: "exactly the quota, each named a hundred times",
                distinct: MAX_ENTITY_PARENTS,
                repeats: 100,
                refused: false,
            },
            Row {
                case: "one parent past the quota, named once each",
                distinct: MAX_ENTITY_PARENTS + 1,
                repeats: 1,
                refused: true,
            },
            Row {
                case: "one parent past the quota, each named a hundred times",
                distinct: MAX_ENTITY_PARENTS + 1,
                repeats: 100,
                refused: true,
            },
        ];
        for Row {
            case,
            distinct,
            repeats,
            refused,
        } in rows
        {
            let parents = repeated_parents(distinct, repeats);
            // A DENSE hierarchy: every entity points into the same cluster, and
            // every member of the cluster points at the whole cluster, so the
            // duplicate edges are both inside one list and across the graph.
            let mut edges = vec![edge("User::\"alice\"", &parents)];
            for n in 0..distinct {
                edges.push(edge(&format!("Group::\"g{n}\""), &parents));
            }
            let answer = check_parent_quota(crate::ops::paths::ENTITIES, &edges);
            assert_eq!(
                answer.is_err(),
                refused,
                "case {case:?}: expected refused = {refused}, got {answer:?}"
            );
            if let Err(invalid) = answer {
                assert_eq!(
                    invalid.message.as_deref(),
                    Some(too_many_parents_message().as_str()),
                    "case {case:?}: expected the quota's own sentence, got {invalid:?}"
                );
            }
        }
    }
}
