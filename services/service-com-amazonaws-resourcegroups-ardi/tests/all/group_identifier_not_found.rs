// SPDX-License-Identifier: CC0-1.0

//! The one not-found class of every operation that addresses ONE resource group.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the served
//! emulator uses (the harness is the lifecycle suite's `Emulator`), so these
//! exercise the whole restJson1 path: routing, the URI-bound `Arn` label, boundary
//! validation, the handler, and serialization.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one row:
//!
//! * an operation that addresses exactly one resource group resolves its identifier
//!   against the stored groups of the region the request addressed, and an
//!   identifier that resolves to no group there is answered 404 naming
//!   `NotFoundException` in the `x-amzn-errortype` header and carrying this
//!   service's one fixed not-found sentence in `Message` — whatever success status
//!   that operation's model declares, and whichever member carries the identifier;
//! * such a refusal WRITES NOTHING: the name it addressed is still free afterwards,
//!   so a later create of that name is served and the group it creates carries only
//!   what the create gave it — no configuration, query, membership, tag or tag-sync
//!   task left behind by a refused write.
//!
//! The per-region isolation rule itself is the sibling `region_isolation` suite's,
//! and the refusal for an identifier no modelled expression admits (refused before
//! any lookup) is the sibling `whole_value_pattern_refusals` suite's.

use serde_json::{json, Value};

use super::group_tags::{group_arn, pct};
use super::resource_group_lifecycle::{
    error_code, identifier_names, queried_group, static_group, Emulator,
};

/// The region every row works in.
const HOME: &str = "us-east-1";

/// The one sentence every operation of this service answers for an identifier that
/// names no group. Entirely fixed text: no part of the request appears in it.
const GROUP_NOT_FOUND: &str = "The specified group does not exist";

/// The error shape the `x-amzn-errortype` header names, which a restJson1 client
/// resolves the error from before it reads the body.
const NOT_FOUND_SHAPE: &str = "NotFoundException";

/// The group this suite creates, so the rows that address a STORED group through an
/// ARN that does not match its stored one have a group to miss.
const PRESENT: &str = "present";

/// The name every refusal below addresses, and which the closing create then takes:
/// a name no group answers to.
const ABSENT: &str = "absent";

/// A resource ARN a static-membership call can carry.
const MEMBER: &str = "arn:aws:ec2:us-east-1:000000000000:instance/i-0123456789abcdef0";

/// A role ARN shaped like the modelled `StartTagSyncTaskInput$RoleArn`
/// (`^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`).
const ROLE: &str = "arn:aws:iam::000000000000:role/ResourceGroupsTagSync";

/// The service configuration a refused `PutGroupConfiguration` carries — a DIFFERENT
/// type from the one the closing create gives the group, so a document the refusal
/// had kept would be visible in the configuration read back.
const REFUSED_CONFIGURATION_TYPE: &str = "AWS::EC2::CapacityReservationPool";

/// The service configuration type [`static_group`] creates its group with, which is
/// what the group read back at the end must carry.
const CREATED_CONFIGURATION_TYPE: &str = "AWS::EC2::HostManagement";

/// A `TAG_FILTERS_1_0` resource query over every supported resource type carrying no
/// tag filter: the smallest membership definition this service accepts, so a row
/// carrying one is refused for the group it addresses and not for its document.
///
/// `AWS::AllSupported` is the `ResourceTypeFilters` value the model documents as
/// making the query "match resources of any resource type"
/// (`smithy_query(query="doc",shape="ResourceQuery",member="Query")`).
fn accepted_query() -> Value {
    json!({
        "Type": "TAG_FILTERS_1_0",
        "Query": "{\"ResourceTypeFilters\":[\"AWS::AllSupported\"],\"TagFilters\":[]}"
    })
}

/// One request addressing one group.
struct Call {
    /// The operation the request reaches, for the assertion messages.
    operation: &'static str,
    method: &'static str,
    path: String,
    /// The restJson1 payload, and `None` for an operation whose members are all
    /// bound to the URI.
    body: Option<Value>,
}

impl Call {
    fn post(operation: &'static str, path: &str, body: Value) -> Self {
        Self {
            operation,
            method: "POST",
            path: path.to_string(),
            body: Some(body),
        }
    }
}

