// SPDX-License-Identifier: CC0-1.0

//! Binding an extension to a profile: what the catalog's published schema makes bindable,
//! and what the entry reports back.
//!
//! The rules under test:
//!
//! * a request naming the settings, capability paths and interfaces the extension's
//!   released schema DECLARES is accepted, and the entry it creates is readable back
//!   through `GetProfileEntry` member for member;
//! * an entry reports one `interfaces` member per interface its extension serves, carrying
//!   the options the request gave and the `basePath` the SERVICE sets — never one the
//!   request set;
//! * a profile holds one entry per extension, so a second one for an extension it already
//!   has is the modelled `ConflictException` naming the entry that holds it as the
//!   dependency in the way.
//!
//! The catalog rows below are the extensions' published schemas as this service seeds them
//! (`src/state/catalog.rs`): the settings each release declares with their defaults, the
//! capability paths it declares, and the interfaces it serves.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, dependency_state, duplicate_value, error_code,
    error_message, emulator, id_of, CACHE_EXTENSION, PARAMETERS_EXTENSION, SECRETS_EXTENSION,
};

/// One create that binds an extension with what its release declares.
struct BindingCase {
    case: &'static str,
    extension: &'static str,
    /// The request members beside `extensionIdentifier`.
    request: Value,
    /// The settings in force the entry is expected to report.
    effective: Value,
    /// The approved capability specifications it is expected to report.
    approved: Value,
    /// The interfaces it is expected to report, `Value::Null` for an extension that serves
    /// none.
    interfaces: Value,
}

/// Everything a release declares is bindable, and the entry reports the settings in force,
/// the approved specifications and the interfaces served — the same from the create and
/// from a later read.
#[tokio::test]
async fn an_entry_can_bind_everything_its_extension_declares() {
    for (row, BindingCase {
        case,
        extension,
        request,
        effective,
        approved,
        interfaces,
    }) in [
        BindingCase {
            case: "nothing but the mandatory approval submitted: the release's declared \
                   defaults are the settings in force",
            extension: PARAMETERS_EXTENSION,
            request: json!({}),
            effective: json!({ "maxCacheEntries": 3000, "ttlSeconds": 120 }),
            // The harness approves what the release declares as mandatory, which a binding
            // has to approve; nothing else is approved, so nothing else is reported.
            approved: json!({
                "parameterStoreRead": {
                    "aws": { "services": { "ssm": ["GetParameter", "GetParametersByPath"] } },
                },
            }),
            interfaces: json!({ "serviceSdk": { "http": { "basePath": "parameterstore" } } }),
        },
        BindingCase {
            case: "every declared setting, capability path and interface of one release",
            extension: PARAMETERS_EXTENSION,
            request: json!({
                "settings": {
                    "ttlSeconds": 60,
                    "parameterPath": "/app/config",
                    "advanced": { "decryptValues": true },
                },
                "approve": ["parameterStoreRead", "advanced.kmsDecrypt"],
                "interfaces": {
                    "serviceSdk": { "http": { "authentication": { "runtimeCredentials": {} } } },
                },
            }),
            effective: json!({
                "maxCacheEntries": 3000,
                "ttlSeconds": 60,
                "parameterPath": "/app/config",
                "advanced": { "decryptValues": true },
            }),
            approved: json!({
                "parameterStoreRead": {
                    "aws": { "services": { "ssm": ["GetParameter", "GetParametersByPath"] } },
                },
                "advanced.kmsDecrypt": { "aws": { "services": { "kms": ["Decrypt"] } } },
            }),
            interfaces: json!({
                "serviceSdk": {
                    "http": {
                        "authentication": { "runtimeCredentials": {} },
                        "basePath": "parameterstore",
                    },
                },
            }),
        },
        BindingCase {
            case: "another extension's schema, with its own interface and capability",
            extension: SECRETS_EXTENSION,
            request: json!({
                "settings": { "cacheTtlSeconds": 30 },
                "approve": ["secretsmanager"],
                "interfaces": { "httpApi": { "http": {} } },
            }),
            effective: json!({ "cacheTtlSeconds": 30, "refreshOnStart": true }),
            approved: json!({
                "secretsmanager": {
                    "aws": {
                        "services": { "secretsmanager": ["GetSecretValue", "DescribeSecret"] },
                    },
                },
            }),
            interfaces: json!({ "httpApi": { "http": { "basePath": "secretsmanager" } } }),
        },
        BindingCase {
            case: "an extension that serves no interface reports none",
            extension: CACHE_EXTENSION,
            request: json!({ "approve": ["cacheFiles"] }),
            effective: json!({ "cacheDirectory": "/var/cache/cloudextensions" }),
            approved: json!({
                "cacheFiles": {
                    "filesystem": {
                        "directory": "/var/cache/cloudextensions",
                        "accessMode": "READ_WRITE",
                        "createMode": "PRIVATE",
                    },
                },
            }),
            interfaces: Value::Null,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("binding-case-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(&router, &profile, extension, request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201, got {status} {entry}"
        );
        assert_eq!(
            entry["effectiveSettings"], effective,
            "case {case:?}: the settings in force, got {entry}"
        );
        assert_eq!(
            entry["approvedCapabilities"], approved,
            "case {case:?}: the approved specifications, got {entry}"
        );
        assert_eq!(
            entry["interfaces"], interfaces,
            "case {case:?}: the interfaces served, got {entry}"
        );

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read the entry back, got {read}");
        assert_eq!(
            read, entry,
            "case {case:?}: a read reports the entry the create did"
        );

        let (_, owner) = call(&router, "GET", &format!("/profiles/{profile}"), None).await;
        assert_eq!(
            owner["entryCount"],
            json!(1),
            "case {case:?}: the entry is in its profile, got {owner}"
        );
    }
}

/// A profile holds one entry per extension: a second create for an extension it already has
/// is refused with the modelled `ConflictException`, whose detail names the entry already
/// holding that extension and the problem it causes, and stores nothing. The entry's NAME
/// is a different rule — a field whose value is taken — and keeps its own detail.
#[tokio::test]
async fn a_second_entry_for_one_extension_conflicts_with_the_entry_that_holds_it() {
    for (row, (case, extension)) in [
        ("the extension bound by default", PARAMETERS_EXTENSION),
        ("a second extension of the catalog", SECRETS_EXTENSION),
        ("a single-release extension", CACHE_EXTENSION),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("one-per-extension-{row:02}");
        create_profile(&router, &profile).await;
        let (status, first) = create_entry(&router, &profile, extension, json!({})).await;
        assert_eq!(status, 201, "case {case:?}: first entry, got {first}");
        let first_id = id_of(&first);

        // A name of its own, so what refuses the request is the extension and not the name.
        let (status, refused) = create_entry(
            &router,
            &profile,
            extension,
            json!({ "name": "second-binding" }),
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            "Conflicting request",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            dependency_state(&refused),
            Some((
                "ProfileEntry".to_string(),
                first_id.clone(),
                "EXTENSION_ALREADY_IN_PROFILE".to_string(),
            )),
            "case {case:?}: the conflict names the entry in the way, got {refused}"
        );
        assert_eq!(
            duplicate_value(&refused),
            None,
            "case {case:?}: a second entry per extension is no field clash, got {refused}"
        );

        let (_, owner) = call(&router, "GET", &format!("/profiles/{profile}"), None).await;
        assert_eq!(
            owner["entryCount"],
            json!(1),
            "case {case:?}: the refused create stored nothing, got {owner}"
        );
    }
}
