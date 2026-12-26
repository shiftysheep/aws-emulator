// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a DEPRECATED customer managed permission admits.
//!
//! The rule the rows below pin: **the status `UpdatePermission` writes is state the whole
//! permission carries, and while it is `DEPRECATED` the permission takes no new version** —
//! `CreatePermissionVersion` is refused, the permission keeps the default version and the
//! policy document it already had, and restoring the status to `ATTACHABLE` lets a version
//! be written again. Deprecation "prevents new resource share associations"
//! (`UpdatePermission$status`), and a version is a policy only a new association would be
//! governed by, so RAM writes none until the permission is attachable again.
//!
//! The rows vary along what the rule generalises over:
//!
//! * WHICH resource type the permission applies to: four service codes, including one
//!   whose resources' ARNs name no Region;
//! * HOW MANY versions the permission already carries when it is deprecated: one, two and
//!   three;
//! * WHETHER the refused request carries a `clientToken`, which an accepted one echoes;
//! * and the converse: the same write against the same permission once its status is
//!   `ATTACHABLE` again, which is accepted and becomes the default version.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// One row: a permission to deprecate, and how it is set up first.
struct DeprecationCase {
    case: &'static str,
    name: &'static str,
    resource_type: &'static str,
    /// The actions the templates below grant, all of the resource type's own service.
    action: &'static str,
    /// Versions written on top of the create before the permission is deprecated, so a
    /// row deprecates a permission carrying one, two or three versions.
    extra_versions: usize,
    /// The token the refused request carries, if any.
    client_token: Option<&'static str>,
}

/// The rows the rule is driven on.
const DEPRECATION_CASES: &[DeprecationCase] = &[
    DeprecationCase {
        case: "a permission on a document type, deprecated at its first version",
        name: "DeprecatedDocumentReader",
        resource_type: "ssm:Document",
        action: "ssm:GetDocument",
        extra_versions: 0,
        client_token: None,
    },
    DeprecationCase {
        case: "a permission on an address-manager pool, whose resources' ARNs name no Region",
        name: "DeprecatedIpamPoolReader",
        resource_type: "ec2:IpamPool",
        action: "ec2:DescribeIpamPools",
        extra_versions: 1,
        client_token: Some("1b7a6f1e-6f3f-4f53-9a0e-2a9d6f1c8a21"),
    },
    DeprecationCase {
        case: "a permission on a database type, deprecated at its third version",
        name: "DeprecatedDatabaseReader",
        resource_type: "glue:Database",
        action: "glue:GetDatabase",
        extra_versions: 2,
        client_token: None,
    },
    DeprecationCase {
        case: "a permission on a mesh type, with a token on the refused write",
        name: "DeprecatedMeshReader",
        resource_type: "appmesh:Mesh",
        action: "appmesh:DescribeMesh",
        extra_versions: 1,
        client_token: Some("c2f0e5d4-9b3a-4c21-8d57-0f6b2e9c4a13"),
    },
];

async fn create_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermission", Some(body)).await
}

async fn create_permission_version(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermissionversion", Some(body)).await
}

async fn update_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/updatepermission", Some(body)).await
}

async fn get_permission(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "POST",
        "/getpermission",
        Some(&json!({"permissionArn": arn})),
    )
    .await
}

/// The ARN RAM gives a customer managed permission of this account.
fn permission_arn(name: &str) -> String {
    format!("arn:aws:ram:{REGION}:{ACCOUNT}:permission/{name}")
}

/// A policy template granting `action`, in the form a managed permission carries.
fn template(action: &str, suffix: &str) -> String {
    format!(r#"{{"Effect":"ALLOW","Action":["{action}{suffix}"]}}"#)
}

/// A string member of a reported object.
fn text(case: &str, value: &Value, member: &str) -> String {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} member, got {value:?}"))
        .to_string()
}

/// The `permission` detail a read reported, with its own `version` and `permission`
/// document.
async fn read_detail(router: &MultiServiceRouter, case: &str, arn: &str) -> (String, String) {
    let (status, read) = get_permission(router, arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading {arn:?} expected 200, got {status} with {read:?}"
    );
    let detail = read
        .get("permission")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the read reported no permission, got {read:?}"));
    (
        text(case, &detail, "version"),
        text(case, &detail, "permission"),
    )
}

