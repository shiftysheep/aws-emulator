// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateSpace` and `UpdateUserProfile`, read back through
//! `DescribeSpace` and `DescribeUserProfile`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! `Emulator` harness `inference_deployment_lifecycle` owns; the domain each member lives
//! in is seeded with `studio_user_profiles`' seeder, because a `DomainId` is the server's to
//! mint.
//!
//! The rule under test is the one every update of this service follows: a member the
//! request CARRIES replaces the stored one and a member it omits leaves the stored value
//! exactly as it was. A space's `SpaceSettings` is "a collection of space settings", which
//! an update states a subset of, so the collection is merged MEMBER BY MEMBER — with the
//! one clause this operation documents, "you can't edit the app type of a space in the
//! SpaceSettings". The rows differ along what the rules generalise over: which members the
//! update carries, the volume sizes the model admits at both published bounds, and which
//! settings the stored resource already held.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, str_field, Emulator};
use crate::studio_user_profiles::{seed_studio_domain, EXECUTION_ROLE};

/// The Region every case below signs for.
const REGION: &str = "us-east-1";

/// `EbsVolumeSizeInGb`'s modelled bounds (`range 5..16384`), so a row can sit on each.
const SMALLEST_VOLUME: i64 = 5;
/// See [`SMALLEST_VOLUME`].
const LARGEST_VOLUME: i64 = 16384;

/// A second execution role, so an update that re-points a profile's role states a value the
/// create did not.
const OTHER_EXECUTION_ROLE: &str = "arn:aws:iam::123456789012:role/service-role/StudioRoleB";

/// `AutoMountHomeEFS`'s value that says a profile follows its domain
/// (`smithy_query(query="shape", shape="AutoMountHomeEFS")` gives `Enabled`, `Disabled` and
/// `DefaultAsDomain`, the last of which "is only supported for user profiles"), which is the
/// one member this service resolves for a profile whose write named none of its own.
const DEFAULT_AS_DOMAIN: &str = "DefaultAsDomain";

/// The `SpaceSettings` document naming `size` as the space's EBS volume size.
fn storage(size: i64) -> Value {
    json!({ "SpaceStorageSettings": { "EbsStorageSettings": { "EbsVolumeSizeInGb": size } } })
}

/// The `EbsVolumeSizeInGb` a reader reports inside a space's `SpaceSettings`.
fn reported_volume_size(described: &Value) -> Option<i64> {
    described
        .get("SpaceSettings")?
        .get("SpaceStorageSettings")?
        .get("EbsStorageSettings")?
        .get("EbsVolumeSizeInGb")?
        .as_i64()
}

