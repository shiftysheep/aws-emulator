// SPDX-License-Identifier: CC0-1.0

//! The tag set a customer-managed RUNTIME was created with, over the
//! `/2017-03-31/tags/{Resource}` operations this service binds.
//!
//! RULE: a taggable Lambda resource carries ONE tag set, held on the record of whichever
//! service owns the resource — so the tags a runtime's own create persisted are the tags this
//! service's `ListTags` reports for that runtime's ARN, a `TagResource` on it merges into that
//! same set (replacing the keys it names, adding the ones it introduces, leaving the rest), an
//! `UntagResource` removes exactly the keys it lists, and none of the three changes anything
//! else about the resource.
//!
//! Where the sibling suite ([`crate::runtime_resource_tags`]) drives a runtime held directly in
//! the owning store, this one drives the runtime the owning service MINTS: the whole path a
//! client takes — a create that carries `Tags`, then the three tagging operations addressing the
//! ARN that create returned — so a runtime created WITH tags is readable through this service
//! and the two services keep one tag set between them rather than a copy each.
//!
//! The rows span what the rule generalises over: how many tags the create persisted (two, one
//! and none at all), the form of the runtime's name within the grammar its own member declares
//! (hyphenated, dotted and underscored, and the shortest the grammar admits), and what the write
//! states about a set that already carries keys (a key it replaces, a key it adds, and the keys
//! it leaves alone), beside a removal naming a key the resource carries and one it does not.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{json_call, Answer};
use crate::runtime_resource_tags::{
    expected, list_tags, reported_tags, runtime_arn, tag_resource, untag_resource,
};

/// Where the service that owns customer-managed runtimes binds its runtime collection
/// (`smithy_query(query="operation", operation="CreateRuntime,GetRuntime")` on the Lambda Core
/// model: `POST /2026-10-01/runtimes` answering 202, `GET /2026-10-01/runtimes/{RuntimeName}`
/// answering 200).
const RUNTIMES_URI: &str = "/2026-10-01/runtimes";

/// This service and the one that OWNS runtimes, mounted on ONE engine exactly as the assembled
/// emulator mounts them: the tags a runtime carries live in that service's store, and the
/// tagging operations of this service reach them over that shared engine.
fn router_over_both(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // Pinned off so the suite does not depend on how the emulator process was started; these
    // rows assert Lambda's behaviour, not the emulator's SigV4 check.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(engine)),
    );
    router.register_service(
        service_com_amazonaws_lambdacore_lambdacoreapiservice::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router
}

/// `CreateRuntime` on the owning service, carrying the `Tags` the row states — and omitting the
/// member entirely for a row that names none, which is what a client sends when it asks for a
/// runtime with no tags.
async fn create_runtime(
    router: &MultiServiceRouter,
    name: &str,
    description: &str,
    tags: &[(&str, &str)],
) -> Answer {
    let mut body = json!({ "Name": name, "Description": description });
    if !tags.is_empty() {
        let map: serde_json::Map<String, Value> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect();
        body["Tags"] = Value::Object(map);
    }
    json_call(router, "POST", RUNTIMES_URI, &body).await
}

/// `GetRuntime` on the owning service, which is the read that says whether the tagging
/// operations left the runtime itself alone.
async fn get_runtime(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{RUNTIMES_URI}/{name}"),
        &Value::Null,
    )
    .await
}

/// One row: a runtime the owning service mints, and the three tag sets the operations leave
/// behind on it.
struct Row {
    /// What this row is about, named in every assertion it makes.
    case: &'static str,
    /// The runtime's name, inside the grammar `RuntimeName` declares
    /// (`smithy_query(query="operation", operation="CreateRuntime")`:
    /// `^[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$`, 2 to 128 characters).
    name: &'static str,
    /// The `Description` the create persists, which the tagging operations must not touch.
    description: &'static str,
    /// The `Tags` the create carries.
    created_with: &'static [(&'static str, &'static str)],
    /// The tags one `TagResource` then states.
    written: &'static [(&'static str, &'static str)],
    /// The tag set the create left, as `ListTags` reports it.
    after_create: &'static [(&'static str, &'static str)],
    /// The tag set the write left.
    after_write: &'static [(&'static str, &'static str)],
    /// The keys one `UntagResource` then names.
    removed: &'static [&'static str],
    /// The tag set the removal left.
    after_removal: &'static [(&'static str, &'static str)],
}

