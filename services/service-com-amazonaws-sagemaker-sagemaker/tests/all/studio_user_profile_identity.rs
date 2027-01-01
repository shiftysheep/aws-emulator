// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for what a Studio USER PROFILE carries beside the members its
//! request named: the POSIX identity its files are owned by, and the settings it was given.
//!
//! `DescribeUserProfile$HomeEfsFileSystemUid` is "the ID of the user's profile in the Amazon
//! Elastic File System volume" (`EfsUid`, `^\d+$`, `length 0..10`) and no input member
//! carries it, so it is the service's to assign when the profile is created — for EVERY
//! profile, whatever its domain's own home volume is, since a domain created with EFS skipped
//! "can enable EFS later by calling `UpdateDomain`" and the files of a member created before
//! that are owned by the identity that member already holds.
//!
//! `UserSettings` is an optional input the CALLER supplies, and the model gives it no default.
//! A profile therefore reports the collection it WAS GIVEN: the values the write path sent and
//! no member it did not state — `AutoMountHomeEFS` included, whose `DefaultAsDomain` value is
//! "only supported for user profiles. Do not use the `DefaultAsDomain` value when setting this
//! parameter for a domain", i.e. a value a caller may state for a profile rather than one the
//! service writes for it. A create naming no settings at all leaves the profile with no
//! `UserSettings` member in any read of it. An UPDATE REPLACES the stored collection with the
//! one its request carried, stored the same way, and a request carrying none leaves it as it
//! stands.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, via the `Emulator`
//! harness `inference_deployment_lifecycle` owns. No Amazon EFS is mounted beside SageMaker
//! here, which is the point: the identity is this service's own record and does not wait on
//! the service that owns file systems (`tests/all/studio_home_efs_volume` drives the volume
//! itself).

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::studio_user_profiles::{
    minimal_domain_with_auth, wait_for_domain_in_service, EXECUTION_ROLE,
};

/// The Region every case below signs for.
const REGION: &str = "us-east-1";

/// `AutoMountHomeEFS`'s value that says a profile follows its domain
/// (`smithy_query(query="shape", shape="AutoMountHomeEFS")` gives `Enabled`, `Disabled` and
/// `DefaultAsDomain`).
const DEFAULT_AS_DOMAIN: &str = "DefaultAsDomain";

/// `EfsUid`'s modelled maximum length.
const MAX_UID_LENGTH: usize = 10;

/// Create a domain whose create asks for the home volume named by `home_efs`, where that is
/// stated at all, and answer the `DomainId` it minted once the clock has settled it.
async fn created_domain(emulator: &Emulator, name: &str, home_efs: Option<&str>) -> String {
    let mut request = minimal_domain_with_auth(name, "IAM");
    if let Some(home_efs) = home_efs {
        request["HomeEfsFileSystemCreation"] = Value::String(home_efs.to_string());
    }
    let (status, created) = emulator.call_in(REGION, "CreateDomain", &request).await;
    assert_eq!(
        status, 200,
        "setup {name}: expected HTTP 200 from CreateDomain, got {status} {created}"
    );
    let domain_id = str_field(&created, "DomainId");
    // A domain admits members only once its own provisioning has settled, which is the
    // clock's to do: wait for the CONDITION rather than for a span.
    wait_for_domain_in_service(emulator, REGION, &domain_id).await;
    domain_id
}

