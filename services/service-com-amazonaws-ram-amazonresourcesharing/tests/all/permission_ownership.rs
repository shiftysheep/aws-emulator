// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the owner every managed-permission projection reports.
//!
//! The rule the rows below pin: every projection of a managed permission reports
//! `resourceOwner`, valued `SELF` when the account that owns the permission is the
//! calling account and `OTHER-ACCOUNTS` when another account owns it and shares it in
//! (`ResourceSharePermissionSummary$resourceOwner` and
//! `ResourceSharePermissionDetail$resourceOwner`, from
//! `smithy_query(query="shape",shape="ResourceSharePermissionSummary")`). The owner of
//! a permission is the account its ARN names, which is the same source the
//! `resourceOwner` FILTER of a permission read selects on, so a filtered read never
//! reports a permission under an owner it was not asked for.
//!
//! So the rows vary along what the rule generalises over: the OPERATION — every one
//! that projects a permission summary (`CreatePermission`, `ListPermissions`,
//! `ListPermissionVersions`, `ListResourceSharePermissions`) and every one that
//! projects a permission detail (`GetPermission`, `CreatePermissionVersion`) — crossed
//! with the OWNING ACCOUNT: a customer managed permission this account created, the
//! library Amazon Web Services publishes (whose ARN names no account of a caller's) and
//! a customer managed permission another account owns.
//!
//! EVERY projection carries the member, so a PAGED read carries it on every entry of
//! every page: the last rows walk a permission listing to exhaustion at several page
//! sizes and under each filter that narrows it, because a page is the only form in which
//! most callers ever see a permission summary.
//!
//! And the member does not depend on how a listing was narrowed, so the rows also span
//! every value the `permissionType` filter admits
//! ([`PERMISSION_TYPE_FILTER_NAMES`], the one catalogue this service filters against):
//! each value reports the owner of every permission it keeps.
//!
//! The last rows span the ONE input the rule reads — the account field of the
//! permission's ARN — including accounts that differ from the calling one in a single
//! digit at either end, so an ownership decided by a loose comparison fails there.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_ram_amazonresourcesharing::state::{
    aws_managed_permission_arn, PermissionRecord, PermissionVersionRecord, AWS_MANAGED_PERMISSIONS,
    FIRST_PERMISSION_VERSION, PERMISSION_FEATURE_SET_STANDARD, PERMISSION_STATUS_ATTACHABLE,
    PERMISSION_TYPE_AWS_MANAGED, PERMISSION_TYPE_CUSTOMER_MANAGED, PERMISSION_TYPE_FILTER_ALL,
    PERMISSION_TYPE_FILTER_AWS, PERMISSION_TYPE_FILTER_LOCAL, PERMISSION_TYPE_FILTER_NAMES,
    RESOURCE_OWNER_OTHER_ACCOUNTS, RESOURCE_OWNER_SELF,
};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// An account other than the one every request below is signed for, so a row can carry
/// a permission owned elsewhere.
const FOREIGN_ACCOUNT: &str = "111122223333";

/// The resource type the share-scoped row attaches a permission of, and a resource of
/// it: `ListResourceTypes` publishes the type, so a share of one is governed by the
/// permission the AWS managed catalog publishes as its default until a permission
/// attached by name stands in for it.
const COMPONENT_TYPE: &str = "imagebuilder:Component";
const COMPONENT_ACTION: &str = "imagebuilder:GetComponent";

/// A second resource type a customer managed permission can be created for, and an
/// action it supports, so a paged row can narrow a listing to one resource type that is
/// not the one every other row uses (`ListResourceTypes` publishes both).
const PARAMETER_TYPE: &str = "ssm:Parameter";
const PARAMETER_ACTION: &str = "ssm:GetParameter";

/// The most pages a listing walk below reads before it is called broken. The store it
/// reads is bounded — the published library plus the permissions the case created — so
/// even a walk one entry at a time ends well inside this; the cap only keeps a
/// regression from looping forever.
const MAX_PAGES: usize = 1_000;

/// The member under test.
const OWNER_MEMBER: &str = "resourceOwner";

async fn create_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermission", Some(body)).await
}

async fn create_permission_version(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermissionversion", Some(body)).await
}

