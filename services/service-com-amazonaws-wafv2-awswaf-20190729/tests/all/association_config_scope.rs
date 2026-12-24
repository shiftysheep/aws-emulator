// SPDX-License-Identifier: CC0-1.0

//! The `AssociationConfig` a SAVED web ACL may carry, over the wire through this service's
//! own control plane.
//!
//! The rule under test: `AssociationConfig` keys its settings by `AssociatedResourceType`,
//! and a web ACL may only name resource types its own `Scope` covers — the global namespace
//! covers the CloudFront resource type ("for a global resource type, such as a Amazon
//! CloudFront distribution", `Scope`'s own doc) and the regional namespace covers every
//! other value the enum declares. A save naming any other is refused with the modelled
//! `WAFInvalidParameterException` (HTTP 400) whose `Field` is `SCOPE_VALUE` and whose
//! `Parameter` is the `Scope` the request wrote, and NOTHING is written: a refused create
//! leaves no web ACL in `ListWebACLs`, and a refused update leaves the stored document and
//! its `LockToken` exactly as they were.
//!
//! The rows span the whole `AssociatedResourceType` vocabulary in both namespaces, and both
//! maps the setting carries — the body-inspection limit `RequestBody` keys and the challenge
//! SDK injection `ChallengeJavascriptSdkInjection` keys, which "you can configure only for
//! CloudFront distributions, using the `CLOUDFRONT` map key".

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::ASSOCIATED_RESOURCE_TYPE_VALUES;

use crate::web_acl_lifecycle::{visibility, Waf};

/// Every `AssociatedResourceType` the model declares, read from the vocabulary this crate
/// generates from the model rather than copied here, so a value the model gains is a row of
/// this table at once.
const RESOURCE_TYPES: &[&str] = ASSOCIATED_RESOURCE_TYPE_VALUES;

/// The `Scope` a resource type belongs to the namespace of: the CloudFront resource type is
/// the global namespace's one type, and every other type is a regional resource.
fn covering_scope(resource_type: &str) -> &'static str {
    match resource_type {
        "CLOUDFRONT" => "CLOUDFRONT",
        _ => "REGIONAL",
    }
}

/// The `AssociationConfig` one row submits: the body-inspection limit keyed for
/// `resource_type`, or the challenge-SDK injection keyed for it.
fn association_config(resource_type: &str, injection: bool) -> Value {
    if injection {
        return json!({ "ChallengeJavascriptSdkInjection": { resource_type: {} } });
    }
    json!({ "RequestBody": { resource_type: { "DefaultSizeInspectionLimit": "KB_64" } } })
}

/// The web ACLs `ListWebACLs` reports in `scope`, by name.
async fn listed(waf: &Waf, scope: &str) -> Vec<String> {
    let answered = waf
        .ok("ListWebACLs", json!({ "Scope": scope, "Limit": 100 }))
        .await;
    answered["WebACLs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|summary| summary["Name"].as_str().map(str::to_string))
        .collect()
}

/// RULE: a create whose `AssociationConfig` names a resource type its `Scope` does not cover
/// is refused with `WAFInvalidParameterException`, reporting the scope under `SCOPE_VALUE`,
/// and creates nothing; one that names a type the scope covers is created and reads back
/// carrying the setting it was saved with.
#[tokio::test]
async fn a_create_admits_an_association_config_only_in_the_scope_that_covers_its_type() {
    for (row, resource_type) in RESOURCE_TYPES.iter().enumerate() {
        for injection in [false, true] {
            for scope in ["CLOUDFRONT", "REGIONAL"] {
                let waf = Waf::new();
                let name = format!("assoc-config-{row}-{scope}-{injection}");
                let covered = scope == covering_scope(resource_type);
                let admitted = covered;
                let body = json!({
                    "Name": &name,
                    "Scope": scope,
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility(&name),
                    "AssociationConfig": association_config(resource_type, injection),
                });
                let case = format!("{scope}/{resource_type}/injection={injection}");
                if admitted {
                    let created = waf.ok("CreateWebACL", body).await;
                    let id = created["Summary"]["Id"].as_str().unwrap_or_default();
                    assert!(
                        !id.is_empty(),
                        "case {case:?}: expected the created web ACL's id, got {created}"
                    );
                    let read = waf
                        .ok(
                            "GetWebACL",
                            json!({ "Name": &name, "Id": id, "Scope": scope }),
                        )
                        .await;
                    assert_eq!(
                        read["WebACL"]["AssociationConfig"],
                        association_config(resource_type, injection),
                        "case {case:?}: expected the setting read back, got {read}"
                    );
                    continue;
                }
                let (status, answered) = waf.call("CreateWebACL", body).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {answered}"
                );
                assert_eq!(
                    answered["__type"].as_str().unwrap_or_default(),
                    "WAFInvalidParameterException",
                    "case {case:?}: expected WAFInvalidParameterException, got {answered}"
                );
                assert_eq!(
                    (
                        answered["Field"].as_str(),
                        answered["Parameter"].as_str(),
                    ),
                    (Some("SCOPE_VALUE"), Some(scope)),
                    "case {case:?}: expected the scope reported under SCOPE_VALUE, got \
                     {answered}"
                );
                let message = answered["message"].as_str().unwrap_or_default();
                let tail = format!(", field: SCOPE_VALUE, parameter: {scope}");
                assert!(
                    message.starts_with("Error reason: ") && message.ends_with(&tail),
                    "case {case:?}: expected a message ending {tail:?}, got {message:?}"
                );
                // The refused create wrote nothing: no listing shows the name it asked for.
                let names = listed(&waf, scope).await;
                assert!(
                    !names.contains(&name),
                    "case {case:?}: expected no web ACL named {name:?}, got {names:?}"
                );
            }
        }
    }
}