/// Every operation of this service that addresses exactly one resource group, each
/// addressing `identifier`.
///
/// The catalog is the operations whose model binds a single group identifier —
/// `Group`, the deprecated `GroupName`, or the URI-bound `Arn`
/// (`smithy_query(query="digest")`). Each row carries the other members that
/// operation needs, all of them values this service accepts, so the only thing a row
/// can be refused for is the group it addresses. The three tag operations address
/// the group by its ARN alone, and the deprecated `GroupName` admits no ARN, so each
/// is included only for the identifier forms its member accepts.
fn calls_addressing(identifier: &str) -> Vec<Call> {
    let group = json!(identifier);
    let mut calls = vec![
        Call::post("GetGroup", "/get-group", json!({ "Group": group })),
        Call::post(
            "GetGroupConfiguration",
            "/get-group-configuration",
            json!({ "Group": group }),
        ),
        Call::post(
            "PutGroupConfiguration",
            "/put-group-configuration",
            json!({ "Group": group, "Configuration": [{ "Type": REFUSED_CONFIGURATION_TYPE }] }),
        ),
        Call::post("GetGroupQuery", "/get-group-query", json!({ "Group": group })),
        Call::post(
            "UpdateGroupQuery",
            "/update-group-query",
            json!({ "Group": group, "ResourceQuery": accepted_query() }),
        ),
        Call::post(
            "UpdateGroup",
            "/update-group",
            json!({ "Group": group, "Description": "a description no group takes" }),
        ),
        Call::post("DeleteGroup", "/delete-group", json!({ "Group": group })),
        Call::post(
            "GroupResources",
            "/group-resources",
            json!({ "Group": group, "ResourceArns": [MEMBER] }),
        ),
        Call::post(
            "UngroupResources",
            "/ungroup-resources",
            json!({ "Group": group, "ResourceArns": [MEMBER] }),
        ),
        Call::post(
            "ListGroupResources",
            "/list-group-resources",
            json!({ "Group": group }),
        ),
        Call::post(
            "ListGroupingStatuses",
            "/list-grouping-statuses",
            json!({ "Group": group }),
        ),
        Call::post(
            "StartTagSyncTask",
            "/start-tag-sync-task",
            json!({
                "Group": group,
                "TagKey": "sync",
                "TagValue": "on",
                "RoleArn": ROLE
            }),
        ),
    ];
    if identifier.starts_with("arn:") {
        let tags_path = format!("/resources/{}/tags", pct(identifier));
        calls.push(Call {
            operation: "GetTags",
            method: "GET",
            path: tags_path.clone(),
            body: None,
        });
        calls.push(Call {
            operation: "Tag",
            method: "PUT",
            path: tags_path.clone(),
            body: Some(json!({ "Tags": { "owner": "nobody" } })),
        });
        calls.push(Call {
            operation: "Untag",
            method: "PATCH",
            path: tags_path,
            body: Some(json!({ "Keys": ["owner"] })),
        });
    } else {
        // The deprecated member addresses the same group as `Group` does, so it
        // answers the same not-found: a request naming the group through it cannot
        // be served from a store that holds no such group either.
        calls.push(Call::post(
            "GetGroup (GroupName)",
            "/get-group",
            json!({ "GroupName": group }),
        ));
    }
    calls
}

/// The identifier forms that resolve to no group of the region the request
/// addressed, each WELL-FORMED — one the addressed member's modelled expression
/// accounts for end to end, so what it names is resolved from the store rather than
/// refused before any lookup.
///
/// The rows differ along the FORM of the identifier: a bare name, a name built only
/// from characters the expression admits, the qualified `<name>/<id>` form, and the
/// ARN forms whose account, region, name or qualifying id does not match a stored
/// group's own ARN.
fn unresolved_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("a name nothing answers to", ABSENT.to_string()),
        (
            "a name whose every character the expression admits",
            "present.absent-1_0".to_string(),
        ),
        (
            "a qualified name naming no group",
            format!("{PRESENT}/01jabcdefghijklmnopqrstuvw"),
        ),
        (
            "an ARN for a group that was never created",
            group_arn(HOME, ABSENT),
        ),
        (
            "an ARN naming a stored group in another account",
            format!("arn:aws:resource-groups:{HOME}:111111111111:group/{PRESENT}"),
        ),
        (
            "an ARN naming a stored group in another region",
            group_arn("eu-west-1", PRESENT),
        ),
        (
            "the application form of a stored group's ARN, which carries no such id",
            format!("{}/01jabcdefghijklmnopqrstuvw", group_arn(HOME, PRESENT)),
        ),
    ]
}

