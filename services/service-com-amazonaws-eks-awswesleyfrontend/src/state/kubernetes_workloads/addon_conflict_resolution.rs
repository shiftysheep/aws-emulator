// SPDX-License-Identifier: CC0-1.0

//! What becomes of a value a CLIENT changed on the software an Amazon EKS add-on
//! installed, when Amazon EKS next reconciles that software.
//!
//! An installed add-on's workload is Amazon EKS's to reconcile — the control plane
//! applies what the add-on's own settings specify ([`super::managed_workloads`]) —
//! but the object lives in the cluster, where a client can write it too. A field the
//! client changed from what the install applied is a CONFLICT, and
//! `resolveConflicts` is "how to resolve field value conflicts for an Amazon EKS
//! add-on if you've changed a value from the Amazon EKS default value"
//! (`UpdateAddonRequest$resolveConflicts`): `OVERWRITE` has Amazon EKS put its own
//! value back, while the other two leave the changed value in place — `PRESERVE`
//! because "Amazon EKS preserves the value", and `NONE` because "Amazon EKS doesn't
//! change the value".
//!
//! So a reconcile has three documents to answer from: what the install last APPLIED,
//! what the cluster HOLDS now (the applied document plus whatever the client changed)
//! and what the add-on's settings now DESIRE. [`with_client_changes`] is the one
//! reading of the three, for a reconcile that keeps the client's changes; a reconcile
//! that overwrites them is the desired document itself and needs no reading at all.
//!
//! A list of NAMED entries is matched by the `name` merge key the core types declare
//! for one — the same key [`super::super::kubernetes_patch`] merges such a list by for
//! the client PATCH this reading reconciles against — so the two sides agree about
//! which entry is which.

/// The `ResolveConflicts` member that has Amazon EKS write its own value back over
/// one a client changed — the only one of the three that does
/// (`crate::ops::types::RESOLVE_CONFLICTS_VALUES` is the whole set: `NONE`,
/// `OVERWRITE`, `PRESERVE`).
pub const RESOLVE_CONFLICTS_OVERWRITE: &str = "OVERWRITE";

/// How many levels deep the reading goes before it stops merging and keeps what the
/// cluster holds.
///
/// The documents it reads are a workload's spec, one side of which a client wrote, so
/// the nesting is caller-influenced and the recursion needs a bound of its own rather
/// than the stack's. It is far above the handful of levels a pod template has (spec,
/// template, spec, containers, one container, its environment), so no document this
/// store admits reaches it; a level past it keeps the held value, which is the same
/// answer the reading gives a leaf both sides changed.
const MAX_MERGED_DEPTH: u32 = 32;

/// `desired` with every change a client made to `held` since `applied` kept.
///
/// The three documents are read together, member by member: where the cluster holds
/// what the install applied the client changed nothing, so the desired value is
/// taken; where the add-on desires what it already applied Amazon EKS changes
/// nothing, so the held value stays; and where both differ the two are merged a level
/// deeper, down to a leaf both changed, which is the client's to keep. A member the
/// client ADDED is kept and one it REMOVED stays removed, while a member Amazon EKS
/// added arrives and one it no longer states goes.
///
/// Arrays of NAMED entries are matched by the `name` merge key the core types declare for
/// such a list ([`merged_by_name`]), so a client that puts its own container before Amazon
/// EKS's still has each side's entry matched to the same entry; a list with no such key is
/// matched by position, there being nothing else to pair its entries by.
///
/// The descent is bounded by [`MAX_MERGED_DEPTH`].
#[must_use]
pub fn with_client_changes(
    applied: &::serde_json::Value,
    held: &::serde_json::Value,
    desired: &::serde_json::Value,
) -> ::serde_json::Value {
    merged(applied, held, desired, MAX_MERGED_DEPTH)
}