/// Create the row's permission and write its extra versions, answering the ARN and the
/// document its default version carries.
async fn seeded_permission(router: &MultiServiceRouter, row: &DeprecationCase) -> (String, String) {
    let case = row.case;
    let first = template(row.action, "");
    let (status, created) = create_permission(
        router,
        &json!({
            "name": row.name,
            "resourceType": row.resource_type,
            "policyTemplate": first,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating the permission expected 200, got {status} with {created:?}"
    );
    let arn = permission_arn(row.name);

    let mut latest = first;
    for step in 0..row.extra_versions {
        latest = template(row.action, &"*".repeat(step + 1));
        let (status, written) = create_permission_version(
            router,
            &json!({"permissionArn": arn, "policyTemplate": latest}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: version {} of an attachable permission expected 200, got {status} \
             with {written:?}",
            step + 2
        );
    }
    (arn, latest)
}

#[tokio::test]
async fn a_deprecated_permission_takes_no_new_version() {
    let router = emulator();

    for row in DEPRECATION_CASES {
        let case = row.case;
        let (arn, latest) = seeded_permission(&router, row).await;
        let before = read_detail(&router, case, &arn).await;
        assert_eq!(
            before.1, latest,
            "case {case:?}: the default version must carry the document last written, got {:?}",
            before.1
        );

        let (status, deprecated) =
            update_permission(&router, &json!({"permissionArn": arn, "status": "DEPRECATED"})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: deprecating the permission expected 200, got {status} with \
             {deprecated:?}"
        );
        assert_eq!(
            text(case, &deprecated, "permissionStatus"),
            "DEPRECATED",
            "case {case:?}: the update must report the status it wrote, got {deprecated:?}"
        );

        let mut request = json!({
            "permissionArn": arn,
            "policyTemplate": template(row.action, "s"),
        });
        if let Some(token) = row.client_token {
            request["clientToken"] = json!(token);
        }
        let (status, refused) = create_permission_version(&router, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a version of a deprecated permission expected 400, got {status} with \
             {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "OperationNotPermittedException",
            "case {case:?}: expected the not-permitted refusal, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            format!("Cannot create a new version for deprecated permission {arn}."),
            "case {case:?}: the refusal is worded as RAM words it, got {refused:?}"
        );
        assert!(
            refused.get("permission").is_none() && refused.get("clientToken").is_none(),
            "case {case:?}: a refused write reports no permission and no token, got {refused:?}"
        );

        // The refusal wrote nothing: the permission still reports the version and the
        // document it carried before the call.
        let after = read_detail(&router, case, &arn).await;
        assert_eq!(
            after, before,
            "case {case:?}: the refused write must leave the default version alone, expected \
             {before:?}, got {after:?}"
        );
    }
}

#[tokio::test]
async fn restoring_a_permission_lets_the_same_version_be_written() {
    let router = emulator();

    for row in DEPRECATION_CASES {
        let case = row.case;
        let (arn, _) = seeded_permission(&router, row).await;
        let (before, _) = read_detail(&router, case, &arn).await;

        for status_value in ["DEPRECATED", "ATTACHABLE"] {
            let (status, updated) = update_permission(
                &router,
                &json!({"permissionArn": arn, "status": status_value}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}/{status_value}: the status write expected 200, got {status} with \
                 {updated:?}"
            );
        }

        // The very request the deprecated permission refused, now that it is attachable
        // again: accepted, and the version it wrote is the permission's default.
        let document = template(row.action, "s");
        let (status, written) = create_permission_version(
            &router,
            &json!({"permissionArn": arn, "policyTemplate": document}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the same write on a restored permission expected 200, got {status} \
             with {written:?}"
        );
        let expected_version = (before
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("case {case:?}: expected a numeric version, got {before:?}"))
            + 1)
        .to_string();
        assert_eq!(
            read_detail(&router, case, &arn).await,
            (expected_version.clone(), document.clone()),
            "case {case:?}: expected version {expected_version:?} carrying the document just \
             written"
        );
    }
}

#[tokio::test]
async fn an_attachable_permission_is_unaffected_by_another_being_deprecated() {
    let router = emulator();
    let case = "a neighbouring permission";

    let (deprecated_arn, _) = seeded_permission(&router, &DEPRECATION_CASES[0]).await;
    let (neighbour_arn, neighbour_document) =
        seeded_permission(&router, &DEPRECATION_CASES[1]).await;

    let (status, _) = update_permission(
        &router,
        &json!({"permissionArn": deprecated_arn, "status": "DEPRECATED"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: deprecating the first permission expected 200, got {status}"
    );

    let (version, document) = read_detail(&router, case, &neighbour_arn).await;
    assert_eq!(
        document, neighbour_document,
        "case {case:?}: the neighbour keeps its own document, got {document:?}"
    );
    let next = template(DEPRECATION_CASES[1].action, "s");
    let (status, written) = create_permission_version(
        &router,
        &json!({"permissionArn": neighbour_arn, "policyTemplate": next}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a version of the attachable neighbour expected 200, got {status} with \
         {written:?}"
    );
    let expected_version = (version
        .parse::<u32>()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a numeric version, got {version:?}"))
        + 1)
    .to_string();
    assert_eq!(
        read_detail(&router, case, &neighbour_arn).await,
        (expected_version.clone(), next),
        "case {case:?}: expected version {expected_version:?} on the neighbour"
    );
}