/// RULE: an update makes the same judgement, so it cannot put an entry into a stored web ACL
/// that a create would have refused — and the refused update leaves the stored document and
/// its `LockToken` as they were.
#[tokio::test]
async fn an_update_admits_an_association_config_only_in_the_scope_that_covers_its_type() {
    // The rows span both namespaces, and in each the type its own scope covers (admitted)
    // beside one it does not (refused).
    let rows: &[(&str, &str, bool)] = &[
        ("CLOUDFRONT", "CLOUDFRONT", true),
        ("CLOUDFRONT", "API_GATEWAY", false),
        ("CLOUDFRONT", "APPLICATION_LOAD_BALANCER", false),
        ("REGIONAL", "APPLICATION_LOAD_BALANCER", true),
        ("REGIONAL", "ELB_PROXY", true),
        ("REGIONAL", "CLOUDFRONT", false),
    ];
    for (row, (scope, resource_type, admitted)) in rows.iter().enumerate() {
        let waf = Waf::new();
        let name = format!("assoc-config-update-{row}");
        let case = format!("{scope}/{resource_type}");
        let created = waf
            .ok(
                "CreateWebACL",
                json!({
                    "Name": &name,
                    "Scope": scope,
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility(&name),
                }),
            )
            .await;
        let id = created["Summary"]["Id"].as_str().unwrap_or_default().to_string();
        let lock_token = created["Summary"]["LockToken"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !id.is_empty() && !lock_token.is_empty(),
            "case {case:?}: expected the created web ACL's id and lock token, got {created}"
        );
        let update = json!({
            "Name": &name,
            "Id": &id,
            "Scope": scope,
            "LockToken": &lock_token,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(&name),
            "AssociationConfig": association_config(resource_type, false),
        });
        if *admitted {
            let answered = waf.ok("UpdateWebACL", update).await;
            assert!(
                answered["NextLockToken"]
                    .as_str()
                    .is_some_and(|next| next != lock_token),
                "case {case:?}: expected the update to rotate the lock token, got {answered}"
            );
            continue;
        }
        let (status, answered) = waf.call("UpdateWebACL", update).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered}"
        );
        assert_eq!(
            answered["__type"].as_str().unwrap_or_default(),
            "WAFInvalidParameterException",
            "case {case:?}: expected WAFInvalidParameterException, got {answered}"
        );
        // The refused update wrote nothing: the stored document carries no setting and the
        // lock token it was created with still names the current version.
        let read = waf
            .ok(
                "GetWebACL",
                json!({ "Name": &name, "Id": &id, "Scope": scope }),
            )
            .await;
        assert!(
            read["WebACL"]["AssociationConfig"].is_null(),
            "case {case:?}: expected the stored web ACL to carry no AssociationConfig, got \
             {read}"
        );
        assert_eq!(
            read["LockToken"].as_str(),
            Some(lock_token.as_str()),
            "case {case:?}: expected the lock token to stand at {lock_token:?}, got {read}"
        );
    }
}