/// RULE: the tags a runtime's create persisted are the ones this service's tagging operations
/// read and write — one set, held by the service that owns the runtime — and tagging a runtime
/// leaves the runtime itself as its create left it.
#[tokio::test]
async fn a_runtime_created_with_tags_reads_and_writes_them_through_the_tagging_operations() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_over_both(&engine);

    let rows: &[Row] = &[
        Row {
            case: "a create carrying two tags, then a write replacing one and adding one",
            name: "custom-base",
            description: "tag bookkeeping",
            created_with: &[("sim2real", "unit"), ("team", "build")],
            written: &[("team", "platform"), ("costcenter", "1234")],
            after_create: &[("sim2real", "unit"), ("team", "build")],
            after_write: &[
                ("costcenter", "1234"),
                ("sim2real", "unit"),
                ("team", "platform"),
            ],
            removed: &["costcenter"],
            after_removal: &[("sim2real", "unit"), ("team", "platform")],
        },
        Row {
            case: "a create carrying no tags at all, on a dotted and underscored name",
            name: "al2023.base_1",
            description: "no tags at create time",
            created_with: &[],
            written: &[("env", "prod")],
            after_create: &[],
            after_write: &[("env", "prod")],
            // One key the resource carries and one it does not: the removal takes out exactly
            // what it names and the absent key leaves the set as it is.
            removed: &["env", "never-set"],
            after_removal: &[],
        },
        Row {
            case: "a create carrying one tag, on the shortest name the grammar admits",
            name: "r2",
            description: "one tag at create time",
            created_with: &[("owner", "api")],
            written: &[("owner", "core"), ("env", "test")],
            after_create: &[("owner", "api")],
            after_write: &[("env", "test"), ("owner", "core")],
            removed: &["env"],
            after_removal: &[("owner", "core")],
        },
    ];

    for row in rows {
        let case = row.case;
        let created = create_runtime(&router, row.name, row.description, row.created_with).await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: expected 202 from CreateRuntime, got {} {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        // The ARN the create minted names the runtime RESOURCE TYPE with a slash, which is the
        // form the tagging operations have to address (`RuntimeArn`'s own pattern:
        // `…:<account>:runtime/<name>`).
        let arn = created.string("Arn").unwrap_or_default();
        assert_eq!(
            arn,
            runtime_arn(row.name),
            "case {case:?}: expected the runtime ARN the model's own pattern writes, got {arn:?}"
        );

        // A runtime created WITH tags is readable through this service: the create's own map is
        // what the first read reports, before anything writes.
        let read = reported_tags(case, &list_tags(&router, &arn).await);
        assert_eq!(
            read,
            expected(row.after_create),
            "case {case:?}: expected the tags the create persisted, got {read:?}"
        );

        let tags: serde_json::Map<String, Value> = row
            .written
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect();
        let written = tag_resource(&router, &arn, &Value::Object(tags)).await;
        assert_eq!(
            written.status,
            204,
            "case {case:?}: expected 204 from TagResource, got {} {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        let read = reported_tags(case, &list_tags(&router, &arn).await);
        assert_eq!(
            read,
            expected(row.after_write),
            "case {case:?}: expected the merged tag set, got {read:?}"
        );

        let removed = untag_resource(&router, &arn, row.removed).await;
        assert_eq!(
            removed.status,
            204,
            "case {case:?}: expected 204 from UntagResource, got {} {}",
            removed.status,
            String::from_utf8_lossy(&removed.body)
        );
        let read = reported_tags(case, &list_tags(&router, &arn).await);
        assert_eq!(
            read,
            expected(row.after_removal),
            "case {case:?}: expected the remaining tag set, got {read:?}"
        );

        // None of the three altered the runtime itself: the owning service still reads the
        // identity and the description its create reported.
        let held = get_runtime(&router, row.name).await;
        assert_eq!(
            held.status,
            200,
            "case {case:?}: expected 200 from GetRuntime, got {} {}",
            held.status,
            String::from_utf8_lossy(&held.body)
        );
        assert_eq!(
            (held.string("Arn"), held.string("Description")),
            (Some(arn.clone()), Some(row.description.to_string())),
            "case {case:?}: expected the runtime its create minted, got {}",
            String::from_utf8_lossy(&held.body)
        );
    }

    // Every row's set stands on its own: a write on one runtime left no key on another, which is
    // what "the tag set belongs to the resource its ARN names" means over a store holding
    // several.
    let held: BTreeMap<String, BTreeMap<String, String>> = rows
        .iter()
        .map(|row| (row.name.to_string(), expected(row.after_removal)))
        .collect();
    for (name, want) in &held {
        let read = reported_tags(name, &list_tags(&router, &runtime_arn(name)).await);
        assert_eq!(
            &read,
            want,
            "case {name:?}: expected each runtime to keep only its own tag set, got {read:?}"
        );
    }
}