/// `DescribeUserProfile` for one profile, which must be served.
async fn described(emulator: &Emulator, case: &str, domain_id: &str, name: &str) -> Value {
    let (status, described) = emulator
        .call_in(
            REGION,
            "DescribeUserProfile",
            &json!({ "DomainId": domain_id, "UserProfileName": name }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected HTTP 200 from DescribeUserProfile, got {status} {described}"
    );
    described
}

/// The `AutoMountHomeEFS` a read reports inside a profile's `UserSettings`, or `None` where
/// the read reports no `UserSettings` member at all or no auto-mount value inside it.
fn reported_auto_mount(described: &Value) -> Option<&str> {
    described
        .get("UserSettings")?
        .get("AutoMountHomeEFS")?
        .as_str()
}

/// One row of the create table: what the domain's create said about its home volume, what the
/// profile's create carried as `UserSettings`, and the `AutoMountHomeEFS` the profile
/// therefore reports — the value the create named, the profile's own resolved default inside a
/// stated collection that named none, and NOTHING where the create carried no collection at
/// all.
struct Row {
    case: &'static str,
    /// `HomeEfsFileSystemCreation` the domain was created with, or `None` for a create that
    /// named none at all ("Defaults to `Enabled`").
    home_efs: Option<&'static str>,
    user_settings: Option<Value>,
    auto_mount: Option<&'static str>,
}

/// RULE: every user profile is allocated its own POSIX identity when it is created — a value
/// `EfsUid` admits, distinct per profile of a domain and stable across every read, whatever
/// that domain's own home volume is — and reports the `UserSettings` it carries: the collection
/// its create carried, with `AutoMountHomeEFS` resolved to the profile's own default
/// (`DefaultAsDomain`) where that collection named none, so a create naming no settings at all
/// is read back with no `UserSettings` member and no auto-mount value of any kind.
#[tokio::test]
async fn a_created_user_profile_carries_an_identity_and_the_settings_it_was_given() {
    // The rows differ along what the rule generalises over: whether the domain asked for a
    // home volume (both values the member admits, and a create that names none), and which
    // auto-mount setting the profile's own create stated (none at all, settings naming
    // another member, and each value the enumeration declares).
    let rows = [
        Row {
            case: "a domain that named no volume setting, a profile with no settings",
            home_efs: None,
            user_settings: None,
            auto_mount: None,
        },
        Row {
            case: "a domain with a volume, settings naming no auto-mount value",
            home_efs: Some("Enabled"),
            user_settings: Some(json!({ "ExecutionRole": EXECUTION_ROLE })),
            auto_mount: Some(DEFAULT_AS_DOMAIN),
        },
        Row {
            case: "a domain whose volume was skipped, a profile with no settings",
            home_efs: Some("Disabled"),
            user_settings: None,
            auto_mount: None,
        },
        Row {
            case: "a domain whose volume was skipped, auto-mount named Enabled",
            home_efs: Some("Disabled"),
            user_settings: Some(json!({ "AutoMountHomeEFS": "Enabled" })),
            auto_mount: Some("Enabled"),
        },
        Row {
            case: "a domain with a volume, auto-mount named Disabled",
            home_efs: Some("Enabled"),
            user_settings: Some(json!({
                "ExecutionRole": EXECUTION_ROLE,
                "AutoMountHomeEFS": "Disabled",
            })),
            auto_mount: Some("Disabled"),
        },
        Row {
            case: "a domain with a volume, auto-mount named DefaultAsDomain",
            home_efs: Some("Enabled"),
            user_settings: Some(json!({ "AutoMountHomeEFS": DEFAULT_AS_DOMAIN })),
            auto_mount: Some(DEFAULT_AS_DOMAIN),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let domain_id = created_domain(&emulator, &format!("identities-{index}"), row.home_efs)
            .await;

        // Two profiles per row, so the identities of one domain can be compared with each
        // other as well as with the shape the model declares.
        let mut identities: Vec<String> = Vec::new();
        for ordinal in 0..2 {
            let name = format!("user-{ordinal}");
            let mut request = json!({ "DomainId": domain_id, "UserProfileName": name });
            if let Some(settings) = &row.user_settings {
                request["UserSettings"] = settings.clone();
            }
            let (status, created) = emulator
                .call_in(REGION, "CreateUserProfile", &request)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from CreateUserProfile {name}, got {status} \
                 {created}"
            );

            let profile = described(&emulator, case, &domain_id, &name).await;
            let uid = profile
                .get("HomeEfsFileSystemUid")
                .and_then(Value::as_str)
                .map(str::to_string);
            let Some(uid) = uid else {
                panic!("case {case:?}: the profile must report its identity, got {profile}");
            };
            assert!(
                !uid.is_empty()
                    && uid.len() <= MAX_UID_LENGTH
                    && uid.chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: expected a uid `EfsUid` admits, got {uid:?}"
            );
            assert!(
                !identities.contains(&uid),
                "case {case:?}: expected an identity no other profile of the domain holds, got \
                 {uid:?} among {identities:?}"
            );

            // A read never reallocates it: the identity is the profile's for its whole life.
            let again = described(&emulator, case, &domain_id, &name).await;
            assert_eq!(
                again.get("HomeEfsFileSystemUid"),
                profile.get("HomeEfsFileSystemUid"),
                "case {case:?}: expected the same identity on every read, got {profile} then \
                 {again}"
            );
            identities.push(uid);

            assert_eq!(
                reported_auto_mount(&profile),
                row.auto_mount,
                "case {case:?}: expected AutoMountHomeEFS {:?}, got {profile}",
                row.auto_mount
            );
            // A profile reports the collection it carries: a create that named none is read
            // back with no `UserSettings` member at all, which is how a client tells a profile
            // that overrides its domain's defaults from one that inherits them.
            assert_eq!(
                profile.get("UserSettings").is_some(),
                row.user_settings.is_some(),
                "case {case:?}: UserSettings is reported exactly where the create named it, got \
                 {profile}"
            );
            // Whatever the create DID carry is reported exactly as it was sent.
            for (member, carried) in row
                .user_settings
                .iter()
                .flat_map(|settings| settings.as_object().expect("the settings are an object"))
            {
                assert_eq!(
                    profile.get("UserSettings").and_then(|read| read.get(member)),
                    Some(carried),
                    "case {case:?}: UserSettings.{member} must be replayed as stored, got \
                     {profile}"
                );
            }
        }
    }
}

/// RULE: `UpdateUserProfile` REPLACES the stored settings with the ones its request carried —
/// stored as the create's are, with the profile's own `AutoMountHomeEFS` resolved into a
/// collection that names none — leaves them as they stand where it
/// carries none, and leaves the profile's identity
/// exactly as it was, because that identity is assigned once, when the profile is created.
#[tokio::test]
async fn updating_a_user_profiles_settings_replaces_them_and_keeps_its_identity() {
    // The rows differ along what the update states: settings naming another member only,
    // settings naming an auto-mount value of their own, and a request that carries no
    // settings at all.
    let rows: Vec<(&str, Value, Option<Value>)> = vec![
        (
            "settings naming only the execution role",
            json!({ "UserSettings": { "ExecutionRole": EXECUTION_ROLE } }),
            Some(json!({
                "ExecutionRole": EXECUTION_ROLE,
                "AutoMountHomeEFS": DEFAULT_AS_DOMAIN,
            })),
        ),
        (
            "settings naming an auto-mount value",
            json!({ "UserSettings": { "AutoMountHomeEFS": "Disabled" } }),
            Some(json!({ "AutoMountHomeEFS": "Disabled" })),
        ),
        (
            "no settings at all",
            json!({}),
            // Nothing replaced the stored collection, so the profile still carries what the
            // create left it with — and that create named no settings, so it carries none.
            None,
        ),
    ];

    for (index, (case, change, expected)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let domain_id = created_domain(&emulator, &format!("replaced-{index}"), None).await;
        let name = "analyst";
        let (status, created) = emulator
            .call_in(
                REGION,
                "CreateUserProfile",
                &json!({ "DomainId": domain_id, "UserProfileName": name }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateUserProfile, got {status} {created}"
        );
        let before = described(&emulator, case, &domain_id, name).await;

        let mut request = change.clone();
        request["DomainId"] = Value::String(domain_id.clone());
        request["UserProfileName"] = Value::String(name.to_string());
        let (status, updated) = emulator
            .call_in(REGION, "UpdateUserProfile", &request)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateUserProfile, got {status} {updated}"
        );

        let after = described(&emulator, case, &domain_id, name).await;
        assert_eq!(
            after.get("UserSettings"),
            expected.as_ref(),
            "case {case:?}: UserSettings after the update, got {after}"
        );
        assert_eq!(
            after.get("HomeEfsFileSystemUid"),
            before.get("HomeEfsFileSystemUid"),
            "case {case:?}: the identity is assigned once and never changes, got {before} then \
             {after}"
        );
    }
}