/// Seed a settled domain and create the space `name` in it, carrying the display name and
/// the settings every row below starts from.
async fn created_space(emulator: &Emulator, domain_id: &str, name: &str) -> Value {
    seed_studio_domain(emulator, REGION, domain_id);
    let mut settings = storage(SMALLEST_VOLUME);
    // `AppType` is the one member of the settings an update may not change, so every row
    // starts from a space that holds one.
    settings["AppType"] = Value::String("JupyterLab".to_string());
    let (status, created) = emulator
        .call_in(
            REGION,
            "CreateSpace",
            &json!({
                "DomainId": domain_id,
                "SpaceName": name,
                "SpaceDisplayName": "analysis area",
                "SpaceSettings": settings,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {name}: expected HTTP 200 from CreateSpace, got {status} {created}"
    );
    created
}

/// RULE: `UpdateSpace` assigns the `SpaceDisplayName` the request carries and merges the
/// `SpaceSettings` it carries member by member, leaving every member it does not carry
/// exactly as it was.
#[tokio::test]
async fn update_space_assigns_the_display_name_and_merges_the_settings() {
    // Rows differ along the axes the rule generalises over: which members the update
    // carries, the volume size it names (both published bounds included), and settings that
    // name no storage at all.
    let rows: Vec<(&str, Value, &str, i64)> = vec![
        (
            "display-name-only",
            json!({ "SpaceDisplayName": "analysis area two" }),
            "analysis area two",
            SMALLEST_VOLUME,
        ),
        (
            "storage-only",
            json!({ "SpaceSettings": storage(10) }),
            "analysis area",
            10,
        ),
        (
            "both",
            json!({
                "SpaceDisplayName": "analysis area two",
                "SpaceSettings": storage(10),
            }),
            "analysis area two",
            10,
        ),
        (
            "largest-volume",
            json!({ "SpaceSettings": storage(LARGEST_VOLUME) }),
            "analysis area",
            LARGEST_VOLUME,
        ),
        (
            "smallest-volume",
            json!({ "SpaceSettings": storage(SMALLEST_VOLUME) }),
            "analysis area",
            SMALLEST_VOLUME,
        ),
        (
            "settings-that-name-no-storage",
            json!({ "SpaceSettings": { "RemoteAccess": "ENABLED" } }),
            "analysis area",
            SMALLEST_VOLUME,
        ),
        ("no-member", json!({}), "analysis area", SMALLEST_VOLUME),
    ];

    for (index, (case, change, display_name, volume)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let domain_id = format!("d-space{index}");
        let space = format!("space{index}");
        let created = created_space(&emulator, &domain_id, &space).await;

        let mut request = change.clone();
        request["DomainId"] = Value::String(domain_id.clone());
        request["SpaceName"] = Value::String(space.clone());
        let (status, updated) = emulator.call_in(REGION, "UpdateSpace", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from UpdateSpace, got {status} {updated}"
        );
        assert_eq!(
            str_field(&updated, "SpaceArn"),
            str_field(&created, "SpaceArn"),
            "case {case}: UpdateSpace must answer the stored space's ARN, got {updated:?}"
        );

        let (status, described) = emulator
            .call_in(
                REGION,
                "DescribeSpace",
                &json!({ "DomainId": domain_id, "SpaceName": space }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from DescribeSpace, got {status} {described}"
        );
        assert_eq!(
            str_field(&described, "SpaceDisplayName"),
            *display_name,
            "case {case}: SpaceDisplayName after the update, got {described:?}"
        );
        assert_eq!(
            reported_volume_size(&described),
            Some(*volume),
            "case {case}: EbsVolumeSizeInGb after the update, got {described:?}"
        );
        // The settings members the update did not carry survive the merge: the app type the
        // create stated is still the space's.
        assert_eq!(
            described
                .get("SpaceSettings")
                .and_then(|settings| settings.get("AppType")),
            Some(&json!("JupyterLab")),
            "case {case}: the merge must keep the settings the update did not state, \
             got {described:?}"
        );
        // And whatever the update DID state about the other settings is reported.
        if let Some(remote_access) = change
            .get("SpaceSettings")
            .and_then(|settings| settings.get("RemoteAccess"))
        {
            assert_eq!(
                described
                    .get("SpaceSettings")
                    .and_then(|settings| settings.get("RemoteAccess")),
                Some(remote_access),
                "case {case}: RemoteAccess after the update, got {described:?}"
            );
        }
    }
}

/// RULE: "you can't edit the app type of a space in the SpaceSettings", so an `UpdateSpace`
/// asking for a different `AppType` is refused with HTTP 400 `ValidationException` and
/// nothing of the call is applied; naming the app type the space already holds asks for no
/// change and is applied.
#[tokio::test]
async fn update_space_refuses_a_different_app_type() {
    let emulator = Emulator::new();
    created_space(&emulator, "d-apptype", "typed").await;

    // Rows: every other member of the modelled `AppType` enum the space does not hold,
    // then the one it does.
    for app_type in ["CodeEditor", "JupyterServer", "KernelGateway"] {
        let mut settings = storage(10);
        settings["AppType"] = Value::String(app_type.to_string());
        let (status, refused) = emulator
            .call_in(
                REGION,
                "UpdateSpace",
                &json!({
                    "DomainId": "d-apptype",
                    "SpaceName": "typed",
                    "SpaceDisplayName": "renamed",
                    "SpaceSettings": settings,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {app_type}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {app_type}: error code, got {refused:?}"
        );

        // Nothing of the refused call landed: neither the display name nor the volume moved.
        let (_, described) = emulator
            .call_in(
                REGION,
                "DescribeSpace",
                &json!({ "DomainId": "d-apptype", "SpaceName": "typed" }),
            )
            .await;
        assert_eq!(
            str_field(&described, "SpaceDisplayName"),
            "analysis area",
            "case {app_type}: a refused update must change nothing, got {described:?}"
        );
        assert_eq!(
            reported_volume_size(&described),
            Some(SMALLEST_VOLUME),
            "case {app_type}: a refused update must change nothing, got {described:?}"
        );
    }

    // The app type the space already holds is no edit at all, so the rest of the call is
    // applied.
    let mut settings = storage(10);
    settings["AppType"] = Value::String("JupyterLab".to_string());
    let (status, updated) = emulator
        .call_in(
            REGION,
            "UpdateSpace",
            &json!({
                "DomainId": "d-apptype",
                "SpaceName": "typed",
                "SpaceSettings": settings,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case unchanged-app-type: expected HTTP 200, got {status} {updated}"
    );
    let (_, described) = emulator
        .call_in(
            REGION,
            "DescribeSpace",
            &json!({ "DomainId": "d-apptype", "SpaceName": "typed" }),
        )
        .await;
    assert_eq!(
        reported_volume_size(&described),
        Some(10),
        "case unchanged-app-type: the update must have landed, got {described:?}"
    );

    // A space created with NO app type holds none, and an update cannot give it one
    // either: the app type is settled when the space is created.
    seed_studio_domain(&emulator, REGION, "d-untyped");
    let (status, created) = emulator
        .call_in(
            REGION,
            "CreateSpace",
            &json!({
                "DomainId": "d-untyped",
                "SpaceName": "untyped",
                "SpaceSettings": storage(SMALLEST_VOLUME),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup untyped: expected HTTP 200 from CreateSpace, got {status} {created}"
    );
    let mut settings = storage(10);
    settings["AppType"] = Value::String("JupyterLab".to_string());
    let (status, refused) = emulator
        .call_in(
            REGION,
            "UpdateSpace",
            &json!({
                "DomainId": "d-untyped",
                "SpaceName": "untyped",
                "SpaceSettings": settings,
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case app-type-on-a-space-that-holds-none: expected HTTP 400, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "case app-type-on-a-space-that-holds-none: error code, got {refused:?}"
    );
    let (_, described) = emulator
        .call_in(
            REGION,
            "DescribeSpace",
            &json!({ "DomainId": "d-untyped", "SpaceName": "untyped" }),
        )
        .await;
    assert!(
        described
            .get("SpaceSettings")
            .and_then(|settings| settings.get("AppType"))
            .is_none(),
        "case app-type-on-a-space-that-holds-none: the refused update must store no app \
         type, got {described:?}"
    );
    assert_eq!(
        reported_volume_size(&described),
        Some(SMALLEST_VOLUME),
        "case app-type-on-a-space-that-holds-none: a refused update must change nothing, \
         got {described:?}"
    );
}

/// RULE: `UpdateUserProfile` replaces the stored `UserSettings` with the ones the request
/// carries — each stored as the create's are, with the profile's own `AutoMountHomeEFS`
/// resolved into a collection that names none — and leaves them
/// exactly as they were when it carries none, so `DescribeUserProfile` reports the settings the
/// profile was last given.
#[tokio::test]
async fn update_user_profile_replaces_the_settings_it_carries() {
    // Rows differ along the axes the rule generalises over: which settings the create gave
    // the profile and which the update states — the execution role on its own, a role
    // beside another member, settings naming no role at all, and the update that states no
    // settings.
    // Every other member under `UserSettings` is a caller's input the model gives no default, so
    // a reader reports the members the write path named and nothing else; `AutoMountHomeEFS`
    // stands in every stated collection, carrying the value the request named or the profile's
    // own default where it named none.
    let rows: Vec<(&str, Option<Value>, Value, Value)> = vec![
        (
            "role-replaced",
            Some(json!({ "ExecutionRole": EXECUTION_ROLE })),
            json!({ "UserSettings": { "ExecutionRole": OTHER_EXECUTION_ROLE } }),
            json!({
                "ExecutionRole": OTHER_EXECUTION_ROLE,
                "AutoMountHomeEFS": DEFAULT_AS_DOMAIN,
            }),
        ),
        (
            "role-set-on-a-profile-created-without-settings",
            None,
            json!({ "UserSettings": { "ExecutionRole": OTHER_EXECUTION_ROLE } }),
            json!({
                "ExecutionRole": OTHER_EXECUTION_ROLE,
                "AutoMountHomeEFS": DEFAULT_AS_DOMAIN,
            }),
        ),
        (
            "role-beside-another-member",
            Some(json!({ "ExecutionRole": EXECUTION_ROLE })),
            json!({
                "UserSettings": {
                    "ExecutionRole": OTHER_EXECUTION_ROLE,
                    // `StudioWebPortal`'s modelled members are `ENABLED` and `DISABLED`.
                    "StudioWebPortal": "DISABLED",
                },
            }),
            json!({
                "ExecutionRole": OTHER_EXECUTION_ROLE,
                "StudioWebPortal": "DISABLED",
                "AutoMountHomeEFS": DEFAULT_AS_DOMAIN,
            }),
        ),
        (
            "settings-that-name-no-role",
            Some(json!({ "ExecutionRole": EXECUTION_ROLE })),
            json!({ "UserSettings": { "StudioWebPortal": "ENABLED" } }),
            // The settings the request carried REPLACE the stored collection, so the role
            // the earlier ones named is not carried over: a reader reports the settings the
            // profile was last given and nothing else.
            json!({
                "StudioWebPortal": "ENABLED",
                "AutoMountHomeEFS": DEFAULT_AS_DOMAIN,
            }),
        ),
        (
            "an-auto-mount-value-of-its-own",
            Some(json!({ "ExecutionRole": EXECUTION_ROLE })),
            json!({ "UserSettings": { "AutoMountHomeEFS": DEFAULT_AS_DOMAIN } }),
            // A caller may state the value that says the profile follows its domain, which is
            // the one the service resolves for a profile that states none.
            json!({ "AutoMountHomeEFS": DEFAULT_AS_DOMAIN }),
        ),
        (
            "no-settings-at-all",
            Some(json!({ "ExecutionRole": EXECUTION_ROLE })),
            json!({}),
            // An update that carries no settings leaves the stored collection standing,
            // which is exactly the one the CREATE stored.
            json!({
                "ExecutionRole": EXECUTION_ROLE,
                "AutoMountHomeEFS": DEFAULT_AS_DOMAIN,
            }),
        ),
    ];

    for (index, (case, created_settings, change, expected)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let domain_id = format!("d-profile{index}");
        let profile = format!("user{index}");
        seed_studio_domain(&emulator, REGION, &domain_id);

        let mut create = json!({ "DomainId": domain_id, "UserProfileName": profile });
        if let Some(settings) = created_settings {
            create["UserSettings"] = settings.clone();
        }
        let (status, created) = emulator
            .call_in(REGION, "CreateUserProfile", &create)
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from CreateUserProfile, got {status} {created}"
        );

        // A profile reports the configuration it carries and no member it was never given: one
        // created without any settings of its own reports no `UserSettings` at all.
        if created_settings.is_none() {
            let (_, before) = emulator
                .call_in(
                    REGION,
                    "DescribeUserProfile",
                    &json!({ "DomainId": domain_id, "UserProfileName": profile }),
                )
                .await;
            assert_eq!(
                before.get("UserSettings"),
                None,
                "case {case}: a profile created without settings carries none, got {before:?}"
            );
        }

        let mut request = change.clone();
        request["DomainId"] = Value::String(domain_id.clone());
        request["UserProfileName"] = Value::String(profile.clone());
        let (status, updated) = emulator
            .call_in(REGION, "UpdateUserProfile", &request)
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from UpdateUserProfile, got {status} {updated}"
        );
        assert_eq!(
            str_field(&updated, "UserProfileArn"),
            str_field(&created, "UserProfileArn"),
            "case {case}: UpdateUserProfile must answer the stored profile's ARN, \
             got {updated:?}"
        );

        let (status, described) = emulator
            .call_in(
                REGION,
                "DescribeUserProfile",
                &json!({ "DomainId": domain_id, "UserProfileName": profile }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from DescribeUserProfile, got {status} {described}"
        );
        assert_eq!(
            described.get("UserSettings"),
            Some(expected),
            "case {case}: UserSettings after the update, got {described:?}"
        );
    }
}

/// RULE: an update naming a Studio member nothing is stored under — an unknown space, an
/// unknown user profile, or either in a domain this account holds none of — is refused with
/// the modelled `ResourceNotFound` (HTTP 400) and creates nothing.
#[tokio::test]
async fn updating_a_studio_member_that_is_not_stored_is_refused_with_resource_not_found() {
    let emulator = Emulator::new();
    seed_studio_domain(&emulator, REGION, "d-present");

    // Rows: each member-update, against a name the domain does not hold and against a
    // domain nothing holds.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "space-unknown-name",
            "UpdateSpace",
            json!({
                "DomainId": "d-present",
                "SpaceName": "absent",
                "SpaceDisplayName": "nothing to update",
            }),
        ),
        (
            "space-unknown-domain",
            "UpdateSpace",
            json!({
                "DomainId": "d-absent",
                "SpaceName": "absent",
                "SpaceDisplayName": "nothing to update",
            }),
        ),
        (
            "profile-unknown-name",
            "UpdateUserProfile",
            json!({
                "DomainId": "d-present",
                "UserProfileName": "absent",
                "UserSettings": { "ExecutionRole": OTHER_EXECUTION_ROLE },
            }),
        ),
        (
            "profile-unknown-domain",
            "UpdateUserProfile",
            json!({
                "DomainId": "d-absent",
                "UserProfileName": "absent",
                "UserSettings": { "ExecutionRole": OTHER_EXECUTION_ROLE },
            }),
        ),
    ];

    for (case, target, request) in rows {
        let (status, refused) = emulator.call_in(REGION, target, &request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case {case}: error code, got {refused:?}"
        );

        // The refused update created nothing: the member is still unknown to its reader.
        let (reader, read_request) = if target == "UpdateSpace" {
            (
                "DescribeSpace",
                json!({
                    "DomainId": request["DomainId"].clone(),
                    "SpaceName": request["SpaceName"].clone(),
                }),
            )
        } else {
            (
                "DescribeUserProfile",
                json!({
                    "DomainId": request["DomainId"].clone(),
                    "UserProfileName": request["UserProfileName"].clone(),
                }),
            )
        };
        let (read_status, read_body) = emulator.call_in(REGION, reader, &read_request).await;
        assert_eq!(
            read_status, 400,
            "case {case}: the refused update must store nothing, got {read_status} {read_body}"
        );
    }
}
