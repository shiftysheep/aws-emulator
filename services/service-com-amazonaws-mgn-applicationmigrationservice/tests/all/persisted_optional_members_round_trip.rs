// SPDX-License-Identifier: CC0-1.0

//! Persisted OPTIONAL members survive every later projection of the resource they are on.
//!
//! The rule this suite pins: a member a write persisted on a resource is reported by every
//! later projection of that resource — the authoritative read, the answer of a partial update
//! that names nothing of it, and the item for it in each page of a listing — unchanged until
//! another write changes it. It holds for the members that are OPTIONAL on the wire just as it
//! does for the required ones: optional means a request need not carry it, not that a response
//! may drop it.
//!
//! Two resources carry the rule here, one per kind of projection:
//!
//! * a network migration definition, whose optional settings (`targetDeployment`,
//!   `vpcProvisioningStrategy`, `definitionType`, `scopeTags`, `sourceConfigurations`,
//!   `cidrMappings`) must come back out of state on `GetNetworkMigrationDefinition` and in the
//!   answer of an `UpdateNetworkMigrationDefinition` that mentions none of them — the
//!   partial-update contract is that an unmentioned member is left as it is, so the 200 body is
//!   the whole definition rather than the few members the request named;
//! * remote source actions, whose `timeoutSeconds` (and description and operating system) must
//!   come back on the item each page of `ListRemoteSourceActions` holds for it, selected by its
//!   own ARN, so a caller paging the actions to audit their configuration reads the
//!   configuration each one was written with rather than a stream of blanks.
//!
//! The rows span what the rule generalises over: which optional members the create names, how
//! many it names, their type (enum, string, map, list of structures), and — for the listing —
//! the page size the pages are cut at, so an item is read both alone in its page and beside
//! others.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the service's state back
//! only through the service's own operations. The harness (`Mgn`, the account constant) is the
//! one `application_lifecycle.rs` defines; `MANAGED_PREFIX` is
//! `remote_source_action_parameter_prefix.rs`'s.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;

/// The modelled `http.uri` of the network-migration operations under test, without the leading
/// slash the harness adds
/// (`smithy_query(query="operation",operation="CreateNetworkMigrationDefinition")`).
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const GET_DEFINITION: &str = "network-migration/GetNetworkMigrationDefinition";
const UPDATE_DEFINITION: &str = "network-migration/UpdateNetworkMigrationDefinition";

/// Every member of the model's `NetworkMigrationDefinition` structure — the output shape the
/// create, the read and the update all answer with
/// (`smithy_query(query="shape",shape="NetworkMigrationDefinition")`).
const DEFINITION_MEMBERS: [&str; 15] = [
    "arn",
    "networkMigrationDefinitionID",
    "name",
    "description",
    "sourceConfigurations",
    "definitionType",
    "targetS3Configuration",
    "targetNetwork",
    "targetDeployment",
    "vpcProvisioningStrategy",
    "cidrMappings",
    "createdAt",
    "updatedAt",
    "tags",
    "scopeTags",
];

/// The values the model declares for `targetDeployment`
/// (`smithy_query(query="shape",shape="TargetDeployment")`: `SINGLE_ACCOUNT` |
/// `MULTI_ACCOUNT`). A definition is migrated into one account or several either way, so the
/// member a projection reports is always one of these — which one a create that named none
/// leaves is `network_migration_definition_target_deployment.rs`'s rule.
const TARGET_DEPLOYMENT_VALUES: [&str; 2] = ["SINGLE_ACCOUNT", "MULTI_ACCOUNT"];

/// A create request carrying the required members only, plus `extra` merged over it.
fn create_definition_request(name: &str, extra: &Value) -> Value {
    let mut request = json!({
        "name": name,
        "targetS3Configuration": {"s3Bucket": "migration-artifacts", "s3BucketOwner": EMULATOR_ACCOUNT},
        "targetNetwork": {"topology": "ISOLATED_VPC", "inboundCidr": "10.0.0.0/16"},
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        request[member] = value.clone();
    }
    request
}

fn definition_id(record: &Value) -> String {
    record["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("no networkMigrationDefinitionID in {record:?}"))
        .to_string()
}

/// The class a create spans: no optional member at all, and each combination of the optional
/// settings a definition carries — an enum, a string, a map and a list of structures — with
/// both modelled deployment targets among them.
///
/// `cidrMappings` rides with `vpcProvisioningStrategy: USE_EXISTING`, which is the only
/// strategy the model documents it for.
fn definition_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "no optional member at all",
            json!({}),
        ),
        (
            "a deployment target, a description and scope tags",
            json!({
                "targetDeployment": "SINGLE_ACCOUNT",
                "description": "the description the definition was created with",
                "scopeTags": {"tier": "network"},
            }),
        ),
        (
            "the other deployment target, existing VPCs, CIDR mappings and a definition type",
            json!({
                "targetDeployment": "MULTI_ACCOUNT",
                "definitionType": "NEW_NETWORK",
                "vpcProvisioningStrategy": "USE_EXISTING",
                "cidrMappings": [
                    {"originalCidr": "10.0.0.0/16", "updatedCidr": "10.8.0.0/16"},
                    {"originalCidr": "192.168.0.0/16", "updatedCidr": "172.16.0.0/16"},
                ],
            }),
        ),
        (
            "source configurations, tags and a deployment target",
            json!({
                "targetDeployment": "SINGLE_ACCOUNT",
                "definitionType": "MIGRATION",
                "sourceConfigurations": [{
                    "sourceEnvironment": "VSPHERE",
                    "sourceS3Configuration": {
                        "s3Bucket": "source-inventory",
                        "s3BucketOwner": EMULATOR_ACCOUNT,
                        "s3Key": "inventory/vsphere.json",
                    },
                }],
                "tags": {"env": "prod"},
            }),
        ),
    ]
}