/// RULE: an identifier that resolves to no group of the region the request addressed
/// is 404 `NotFoundException` with this service's one fixed sentence, on EVERY
/// operation that addresses one group — whatever success status the operation
/// declares and whichever member carries the identifier.
#[tokio::test]
async fn every_operation_addressing_one_group_answers_not_found_for_an_unresolved_identifier() {
    let emulator = Emulator::new();
    emulator.ok("/groups", &queried_group(PRESENT)).await;

    for (label, identifier) in unresolved_identifiers() {
        for Call {
            operation,
            method,
            path,
            body,
        } in calls_addressing(&identifier)
        {
            let case = format!("{operation} addressed by {label}");
            let (status, answered, error_type) = emulator
                .dispatch_in(HOME, method, &path, body.as_ref())
                .await;
            assert_eq!(
                (status, error_code(&answered)),
                (404, NOT_FOUND_SHAPE),
                "case {case:?}: expected 404 {NOT_FOUND_SHAPE}, got {status} {answered}",
            );
            assert_eq!(
                error_type.as_deref(),
                Some(NOT_FOUND_SHAPE),
                "case {case:?}: expected the error shape in x-amzn-errortype, \
                 got {error_type:?}",
            );
            assert_eq!(
                answered.get("Message").and_then(Value::as_str),
                Some(GROUP_NOT_FOUND),
                "case {case:?}: expected the fixed not-found sentence, got {answered}",
            );
            // The sentence repeats nothing the caller sent, so it cannot leak which
            // identifier was tried back to a caller probing for one.
            assert!(
                !GROUP_NOT_FOUND.contains(identifier.as_str()),
                "case {case:?}: the fixed sentence must not repeat the identifier, \
                 got {GROUP_NOT_FOUND:?}",
            );
        }
    }

    // Nothing was created by the refusals: the one stored group is still the only one.
    let listed = emulator.ok("/groups-list", &json!({})).await;
    assert_eq!(
        identifier_names(&listed),
        vec![PRESENT.to_string()],
        "expected the refusals to have created no group, got {listed}",
    );
}

/// RULE: a refusal for an unresolved identifier writes nothing — the name stays
/// free, and a group later created under it carries only what its create gave it.
#[tokio::test]
async fn a_refusal_for_an_unresolved_identifier_writes_nothing() {
    let emulator = Emulator::new();
    emulator.ok("/groups", &queried_group(PRESENT)).await;

    // Every write this service offers against one group, addressed to a name no
    // group answers to, by name and by the ARN such a group would carry.
    for identifier in [ABSENT.to_string(), group_arn(HOME, ABSENT)] {
        for Call {
            operation,
            method,
            path,
            body,
        } in calls_addressing(&identifier)
        {
            let case = format!("{operation} addressed by {identifier}");
            let (status, answered) = emulator
                .request_in(HOME, method, &path, body.as_ref())
                .await;
            assert_eq!(
                (status, error_code(&answered)),
                (404, NOT_FOUND_SHAPE),
                "case {case:?}: expected 404 {NOT_FOUND_SHAPE}, got {status} {answered}",
            );
        }
    }

    // The name is still free, so the create AWS left room for is served.
    let created = emulator.ok("/groups", &static_group(ABSENT)).await;
    assert_eq!(
        created["Group"]["Name"].as_str(),
        Some(ABSENT),
        "expected the create of the still-free name to be served, got {created}",
    );
    assert!(
        created["Group"].get("Description").is_none(),
        "expected the refused update to have left no description, got {created}",
    );

    // The group carries the configuration its CREATE gave it, in effect and with
    // nothing proposed: the document the refused put carried was never stored.
    let configuration = emulator
        .ok("/get-group-configuration", &json!({ "Group": ABSENT }))
        .await;
    assert_eq!(
        configuration["GroupConfiguration"]["Configuration"],
        json!([{ "Type": CREATED_CONFIGURATION_TYPE }]),
        "expected only the created configuration, got {configuration}",
    );
    assert!(
        configuration["GroupConfiguration"]
            .get("ProposedConfiguration")
            .is_none(),
        "expected the refused put to have proposed nothing, got {configuration}",
    );

    // A group created with a configuration holds no resource query, so the one the
    // refused update carried was not kept either: the query read is a target this
    // operation does not support rather than a stored query.
    let (status, query) = emulator
        .call("/get-group-query", &json!({ "Group": ABSENT }))
        .await;
    assert_eq!(
        (status, error_code(&query)),
        (400, "BadRequestException"),
        "expected the refused query update to have stored no query, got {status} {query}",
    );

    // No membership, no tag and no tag-sync task survived the refusals either.
    let members = emulator
        .ok("/list-group-resources", &json!({ "Group": ABSENT }))
        .await;
    assert_eq!(
        members["Resources"].as_array().map_or(0, Vec::len),
        0,
        "expected the refused grouping to have stored no membership, got {members}",
    );
    let tags = emulator
        .request_in(
            HOME,
            "GET",
            &format!("/resources/{}/tags", pct(&group_arn(HOME, ABSENT))),
            None,
        )
        .await;
    assert_eq!(
        tags.1["Tags"].as_object().map_or(0, serde_json::Map::len),
        0,
        "expected the refused tagging to have stored no tag, got {:?}",
        tags.1,
    );
    let tasks = emulator.ok("/list-tag-sync-tasks", &json!({})).await;
    assert_eq!(
        tasks["TagSyncTasks"].as_array().map_or(0, Vec::len),
        0,
        "expected the refused task start to have stored no task, got {tasks}",
    );

    // And the group that WAS there all along is untouched.
    let present = emulator.ok("/get-group", &json!({ "Group": PRESENT })).await;
    assert_eq!(
        present["Group"]["GroupArn"].as_str(),
        Some(group_arn(HOME, PRESENT).as_str()),
        "expected the stored group to be untouched, got {present}",
    );
}