/// [`with_client_changes`] with the levels it may still descend.
fn merged(
    applied: &::serde_json::Value,
    held: &::serde_json::Value,
    desired: &::serde_json::Value,
    depth: u32,
) -> ::serde_json::Value {
    // The cluster holds exactly what was applied: nothing of the client's to keep.
    if held == applied {
        return desired.clone();
    }
    // Amazon EKS desires exactly what it applied: nothing of its own to write.
    if desired == applied {
        return held.clone();
    }
    let Some(depth) = depth.checked_sub(1) else {
        return held.clone();
    };
    const ABSENT: ::serde_json::Value = ::serde_json::Value::Null;
    match (applied, held, desired) {
        (
            ::serde_json::Value::Object(applied),
            ::serde_json::Value::Object(held),
            ::serde_json::Value::Object(desired),
        ) => {
            let mut merged_value = ::serde_json::Map::new();
            for key in held.keys().chain(desired.keys()) {
                if merged_value.contains_key(key) {
                    continue;
                }
                let was_applied = applied.get(key);
                match (held.get(key), desired.get(key)) {
                    (Some(held), Some(desired)) => {
                        merged_value.insert(
                            key.clone(),
                            merged(was_applied.unwrap_or(&ABSENT), held, desired, depth),
                        );
                    }
                    // The cluster no longer holds it. A member the install never
                    // applied is one the client removed, so it stays removed; one it
                    // did apply is a member Amazon EKS is reapplying.
                    (None, Some(desired)) => {
                        if was_applied.is_none() {
                            merged_value.insert(key.clone(), desired.clone());
                        }
                    }
                    // Amazon EKS no longer states it. One it never applied is the
                    // client's own addition, which it keeps; one it did apply is a
                    // member the add-on has dropped.
                    (Some(held), None) => {
                        if was_applied.is_none() {
                            merged_value.insert(key.clone(), held.clone());
                        }
                    }
                    (None, None) => {}
                }
            }
            ::serde_json::Value::Object(merged_value)
        }
        (
            ::serde_json::Value::Array(applied),
            ::serde_json::Value::Array(held),
            ::serde_json::Value::Array(desired),
        ) => {
            // A list of NAMED entries is matched by that name — the merge key the core
            // types declare for one, which is also how this service merges such a list for
            // a strategic patch ([`super::super::kubernetes_patch`]) — so a client that
            // reorders the list, or puts its own entry before Amazon EKS's, still has each
            // side's entry matched to the same entry rather than to whatever sits at that
            // index.
            if let Some(merged_list) = merged_by_name(applied, held, desired, depth) {
                return ::serde_json::Value::Array(merged_list);
            }
            // A list with no merge key is matched BY POSITION, the way a list of plain
            // values can be: there is no name to pair its entries by.
            let mut merged_value = Vec::new();
            for index in 0..held.len().max(desired.len()) {
                let was_applied = applied.get(index);
                match (held.get(index), desired.get(index)) {
                    (Some(held), Some(desired)) => merged_value.push(merged(
                        was_applied.unwrap_or(&ABSENT),
                        held,
                        desired,
                        depth,
                    )),
                    (None, Some(desired)) => {
                        if was_applied.is_none() {
                            merged_value.push(desired.clone());
                        }
                    }
                    (Some(held), None) => {
                        if was_applied.is_none() {
                            merged_value.push(held.clone());
                        }
                    }
                    (None, None) => {}
                }
            }
            ::serde_json::Value::Array(merged_value)
        }
        // A leaf both of them changed: the value the client changed it to is the one
        // kept, which is what preserving a changed value means.
        _ => held.clone(),
    }
}