async fn list_permissions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissions", Some(body)).await
}

async fn list_permission_versions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissionversions", Some(body)).await
}

async fn list_share_permissions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listresourcesharepermissions", Some(body)).await
}

async fn get_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/getpermission", Some(body)).await
}

async fn attach_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(
        router,
        "POST",
        "/associateresourcesharepermission",
        Some(body),
    )
    .await
}

/// A call that must answer 200, with the body it answered.
fn ok(case: &str, (status, body): (u16, Value)) -> Value {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body:?}"
    );
    body
}

/// A policy template allowing `action`, as every permission write takes one.
fn policy_template(action: &str) -> String {
    json!({"Effect": "ALLOW", "Action": [action]}).to_string()
}

/// The permissions a response projected: the `permissions` list of a read, or the
/// single `permission` a create or a detail read reported.
fn projected(case: &str, body: &Value) -> Vec<Value> {
    if let Some(list) = body.get("permissions").and_then(Value::as_array) {
        return list.clone();
    }
    body.get("permission")
        .cloned()
        .map(|permission| vec![permission])
        .unwrap_or_else(|| panic!("case {case:?}: response projected no permission, got {body:?}"))
}

/// The ARN of a projected permission.
fn arn_of_permission(case: &str, permission: &Value) -> String {
    permission
        .get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: a projection carried no arn, got {permission:?}"))
        .to_string()
}

/// The account field of an ARN: the fifth colon-separated field.
fn account_of(case: &str, arn: &str) -> String {
    arn.split(':')
        .nth(4)
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} is not an ARN"))
        .to_string()
}

/// The owner a projection of the permission `arn` names must report, worked out from
/// the ARN rather than from the handler: the calling account owns it, or somebody else
/// does.
fn expected_owner(case: &str, arn: &str) -> &'static str {
    if account_of(case, arn) == ACCOUNT {
        RESOURCE_OWNER_SELF
    } else {
        RESOURCE_OWNER_OTHER_ACCOUNTS
    }
}

/// Assert every permission `body` projects reports the owner of the account its ARN
/// names, and answer the `(arn, owner)` pairs it reported.
fn assert_owners(case: &str, body: &Value) -> Vec<(String, String)> {
    let projections = projected(case, body);
    assert!(
        !projections.is_empty(),
        "case {case:?}: expected at least one projected permission, got {body:?}"
    );
    projections
        .iter()
        .map(|permission| {
            let arn = arn_of_permission(case, permission);
            let reported = permission
                .get(OWNER_MEMBER)
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: {arn} was projected with no {OWNER_MEMBER} member, got \
                         {permission:?}"
                    )
                });
            assert_eq!(
                reported,
                expected_owner(case, &arn),
                "case {case:?}: expected {OWNER_MEMBER} {:?} for {arn}, got {reported:?}",
                expected_owner(case, &arn)
            );
            (arn, reported.to_string())
        })
        .collect()
}

/// Mint a customer managed permission in the calling account and answer its ARN.
async fn mint(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    resource_type: &str,
    action: &str,
) -> String {
    let minted = ok(
        case,
        create_permission(
            router,
            &json!({
                "name": name,
                "resourceType": resource_type,
                "policyTemplate": policy_template(action),
            }),
        )
        .await,
    );
    arn_of_permission(case, &projected(case, &minted)[0])
}

/// Walk EVERY page of one permission listing, asserting each page reports the owner of
/// each permission it carries, and answer the `(arn, owner)` pairs of the whole walk.
///
/// The walk follows `nextToken` exactly as a caller does: the member under test has to
/// be on every entry of every page, not only on the entries of the first one.
async fn walk_pages(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
) -> Vec<(String, String)> {
    let mut collected: Vec<(String, String)> = Vec::new();
    let mut next_token: Option<String> = None;
    for page in 0..MAX_PAGES {
        let mut body = request.clone();
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
        let case = format!("{case}, page {page}");
        let answered = ok(&case, list_permissions(router, &body).await);
        collected.extend(assert_owners(&case, &answered));
        match answered.get("nextToken").and_then(Value::as_str) {
            Some(token) => next_token = Some(token.to_string()),
            None => return collected,
        }
    }
    panic!("case {case:?}: the listing did not end within {MAX_PAGES} pages")
}

