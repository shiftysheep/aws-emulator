// SPDX-License-Identifier: CC0-1.0

//! The CLUSTER-WIDE reading of a NAMESPACED collection: the same collection, across
//! every namespace, in one list.
//!
//! A Kubernetes API server serves the collection of a namespaced resource at TWO paths —
//! `/api/v1/namespaces/{namespace}/{resource}` for the objects of one namespace, and
//! `/api/v1/{resource}` (and `/apis/{group}/{version}/{resource}` for a resource of
//! another group) for the objects of all of them — and the second is what a client that
//! asks for a collection without naming a namespace reads: `kubectl get pods
//! --all-namespaces`, a field selector over the pods of a node, a controller's initial
//! list. The two answers are the same objects and the same `<Kind>List`: the wider one
//! is the narrower one run over every namespace the cluster holds.
//!
//! So this module holds the two readings that turn the narrow answer into the wide one —
//! the path of a collection INSIDE one namespace ([`namespaced_path`]) and the one list
//! the per-namespace answers merge into ([`merged_list`]) — and the routing serves the
//! wide path by serving the narrow one once per namespace
//! ([`super::kubernetes_api`]). Nothing here decides WHICH resources are namespaced:
//! a resource is namespaced exactly when the server answers its collection under a
//! namespace, which is the answer the narrow path already gives, so a collection served
//! under a namespace is served across them too and one that is not stays the
//! not-found it was.

use ::std::collections::BTreeMap;

use ::serde_json::Value;

use super::kubernetes_lists::{listed_in, ListRequest};

/// The one collection of this API server that no namespace holds: the namespaces
/// themselves, whose only path is the cluster-wide one.
const NAMESPACES_RESOURCE: &str = "namespaces";

/// The path that addresses `path`'s collection INSIDE `namespace`, and `None` when
/// `path` does not address a collection outside a namespace at all.
///
/// A collection addressed outside a namespace is the whole of a group's path: the core
/// group's `/api/{version}/{resource}` and another group's
/// `/apis/{group}/{version}/{resource}`. Anything longer already names what it
/// addresses — one object, a subresource, a namespace's own collection — and anything
/// shorter is a discovery document.
#[must_use]
pub(super) fn namespaced_path(path: &str, namespace: &str) -> Option<String> {
    let segments: Vec<&str> = path.split('/').filter(|segment| !segment.is_empty()).collect();
    let (prefix, resource) = match segments.as_slice() {
        ["api", version, resource] => (format!("api/{version}"), *resource),
        ["apis", group, version, resource] => (format!("apis/{group}/{version}"), *resource),
        _ => return None,
    };
    // The namespaces themselves are the one collection a namespace cannot hold: the
    // cluster-wide path IS its only path.
    if resource == NAMESPACES_RESOURCE {
        return None;
    }
    Some(format!("/{prefix}/namespaces/{namespace}/{resource}"))
}

/// `query` without the parameters that CHUNK a list: the per-namespace reads answer
/// their whole collection and the chunking is applied once, to the merged list, so a
/// client's `limit` bounds the objects it is given rather than the objects of each
/// namespace.
#[must_use]
pub(super) fn without_chunking(query: Option<&str>) -> Option<String> {
    let kept: Vec<&str> = query?
        .split('&')
        .filter(|parameter| {
            let name = parameter
                .split_once('=')
                .map_or(*parameter, |(name, _)| name);
            name != "limit" && name != "continue"
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("&"))
}

/// The ONE `<Kind>List` the per-namespace `answers` merge into, as the client that asked
/// for the collection of every namespace reads it — one chunk of it, bounded by the same
/// `limit` and resumed by the same `continue` token every other list of this server is
/// ([`listed_in`]).
///
/// The objects are keyed by the namespace they are in and their name, so the collection
/// is walked in one order whichever namespace an object is in and a resumed read
/// continues where the last chunk ended. The list's own `kind` and `apiVersion` are the
/// per-namespace answer's: a `PodList` of every namespace is a `PodList`.
///
/// `None` when nothing answered — no namespace served this collection — which is the
/// not-found the narrow path already gave.
#[must_use]
pub(super) fn merged_list(answers: &[Value], request: &ListRequest) -> Option<Value> {
    let first = answers.first()?;
    let api_version = first.get("apiVersion").and_then(Value::as_str)?.to_string();
    let kind = first.get("kind").and_then(Value::as_str)?.to_string();
    let mut held: BTreeMap<String, Value> = BTreeMap::new();
    for answer in answers {
        let items = answer
            .get("items")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for item in items {
            if let Some(key) = item_key(item) {
                held.insert(key, item.clone());
            }
        }
    }
    let keys: Vec<String> = held.keys().cloned().collect();
    Some(listed_in(&api_version, &kind, &keys, request, |key| {
        held.get(key).cloned()
    }))
}

/// The key one object of a merged collection is held under: the namespace it is in and
/// its name, which is what orders the collection of every namespace.
fn item_key(item: &Value) -> Option<String> {
    let metadata = item.get("metadata")?;
    let name = metadata.get("name").and_then(Value::as_str)?;
    let namespace = metadata
        .get("namespace")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(format!("{namespace}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The path of a collection inside one namespace is the group's path with the
    /// namespace in it, for a collection of ANY group — and nothing for a path that
    /// already names what it addresses.
    #[test]
    fn a_collection_outside_a_namespace_has_a_path_inside_one() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the core group's pods",
                "/api/v1/pods",
                Some("/api/v1/namespaces/kube-system/pods"),
            ),
            (
                "another group's deployments",
                "/apis/apps/v1/deployments",
                Some("/apis/apps/v1/namespaces/kube-system/deployments"),
            ),
            (
                "a collection already inside a namespace",
                "/api/v1/namespaces/default/pods",
                None,
            ),
            ("one object of a cluster-scoped collection", "/api/v1/nodes/a", None),
            ("the namespaces themselves", "/api/v1/namespaces", None),
            ("a discovery document", "/api/v1", None),
        ];
        for (case, path, expected) in rows {
            let answered = namespaced_path(path, "kube-system");
            assert_eq!(
                answered.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// The chunking parameters are the ones taken off the per-namespace reads; every
    /// other parameter is passed on as it stands.
    #[test]
    fn the_per_namespace_read_keeps_every_parameter_but_the_chunking() {
        let rows: &[(&str, Option<&str>, Option<&str>)] = &[
            ("no query at all", None, None),
            ("only the chunking", Some("limit=5&continue=a/b"), None),
            (
                "a selector beside the chunking",
                Some("limit=5&fieldSelector=spec.nodeName%3Dip-1&continue=a"),
                Some("fieldSelector=spec.nodeName%3Dip-1"),
            ),
            (
                "a selector alone",
                Some("labelSelector=app%3Dweb"),
                Some("labelSelector=app%3Dweb"),
            ),
        ];
        for (case, query, expected) in rows {
            let answered = without_chunking(*query);
            assert_eq!(
                answered.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