/// The three lists read BY THE NAME their entries carry, and `None` when they are not lists
/// of named entries at all — an entry of any of them that is no object or carries no `name`
/// leaves the three with no key to pair their entries by, and so does a list longer than the
/// most this service merges by name
/// ([`super::super::kubernetes_patch::MAX_MERGED_LIST_ENTRIES`]).
///
/// The result keeps the ORDER the cluster holds, which is the order a client reads back:
/// an entry both sides state is merged like any other value, one only the client holds is
/// its own addition and stays, one only Amazon EKS states arrives, and an entry one of them
/// dropped from what the install applied stays dropped. Every answer is the one the member
/// reading above gives for a member of an object — the key is just the entry's name rather
/// than the member's.
#[must_use]
fn merged_by_name(
    applied: &[::serde_json::Value],
    held: &[::serde_json::Value],
    desired: &[::serde_json::Value],
    depth: u32,
) -> Option<Vec<::serde_json::Value>> {
    use ::std::collections::BTreeMap;

    use super::super::kubernetes_patch::{name_of, MAX_MERGED_LIST_ENTRIES};

    if applied.len() > MAX_MERGED_LIST_ENTRIES
        || held.len() > MAX_MERGED_LIST_ENTRIES
        || desired.len() > MAX_MERGED_LIST_ENTRIES
    {
        return None;
    }
    fn index(
        entries: &[::serde_json::Value],
    ) -> Option<BTreeMap<&str, &::serde_json::Value>> {
        entries
            .iter()
            .map(|entry| Some((name_of(entry)?, entry)))
            .collect()
    }
    let applied_by_name = index(applied)?;
    let held_by_name = index(held)?;
    let desired_by_name = index(desired)?;
    let mut merged_list = Vec::new();
    for entry in held {
        let name = name_of(entry)?;
        let was_applied = applied_by_name.get(name).copied();
        match desired_by_name.get(name).copied() {
            Some(desired) => merged_list.push(merged(
                was_applied.unwrap_or(&::serde_json::Value::Null),
                entry,
                desired,
                depth,
            )),
            // Amazon EKS no longer states it: one it never applied is the client's own
            // addition, which it keeps, and one it did apply the add-on has dropped.
            None => {
                if was_applied.is_none() {
                    merged_list.push(entry.clone());
                }
            }
        }
    }
    for entry in desired {
        let name = name_of(entry)?;
        // The cluster no longer holds it: one the install never applied is one Amazon EKS
        // has added, and one it did apply is one the client removed, which stays removed.
        if !held_by_name.contains_key(name) && !applied_by_name.contains_key(name) {
            merged_list.push(entry.clone());
        }
    }
    Some(merged_list)
}

#[cfg(test)]
mod tests {
    use super::with_client_changes;
    use ::serde_json::json;

    /// The three documents of one reconcile and what it must leave behind.
    ///
    /// The rows span what the reading generalises over: a client's addition, its
    /// change of a value Amazon EKS also changed, its removal, a change Amazon EKS
    /// makes to a member the client left alone, a member Amazon EKS adds and one it
    /// drops — each at a leaf, inside a nested object and inside an array.
    #[test]
    fn a_reconcile_keeps_every_change_a_client_made() {
        let cases: &[(&str, ::serde_json::Value, ::serde_json::Value, ::serde_json::Value, ::serde_json::Value)] = &[
            (
                "nothing changed on either side",
                json!({ "image": "one" }),
                json!({ "image": "one" }),
                json!({ "image": "one" }),
                json!({ "image": "one" }),
            ),
            (
                "the client added a member Amazon EKS does not state",
                json!({ "image": "one" }),
                json!({ "image": "one", "env": ["EDIT"] }),
                json!({ "image": "two" }),
                json!({ "image": "two", "env": ["EDIT"] }),
            ),
            (
                "the client removed a member the install applied",
                json!({ "image": "one", "replicas": 2 }),
                json!({ "image": "one" }),
                json!({ "image": "two", "replicas": 2 }),
                json!({ "image": "two" }),
            ),
            (
                "both changed the same leaf",
                json!({ "image": "one" }),
                json!({ "image": "client" }),
                json!({ "image": "two" }),
                json!({ "image": "client" }),
            ),
            (
                "Amazon EKS added a member of its own",
                json!({ "image": "one" }),
                json!({ "image": "one", "env": ["EDIT"] }),
                json!({ "image": "one", "replicas": 3 }),
                json!({ "image": "one", "env": ["EDIT"], "replicas": 3 }),
            ),
            (
                "Amazon EKS dropped a member it had applied",
                json!({ "image": "one", "replicas": 2 }),
                json!({ "image": "one", "replicas": 2, "env": ["EDIT"] }),
                json!({ "image": "one" }),
                json!({ "image": "one", "env": ["EDIT"] }),
            ),
            (
                "a container the client edited inside an array",
                json!({ "containers": [{ "name": "a", "image": "one" }] }),
                json!({ "containers": [{ "name": "a", "image": "one", "env": ["EDIT"] }] }),
                json!({ "containers": [{ "name": "a", "image": "two" }] }),
                json!({ "containers": [{ "name": "a", "image": "two", "env": ["EDIT"] }] }),
            ),
            (
                "a container the client appended, beside one Amazon EKS changed",
                json!({ "containers": [{ "name": "a", "image": "one" }] }),
                json!({
                    "containers": [
                        { "name": "a", "image": "one" },
                        { "name": "sidecar", "image": "mine" },
                    ],
                }),
                json!({ "containers": [{ "name": "a", "image": "two" }] }),
                json!({
                    "containers": [
                        { "name": "a", "image": "two" },
                        { "name": "sidecar", "image": "mine" },
                    ],
                }),
            ),
            (
                "a container the client PREPENDED, with Amazon EKS's own changed beside it",
                json!({ "containers": [{ "name": "a", "image": "one" }] }),
                json!({
                    "containers": [
                        { "name": "sidecar", "image": "mine" },
                        { "name": "a", "image": "one" },
                    ],
                }),
                json!({ "containers": [{ "name": "a", "image": "two" }] }),
                json!({
                    "containers": [
                        { "name": "sidecar", "image": "mine" },
                        { "name": "a", "image": "two" },
                    ],
                }),
            ),
            (
                "a container Amazon EKS added beside one the client reordered",
                json!({ "containers": [{ "name": "a", "image": "one" }] }),
                json!({
                    "containers": [
                        { "name": "mine", "image": "mine" },
                        { "name": "a", "image": "one" },
                    ],
                }),
                json!({
                    "containers": [
                        { "name": "a", "image": "one" },
                        { "name": "shipped", "image": "new" },
                    ],
                }),
                json!({
                    "containers": [
                        { "name": "mine", "image": "mine" },
                        { "name": "a", "image": "one" },
                        { "name": "shipped", "image": "new" },
                    ],
                }),
            ),
            (
                "a container the client removed",
                json!({
                    "containers": [
                        { "name": "a", "image": "one" },
                        { "name": "b", "image": "one" },
                    ],
                }),
                json!({ "containers": [{ "name": "a", "image": "one" }] }),
                json!({
                    "containers": [
                        { "name": "a", "image": "two" },
                        { "name": "b", "image": "two" },
                    ],
                }),
                json!({ "containers": [{ "name": "a", "image": "two" }] }),
            ),
            (
                "a list of plain values, which carries no merge key",
                json!({ "args": ["--one"] }),
                json!({ "args": ["--one", "--mine"] }),
                json!({ "args": ["--two"] }),
                json!({ "args": ["--two", "--mine"] }),
            ),
            (
                "a nested member only Amazon EKS changed",
                json!({ "template": { "spec": { "serviceAccountName": "one" } } }),
                json!({ "template": { "spec": { "serviceAccountName": "one" } } }),
                json!({ "template": { "spec": { "serviceAccountName": "two" } } }),
                json!({ "template": { "spec": { "serviceAccountName": "two" } } }),
            ),
        ];
        for (case, applied, held, desired, expected) in cases {
            let merged = with_client_changes(applied, held, desired);
            assert_eq!(
                merged, *expected,
                "case {case:?}: expected {expected:?}, got {merged:?}"
            );
        }
    }