/// A customer managed permission another account owns and shares in, written straight
/// into the store: no operation of this service mints one, because every create mints a
/// permission in the calling account, and the second value the owner enum admits is
/// exactly the permission a read of this store must report under it.
fn store_foreign_permission(engine: &engine::InMemoryEngine, name: &str) -> String {
    store_permission_owned_by(engine, FOREIGN_ACCOUNT, name)
}

/// A customer managed permission the account `account` owns, written straight into the
/// store, and its ARN.
///
/// The account field of the ARN is the one input the rule reads, so a case varies it
/// here rather than varying anything else about the permission.
fn store_permission_owned_by(
    engine: &engine::InMemoryEngine,
    account: &str,
    name: &str,
) -> String {
    // The ARN form a customer managed permission carries, with `account` in its
    // account field (`arn:<partition>:ram:<region>:<account>:permission/<name>`).
    let arn = format!("arn:aws:ram:{REGION}:{account}:permission/{name}");
    let state = store(engine);
    let mut locked = state.lock();
    locked.permissions.insert(
        arn.clone(),
        PermissionRecord {
            arn: arn.clone(),
            name: name.to_string(),
            resource_type: COMPONENT_TYPE.to_string(),
            permission_type: PERMISSION_TYPE_CUSTOMER_MANAGED.to_string(),
            feature_set: PERMISSION_FEATURE_SET_STANDARD.to_string(),
            default_version: FIRST_PERMISSION_VERSION,
            versions: BTreeMap::from([(
                FIRST_PERMISSION_VERSION,
                PermissionVersionRecord {
                    version: FIRST_PERMISSION_VERSION,
                    policy_template: policy_template(COMPONENT_ACTION),
                    status: PERMISSION_STATUS_ATTACHABLE.to_string(),
                    ..PermissionVersionRecord::default()
                },
            )]),
            ..PermissionRecord::default()
        },
    );
    arn
}