/// Every optional member a create persisted is reported by the read, by the answer of a partial
/// update that names none of them, and by the read after that update.
#[tokio::test]
async fn a_partial_update_answers_every_member_the_definition_holds() {
    for (case, extra) in definition_cases() {
        // One emulator per row: the create is `@idempotent`, so two rows whose members agreed
        // would share one record.
        let mgn = Mgn::new();

        let (status, created) = mgn
            .call(
                CREATE_DEFINITION,
                &create_definition_request("persisted-members-plan", &extra),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
             {created:?}"
        );
        let id = definition_id(&created);

        // What the definition HOLDS, read through the authoritative read.
        let (status, before) = mgn
            .call(GET_DEFINITION, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkMigrationDefinition expected 200, got {status} with \
             {before:?}"
        );
        // Every optional setting the request named is on the record the read reports.
        for (member, value) in extra.as_object().expect("an object of extra members") {
            assert_eq!(
                before.get(member),
                Some(value),
                "case {case:?}: the read must report {member} as the create stored it, got {:?}",
                before.get(member)
            );
        }
        // A definition is migrated into one account or several either way, so the member is on
        // the record whether or not the request named it.
        let deployment = before["targetDeployment"].as_str();
        assert!(
            deployment.is_some_and(|named| TARGET_DEPLOYMENT_VALUES.contains(&named)),
            "case {case:?}: the read must report a modelled targetDeployment, got {:?}",
            before["targetDeployment"]
        );

        // A partial update naming ONE member: every other member is left as it is, and the 200
        // body is the whole definition rather than the member the request carried.
        let edited_description = "the description a partial update left";
        let (status, updated) = mgn
            .call(
                UPDATE_DEFINITION,
                &json!({
                    "networkMigrationDefinitionID": id,
                    "description": edited_description,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateNetworkMigrationDefinition expected 200, got {status} with \
             {updated:?}"
        );
        assert_eq!(
            updated["description"].as_str(),
            Some(edited_description),
            "case {case:?}: the update must report the description it set, got {:?}",
            updated["description"]
        );

        let (status, after) = mgn
            .call(GET_DEFINITION, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read after the update expected 200, got {status} with {after:?}"
        );

        // `description` is what this update changed and `updatedAt` is when it changed it;
        // every other member of the shape — present or absent — is reported exactly as the
        // definition already held it, by the update's own answer and by the read after it.
        for member in DEFINITION_MEMBERS
            .into_iter()
            .filter(|member| !["description", "updatedAt"].contains(member))
        {
            for (where_from, record) in [("the update", &updated), ("the read after it", &after)] {
                assert_eq!(
                    record.get(member).cloned(),
                    before.get(member).cloned(),
                    "case {case:?}: {where_from} must report {member} as the definition holds it \
                     ({:?}), got {:?}",
                    before.get(member),
                    record.get(member)
                );
            }
        }
    }
}

/// The members of the model's `RemoteSourceAction` structure a write supplies — the ones a
/// listing must carry back out of state
/// (`smithy_query(query="shape",shape="RemoteSourceAction")`; `tags` is the tag API's
/// container rather than a write member, and is asserted on its own below).
const REMOTE_SOURCE_ACTION_MEMBERS: [&str; 6] = [
    "remoteSourceActionID",
    "arn",
    "name",
    "description",
    "ssmParameterName",
    "timeoutSeconds",
];

/// The published bounds of `timeoutSeconds`
/// (`smithy_query(query="shape",shape="RemoteSourceActionTimeoutSeconds")`: `@range` 60..5400).
const TIMEOUT_SECONDS_RANGE: std::ops::RangeInclusive<i64> = 60..=5400;

fn remote_source_action_arn(action: &Value) -> String {
    action["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("no arn in {action:?}"))
        .to_string()
}

/// The class the listed actions span: the script timeout at each published end of its range, a
/// value between them and none named at all (the action still runs under the service's own
/// limit), beside differing descriptions and operating systems.
fn remote_source_action_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the lower end of the timeout range, with a description",
            json!({
                "name": "lower-end-action",
                "description": "runs at the shortest script timeout",
                "ssmParameterName": format!("{MANAGED_PREFIX}lower-end"),
                "timeoutSeconds": 60,
                "operatingSystem": "linux",
            }),
        ),
        (
            "a timeout between the ends",
            json!({
                "name": "mid-range-action",
                "ssmParameterName": format!("{MANAGED_PREFIX}mid-range"),
                "timeoutSeconds": 1800,
                "operatingSystem": "windows",
            }),
        ),
        (
            "the upper end of the timeout range",
            json!({
                "name": "upper-end-action",
                "description": "runs at the longest script timeout",
                "ssmParameterName": format!("{MANAGED_PREFIX}upper-end"),
                "timeoutSeconds": 5400,
            }),
        ),
        (
            "no timeout named — the action runs under the service's own limit",
            json!({
                "name": "default-timeout-action",
                "ssmParameterName": format!("{MANAGED_PREFIX}default-timeout"),
            }),
        ),
    ]
}