    /// Reconciling again changes nothing: the document the first reconcile left
    /// behind is what the cluster then holds, and the install has applied the desired
    /// document, so a second pass over the same three answers the same thing.
    #[test]
    fn reconciling_again_changes_nothing() {
        let applied = json!({ "containers": [{ "name": "a", "image": "one" }] });
        let held = json!({ "containers": [{ "name": "a", "image": "one", "env": ["EDIT"] }] });
        let desired = json!({ "containers": [{ "name": "a", "image": "two" }] });
        let once = with_client_changes(&applied, &held, &desired);
        let twice = with_client_changes(&desired, &once, &desired);
        assert_eq!(
            twice, once,
            "case idempotence: expected {once:?} again, got {twice:?}"
        );
    }

    /// The descent is BOUNDED: a document nested deeper than the reading goes is
    /// answered with what the cluster holds rather than by recursing on a depth the
    /// client chose ([`super::MAX_MERGED_DEPTH`]).
    #[test]
    fn a_document_nested_past_the_bound_keeps_what_the_cluster_holds() {
        // One level past the bound on each side, so the last level reached is the one
        // the bound stops at.
        let depth = super::MAX_MERGED_DEPTH as usize + 1;
        let nest = |leaf: &str| {
            let mut document = json!(leaf);
            for _ in 0..depth {
                document = json!({ "deeper": document });
            }
            document
        };
        let applied = nest("applied");
        let held = nest("held");
        let desired = nest("desired");
        let merged = with_client_changes(&applied, &held, &desired);
        assert_eq!(
            merged, held,
            "case nested past the bound: expected the held document, got {merged:?}"
        );
    }
}