#[tokio::test]
async fn every_permission_projection_reports_the_account_that_owns_the_permission() {
    let (router, engine) = emulator_with_engine();

    // The three populations the rows span: one permission this account created, one the
    // library Amazon Web Services publishes, and one another account owns.
    let own = mint(
        &router,
        "CreatePermission",
        "OwnershipProbe",
        COMPONENT_TYPE,
        COMPONENT_ACTION,
    )
    .await;
    let published = aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name);
    let foreign = store_foreign_permission(&engine, "SharedInProbe");

    // A share of a subnet, so the share-scoped read projects the permission the catalog
    // publishes as that type's default, with the created permission attached beside it:
    // one read over permissions of both owners.
    let share = create_ok(
        &router,
        "a share to read the permissions of",
        &json!({"name": "ownership-probe-share", "resourceArns": [LOCAL_RESOURCE]}),
    )
    .await;
    let share_arn = arn_of("a share to read the permissions of", &share);
    ok(
        "attach the created permission to the share",
        attach_permission(
            &router,
            &json!({"resourceShareArn": share_arn, "permissionArn": own.clone()}),
        )
        .await,
    );

    // One row per operation that projects a permission, each covering the owners it can
    // reach: a create reports what it minted, the unfiltered list reports all three
    // populations, each filtered list reports one of them, a version list and a detail
    // read report the permission they name.
    let rows: Vec<(&str, Value)> = vec![
        (
            "CreatePermission reports the permission it minted",
            ok(
                "CreatePermission reports the permission it minted",
                create_permission(
                    &router,
                    &json!({
                        "name": "OwnershipProbeTwo",
                        "resourceType": COMPONENT_TYPE,
                        "policyTemplate": policy_template(COMPONENT_ACTION),
                    }),
                )
                .await,
            ),
        ),
        (
            "ListPermissions over the whole store",
            ok(
                "ListPermissions over the whole store",
                list_permissions(&router, &json!({"maxResults": 500})).await,
            ),
        ),
        (
            "ListPermissions filtered to the customer managed permissions",
            ok(
                "ListPermissions filtered to the customer managed permissions",
                list_permissions(&router, &json!({"permissionType": "CUSTOMER_MANAGED"})).await,
            ),
        ),
        (
            "ListPermissions filtered to the AWS managed library",
            ok(
                "ListPermissions filtered to the AWS managed library",
                list_permissions(&router, &json!({"permissionType": "AWS_MANAGED"})).await,
            ),
        ),
        (
            "ListPermissionVersions of the created permission",
            ok(
                "ListPermissionVersions of the created permission",
                list_permission_versions(&router, &json!({"permissionArn": own.clone()})).await,
            ),
        ),
        (
            "ListPermissionVersions of a published permission",
            ok(
                "ListPermissionVersions of a published permission",
                list_permission_versions(&router, &json!({"permissionArn": published.clone()}))
                    .await,
            ),
        ),
        (
            "ListPermissionVersions of a permission owned elsewhere",
            ok(
                "ListPermissionVersions of a permission owned elsewhere",
                list_permission_versions(&router, &json!({"permissionArn": foreign.clone()})).await,
            ),
        ),
        (
            "ListResourceSharePermissions of a share",
            ok(
                "ListResourceSharePermissions of a share",
                list_share_permissions(&router, &json!({"resourceShareArn": share_arn})).await,
            ),
        ),
        (
            "GetPermission of the created permission",
            ok(
                "GetPermission of the created permission",
                get_permission(&router, &json!({"permissionArn": own.clone()})).await,
            ),
        ),
        (
            "GetPermission of a published permission",
            ok(
                "GetPermission of a published permission",
                get_permission(&router, &json!({"permissionArn": published.clone()})).await,
            ),
        ),
        (
            "GetPermission of a permission owned elsewhere",
            ok(
                "GetPermission of a permission owned elsewhere",
                get_permission(&router, &json!({"permissionArn": foreign.clone()})).await,
            ),
        ),
        (
            "CreatePermissionVersion of the created permission",
            ok(
                "CreatePermissionVersion of the created permission",
                create_permission_version(
                    &router,
                    &json!({
                        "permissionArn": own.clone(),
                        "policyTemplate": policy_template("imagebuilder:ListComponents"),
                    }),
                )
                .await,
            ),
        ),
    ];

    // Every row's projections carry the owner of the account their ARN names, and the
    // three populations are all covered by the rows taken together.
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (case, body) in rows {
        for (arn, owner) in assert_owners(case, &body) {
            seen.insert(arn, owner);
        }
    }
    for (probe, expected) in [
        (&own, RESOURCE_OWNER_SELF),
        (&published, RESOURCE_OWNER_OTHER_ACCOUNTS),
        (&foreign, RESOURCE_OWNER_OTHER_ACCOUNTS),
    ] {
        assert_eq!(
            seen.get(probe).map(String::as_str),
            Some(expected),
            "case {probe:?}: expected the rows to report {OWNER_MEMBER} {expected}, got {:?}",
            seen.get(probe)
        );
    }
}

#[tokio::test]
async fn a_filtered_read_reports_every_permission_under_the_owner_it_asked_for() {
    let (router, engine) = emulator_with_engine();

    let own = mint(
        &router,
        "the owner filter",
        "FilterProbe",
        COMPONENT_TYPE,
        COMPONENT_ACTION,
    )
    .await;
    let foreign = store_foreign_permission(&engine, "FilterSharedInProbe");
    let published = aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name);

    // One row per value the owner enum admits, plus the read that names none: the value
    // a summary REPORTS and the value the filter SELECTS on are the one ownership, so a
    // filtered page carries only permissions reporting the owner it asked for.
    for (case, request, expected) in [
        (
            "resourceOwner SELF keeps the permissions this account owns",
            json!({"resourceOwner": RESOURCE_OWNER_SELF, "maxResults": 500}),
            Some(RESOURCE_OWNER_SELF),
        ),
        (
            "resourceOwner OTHER-ACCOUNTS keeps the permissions shared in",
            json!({"resourceOwner": RESOURCE_OWNER_OTHER_ACCOUNTS, "maxResults": 500}),
            Some(RESOURCE_OWNER_OTHER_ACCOUNTS),
        ),
        (
            "no owner named keeps both populations",
            json!({"maxResults": 500}),
            None,
        ),
    ] {
        let listed = assert_owners(case, &ok(case, list_permissions(&router, &request).await));
        if let Some(expected) = expected {
            for (arn, owner) in &listed {
                assert_eq!(
                    owner, expected,
                    "case {case:?}: {arn} was reported under {owner}, not the {expected} the \
                     filter asked for"
                );
            }
        }
        // And the probes land on the side of the filter their ARNs put them on.
        for probe in [&own, &foreign, &published] {
            let reported = listed.iter().any(|(arn, _)| arn == probe);
            let wanted = expected.is_none_or(|owner| owner == expected_owner(case, probe));
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected {probe} to be reported: {wanted}, got {reported}"
            );
        }
    }
}