/// Each page of the listing reports, for the action its ARN selects, every member the create
/// persisted on it — the script timeout included, whether the create named one or the service
/// established it.
#[tokio::test]
async fn each_page_of_the_listing_reports_every_member_the_action_holds() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // The record each create answered, by the ARN it minted: what the listing's item for that
    // ARN must report.
    let mut created_by_arn: BTreeMap<String, (&str, Value)> = BTreeMap::new();
    for (case, request) in remote_source_action_cases() {
        let (status, created) = mgn.call("CreateRemoteSourceAction", &request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateRemoteSourceAction expected 201, got {status} with {created:?}"
        );
        let timeout = created["timeoutSeconds"].as_i64();
        assert!(
            timeout.is_some_and(|seconds| TIMEOUT_SECONDS_RANGE.contains(&seconds)),
            "case {case:?}: the create must report a timeoutSeconds inside {TIMEOUT_SECONDS_RANGE:?}, \
             got {:?}",
            created["timeoutSeconds"]
        );
        created_by_arn.insert(remote_source_action_arn(&created), (case, created));
    }

    // Page sizes that cut the actions into one item per page, into pages of several, and into
    // one page holding them all.
    for page_size in [1usize, 3, created_by_arn.len()] {
        let mut listed_by_arn: BTreeMap<String, Value> = BTreeMap::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({"maxResults": page_size});
            if let Some(token) = token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let (status, page) = mgn.call("ListRemoteSourceActions", &request).await;
            assert_eq!(
                status, 200,
                "page size {page_size}: ListRemoteSourceActions expected 200, got {status} with \
                 {page:?}"
            );
            for item in page["items"].as_array().cloned().unwrap_or_default() {
                listed_by_arn.insert(remote_source_action_arn(&item), item);
            }
            token = page["nextToken"].as_str().map(ToString::to_string);
            if token.is_none() {
                break;
            }
        }

        assert_eq!(
            listed_by_arn.keys().collect::<Vec<_>>(),
            created_by_arn.keys().collect::<Vec<_>>(),
            "page size {page_size}: the pages must report every created action exactly once"
        );
        for (arn, (case, created)) in &created_by_arn {
            let listed = &listed_by_arn[arn];
            for member in REMOTE_SOURCE_ACTION_MEMBERS {
                assert_eq!(
                    listed.get(member).cloned(),
                    created.get(member).cloned(),
                    "page size {page_size}, case {case:?}: the item for {arn} must report \
                     {member} as the action holds it ({:?}), got {:?}",
                    created.get(member),
                    listed.get(member)
                );
            }
            // `operatingSystem` is reported in the output member's narrower type, so it is the
            // created record's member — present or absent — that the item must carry.
            assert_eq!(
                listed.get("operatingSystem").cloned(),
                created.get("operatingSystem").cloned(),
                "page size {page_size}, case {case:?}: the item for {arn} must report \
                 operatingSystem as the action holds it, got {:?}",
                listed.get("operatingSystem")
            );
            // `tags` is the action's tag container: present on a listed record whether or not
            // the action carries entries.
            assert!(
                listed["tags"].is_object(),
                "page size {page_size}, case {case:?}: the item for {arn} must carry the tag \
                 container, got {:?}",
                listed["tags"]
            );
        }
    }
}