#[tokio::test]
async fn every_page_of_a_permission_listing_reports_the_owner_of_each_permission() {
    let (router, engine) = emulator_with_engine();

    // The populations a page can carry: two permissions this account created, on two
    // different resource types, the library Amazon Web Services publishes, and one a
    // second account owns and shares in.
    let own_component = mint(
        &router,
        "a permission on the component type",
        "PagedOwnershipProbe",
        COMPONENT_TYPE,
        COMPONENT_ACTION,
    )
    .await;
    let own_parameter = mint(
        &router,
        "a permission on the parameter type",
        "PagedOwnershipProbeTwo",
        PARAMETER_TYPE,
        PARAMETER_ACTION,
    )
    .await;
    let foreign = store_foreign_permission(&engine, "PagedSharedInProbe");
    let published = aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name);

    // The listing read in ONE page: the owner every paged walk below has to report for
    // each permission it reaches, and the set a walk over the same population has to
    // reproduce exactly.
    const WHOLE_STORE: &str = "the whole store in one page";
    let whole_store: BTreeMap<String, String> =
        walk_pages(&router, WHOLE_STORE, &json!({"maxResults": 500}))
            .await
            .into_iter()
            .collect();
    for probe in [&own_component, &own_parameter, &foreign, &published] {
        assert_eq!(
            whole_store.get(probe).map(String::as_str),
            Some(expected_owner(WHOLE_STORE, probe)),
            "case {WHOLE_STORE:?}: expected {OWNER_MEMBER} {} for {probe}, got {:?}",
            expected_owner(WHOLE_STORE, probe),
            whole_store.get(probe)
        );
    }

    // The rows vary along what paging generalises over: the PAGE SIZE a walk reads the
    // listing at, and the FILTER that narrows which permissions it reaches. A row over
    // the whole population must also reproduce the one-page listing entry for entry.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "the whole store, one permission per page",
            json!({"maxResults": 1}),
            true,
        ),
        (
            "the whole store, seven permissions per page",
            json!({"maxResults": 7}),
            true,
        ),
        (
            "the whole store at the default page size",
            json!({}),
            false,
        ),
        (
            "the customer managed permissions, one per page",
            json!({"permissionType": PERMISSION_TYPE_CUSTOMER_MANAGED, "maxResults": 1}),
            false,
        ),
        (
            "the permissions of one resource type, one per page",
            json!({"resourceType": PARAMETER_TYPE, "maxResults": 1}),
            false,
        ),
        (
            "the attachable permissions, two per page",
            json!({"permissionStatus": PERMISSION_STATUS_ATTACHABLE, "maxResults": 2}),
            false,
        ),
        (
            "the permissions this account owns, one per page",
            json!({"resourceOwner": RESOURCE_OWNER_SELF, "maxResults": 1}),
            false,
        ),
        (
            "the permissions shared in by other accounts, three per page",
            json!({"resourceOwner": RESOURCE_OWNER_OTHER_ACCOUNTS, "maxResults": 3}),
            false,
        ),
    ];

    for (case, request, whole_population) in rows {
        // `walk_pages` has already asserted every entry of every page carries the owner
        // of the account its ARN names; what is left is that a page walk and a one-page
        // read never disagree about a permission.
        let walked = walk_pages(&router, case, &request).await;
        assert!(
            !walked.is_empty(),
            "case {case:?}: expected the walk to report at least one permission"
        );
        for (arn, owner) in &walked {
            assert_eq!(
                whole_store.get(arn).map(String::as_str),
                Some(owner.as_str()),
                "case {case:?}: {arn} was paged in under {OWNER_MEMBER} {owner:?}, where the \
                 one-page listing reports {:?}",
                whole_store.get(arn)
            );
        }
        if whole_population {
            let paged: BTreeMap<String, String> = walked.iter().cloned().collect();
            assert_eq!(
                paged.len(),
                walked.len(),
                "case {case:?}: expected each permission on one page only, got {} entries for {} \
                 permissions",
                walked.len(),
                paged.len()
            );
            assert_eq!(
                paged, whole_store,
                "case {case:?}: expected the paged walk to report exactly what the one-page \
                 listing reports"
            );
        }
    }
}

#[tokio::test]
async fn every_permission_type_filter_value_reports_the_owner_of_each_permission_it_keeps() {
    let (router, engine) = emulator_with_engine();

    // The three populations a narrowed listing can reach: a permission this account
    // created, one another account owns and shares in — both customer managed — and the
    // library Amazon Web Services publishes.
    let own = mint(
        &router,
        "the permissionType rows",
        "FilterOwnershipProbe",
        COMPONENT_TYPE,
        COMPONENT_ACTION,
    )
    .await;
    let foreign = store_foreign_permission(&engine, "FilterOwnershipSharedInProbe");
    let published = aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name);

    // One row per value the filter admits, plus the read that names none. Which
    // population each value keeps is the member's own documentation ("AWS – returns only
    // Amazon Web Services managed permissions. LOCAL – returns only customer managed
    // permissions. ALL – returns both", `ListPermissions$permissionType`, beside the
    // `AWS_MANAGED` and `CUSTOMER_MANAGED` its type declares); what the rows are about is
    // that the owner a summary reports does not depend on which of them was asked for.
    let rows: Vec<(&str, Option<&str>, bool, bool)> = vec![
        ("no permissionType filter at all", None, true, true),
        ("ALL", Some(PERMISSION_TYPE_FILTER_ALL), true, true),
        (
            "AWS_MANAGED",
            Some(PERMISSION_TYPE_AWS_MANAGED),
            false,
            true,
        ),
        (
            "AWS, the documented name",
            Some(PERMISSION_TYPE_FILTER_AWS),
            false,
            true,
        ),
        (
            "CUSTOMER_MANAGED",
            Some(PERMISSION_TYPE_CUSTOMER_MANAGED),
            true,
            false,
        ),
        (
            "LOCAL, the documented name",
            Some(PERMISSION_TYPE_FILTER_LOCAL),
            true,
            false,
        ),
    ];

    // The rows span the WHOLE catalogue the filter admits, so a value added to it is not
    // silently left without a row here.
    let covered: BTreeSet<&str> = rows.iter().filter_map(|(_, filter, _, _)| *filter).collect();
    assert_eq!(
        covered,
        PERMISSION_TYPE_FILTER_NAMES.iter().copied().collect(),
        "case the permissionType catalogue: expected a row per admitted filter value, got \
         {covered:?}"
    );

    for (case, filter, keeps_customer_managed, keeps_library) in rows {
        let mut request = json!({"maxResults": 500});
        if let Some(value) = filter {
            request["permissionType"] = json!(value);
        }
        // Every summary the narrowed listing reports carries the owner of the account its
        // ARN names.
        let listed = assert_owners(case, &ok(case, list_permissions(&router, &request).await));

        // And each probe is reported, under the owner its ARN puts it on, exactly when the
        // filter keeps its population.
        for (probe, kept) in [
            (&own, keeps_customer_managed),
            (&foreign, keeps_customer_managed),
            (&published, keeps_library),
        ] {
            let reported = listed
                .iter()
                .find(|(arn, _)| arn == probe)
                .map(|(_, owner)| owner.as_str());
            let expected = kept.then(|| expected_owner(case, probe));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {probe} to be reported with {OWNER_MEMBER} {expected:?}, \
                 got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_owner_reported_follows_the_account_field_of_the_permission_arn() {
    // The values `ResourceOwner` admits, which is the whole catalogue a read may report
    // this member from (the enum `com.amazonaws.ram#ResourceOwner`, from
    // `smithy_query(query="shape",shape="ResourceSharePermissionSummary")`).
    const OWNER_VALUES: [&str; 2] = [RESOURCE_OWNER_SELF, RESOURCE_OWNER_OTHER_ACCOUNTS];

    let (router, engine) = emulator_with_engine();

    // The rows vary along the ONE input the rule reads: the account field of the
    // permission's ARN, against the calling account. Two of them differ from the calling
    // account in a single digit, at either end, so an ownership decided by a loose
    // comparison — a prefix, a suffix, a substring — fails here rather than on the wire.
    let rows: Vec<(&str, &str, &str)> = vec![
        ("the calling account itself", ACCOUNT, RESOURCE_OWNER_SELF),
        (
            "another account entirely",
            FOREIGN_ACCOUNT,
            RESOURCE_OWNER_OTHER_ACCOUNTS,
        ),
        (
            "a second account, different from the first",
            "444455556666",
            RESOURCE_OWNER_OTHER_ACCOUNTS,
        ),
        (
            "an account differing from the calling one in its last digit only",
            "000000000001",
            RESOURCE_OWNER_OTHER_ACCOUNTS,
        ),
        (
            "an account differing from the calling one in its first digit only",
            "100000000000",
            RESOURCE_OWNER_OTHER_ACCOUNTS,
        ),
    ];

    let mut probes: Vec<(String, String, &str)> = Vec::new();
    for (index, (case, account, expected)) in rows.into_iter().enumerate() {
        let arn = store_permission_owned_by(&engine, account, &format!("AccountFieldProbe{index}"));
        probes.push((case.to_string(), arn, expected));
    }
    // "None" is an account field too: the library Amazon Web Services publishes names no
    // account of a caller's in its ARNs, so it is shared with this account rather than
    // owned by it.
    probes.push((
        "the published library, whose ARN names no account".to_string(),
        aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name),
        RESOURCE_OWNER_OTHER_ACCOUNTS,
    ));

    // One unfiltered read of the whole store, which every probe has to appear in under
    // the owner its ARN's account field puts it on.
    const WHOLE: &str = "the whole store, unfiltered";
    let listed: BTreeMap<String, String> = assert_owners(
        WHOLE,
        &ok(
            WHOLE,
            list_permissions(&router, &json!({"maxResults": 500})).await,
        ),
    )
    .into_iter()
    .collect();

    for (case, arn, expected) in &probes {
        let reported = listed.get(arn).map(String::as_str);
        assert_eq!(
            reported,
            Some(*expected),
            "case {case:?}: expected the listing to report {OWNER_MEMBER} {expected:?} for {arn}, \
             got {reported:?}"
        );
        assert!(
            reported.is_some_and(|owner| OWNER_VALUES.contains(&owner)),
            "case {case:?}: expected {arn} to report one of {OWNER_VALUES:?}, got {reported:?}"
        );

        // The detail projection of the same permission never disagrees with the summary
        // about who owns it.
        let detail = assert_owners(
            case,
            &ok(
                case,
                get_permission(&router, &json!({"permissionArn": arn})).await,
            ),
        );
        let detail_owner = detail.first().map(|(_, owner)| owner.as_str());
        assert_eq!(
            detail_owner,
            Some(*expected),
            "case {case:?}: expected the detail read of {arn} to report {OWNER_MEMBER} \
             {expected:?}, got {detail_owner:?}"
        );

        // And the filter selects on the same ownership the summary reports: each probe
        // is kept by the owner it reports and left out by the other value.
        for filter in OWNER_VALUES {
            let case = format!("{case}, filtered to {filter}");
            let filtered = assert_owners(
                &case,
                &ok(
                    &case,
                    list_permissions(
                        &router,
                        &json!({"resourceOwner": filter, "maxResults": 500}),
                    )
                    .await,
                ),
            );
            let kept = filter == *expected;
            let reported = filtered.iter().any(|(listed_arn, _)| listed_arn == arn);
            assert_eq!(
                reported, kept,
                "case {case:?}: expected {arn} to be reported: {kept}, got {reported}"
            );
        }
    }
}
