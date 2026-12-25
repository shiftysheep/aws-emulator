// SPDX-License-Identifier: CC0-1.0

//! What the published configuration schema of an extension makes acceptable to a create.
//!
//! The rule under test: for every extension the catalog publishes, a `CreateProfileEntry`
//! that submits a value for a setting the release declares and approves a capability at a
//! path the release declares it at is CREATED — `settings` keys are "the extension's setting
//! ids" and each `approve` path "must correspond to a capability instance declared by the
//! extension", so the schema a deployer reads back from `GetExtension` is exactly the schema
//! the ingress checks accept, and no published setting id or capability path is refused as
//! `UNKNOWN_SETTING` or `UNKNOWN_CAPABILITY`.
//!
//! Driven from the catalog itself — `ListExtensions` for the ids, `GetExtension` for each
//! release's declared settings and capabilities — so every published extension is a case and
//! a record whose declaration drifts from what the handler accepts fails here, whichever
//! extension it is.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, emulator, error_code, id_of, published_extension_ids,
    semantic_error, uri_label, SECRETS_EXTENSION,
};

/// The declared configuration of the release `GetExtension` reports for `extension`.
async fn published_configuration(
    router: &smithy_server_runtime::MultiServiceRouter,
    extension: &str,
) -> Value {
    let (status, read) = call(
        router,
        "GET",
        &format!("/extensions/{}", uri_label(extension)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {extension:?}: read the published extension, got {status} {read}"
    );
    read["configuration"].clone()
}

/// A value inside the constraints the declared `definition` states, for a setting a request
/// submits a value for: the union member names the type, and a group's value is the object of
/// its own settings' values.
fn declared_value(definition: &Value) -> Value {
    if let Some(string) = definition.get("string") {
        if let Some(first) = string["enum"].as_array().and_then(|values| values.first()) {
            return first.clone();
        }
        let min = string["minLength"]
            .as_u64()
            .and_then(|min| usize::try_from(min).ok())
            .unwrap_or(1);
        return json!("a".repeat(min.max(4)));
    }
    if let Some(integer) = definition.get("integer") {
        let value = integer["default"]
            .as_i64()
            .or_else(|| integer["min"].as_i64())
            .unwrap_or(1);
        return json!(value);
    }
    if let Some(float) = definition.get("float") {
        let value = float["default"]
            .as_f64()
            .or_else(|| float["min"].as_f64())
            .unwrap_or(1.5);
        return json!(value);
    }
    if definition.get("boolean").is_some() {
        return json!(true);
    }
    if definition.get("array").is_some() {
        return json!([]);
    }
    if let Some(group) = definition.get("group") {
        return settings_document(&group["settings"]);
    }
    panic!("a setting definition is one union member, got {definition}")
}

/// A `settings` document submitting a value for every setting in `declared`.
fn settings_document(declared: &Value) -> Value {
    let mut document = serde_json::Map::new();
    for setting in declared.as_array().cloned().unwrap_or_default() {
        let id = setting["id"]
            .as_str()
            .unwrap_or_else(|| panic!("a declared setting states its id, got {setting}"))
            .to_string();
        document.insert(id, declared_value(&setting["definition"]));
    }
    Value::Object(document)
}

/// Every capability path `declared` makes approvable, under `prefix`: a capability id at the
/// top level, and a dotted path for one declared inside a group setting.
fn capability_paths(configuration: &Value, prefix: &str) -> Vec<String> {
    let path = |id: &str| match prefix.is_empty() {
        true => id.to_string(),
        false => format!("{prefix}.{id}"),
    };
    let mut paths: Vec<String> = configuration["capabilities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|capability| capability["id"].as_str().map(path))
        .collect();
    for setting in configuration["settings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        if let (Some(group), Some(id)) = (setting["definition"].get("group"), setting["id"].as_str())
        {
            paths.extend(capability_paths(group, &path(id)));
        }
    }
    paths
}

/// The members of a settings document, as dotted paths of its leaves.
fn leaves(document: &Value, prefix: &str) -> Vec<(String, Value)> {
    match document.as_object() {
        None => vec![(prefix.to_string(), document.clone())],
        Some(members) => members
            .iter()
            .flat_map(|(name, value)| {
                let path = match prefix.is_empty() {
                    true => name.clone(),
                    false => format!("{prefix}.{name}"),
                };
                leaves(value, &path)
            })
            .collect(),
    }
}

/// The value at the dotted `path` of `document`.
fn at_path<'a>(document: &'a Value, path: &str) -> &'a Value {
    path.split('.')
        .fold(document, |value, segment| &value[segment])
}

/// RULE: every setting id and every capability path the published release declares is
/// accepted by a create — the one the catalog reports is the one the ingress validates
/// against.
///
/// One case per published extension, each submitting a value for every setting its release
/// declares (including the members of a group setting) and approving every capability path it
/// declares (including a capability declared inside a group, named by its dotted path).
#[tokio::test]
async fn every_published_setting_and_capability_path_is_accepted_by_a_create() {
    let router = emulator();
    let published = published_extension_ids(&router).await;
    assert!(
        published.len() > 1,
        "the seeded catalog publishes more than one extension, got {published:?}"
    );
    for (row, extension) in published.iter().enumerate() {
        let configuration = published_configuration(&router, extension).await;
        let settings = settings_document(&configuration["settings"]);
        let approve = capability_paths(&configuration, "");
        assert!(
            !approve.is_empty(),
            "case {extension:?}: the release declares a capability to approve, got \
             {configuration}"
        );

        let profile = format!("published-schema-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(
            &router,
            &profile,
            extension,
            json!({ "settings": settings, "approve": approve }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {extension:?}: the published schema is accepted, got {status} {entry}"
        );

        for (path, value) in leaves(&settings, "") {
            assert_eq!(
                at_path(&entry["effectiveSettings"], &path),
                &value,
                "case {extension:?}: the submitted value for {path:?} is in force, got {entry}"
            );
        }
        let mut approved: Vec<String> = entry["approvedCapabilities"]
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        approved.sort_unstable();
        let mut expected = capability_paths(&configuration, "");
        expected.sort_unstable();
        assert_eq!(
            approved, expected,
            "case {extension:?}: every declared path is approved, got {entry}"
        );

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {extension:?}: read it back, got {read}");
        assert_eq!(
            read, entry,
            "case {extension:?}: a read reports the entry the create made"
        );
    }
}

/// One binding of the Secrets Manager extension: what the request carries beside its
/// `extensionIdentifier`.
struct SecretsBinding {
    case: &'static str,
    /// The `settings` the request carries, or `Value::Null` for none at all.
    settings: Value,
    /// The capability paths the request approves.
    approve: Vec<&'static str>,
}

/// RULE: the Secrets Manager extension's published schema — its `security` group holding an
/// `ssrfToken`, and the capability it requires at the path `secretsmanager` — is accepted,
/// whether a request carries the setting, the approval, or both.
///
/// The rows differ along WHAT the request carries (the approval alone, the approval beside
/// the setting, the setting beside another declared setting) and along the FORM of the token
/// (a 32-character hex token, a short one, and one at the longest length the declared setting
/// admits), so neither refusal can come back for any of them. Every row approves the
/// capability the release declares as mandatory, which a binding has to approve.
#[tokio::test]
async fn the_secrets_manager_extension_accepts_its_published_security_setting() {
    let hex32 = "0f8b4c2d9e1a47f3b6c05d82ae71394c";
    let longest = "t".repeat(256);
    for (row, SecretsBinding {
        case,
        settings,
        approve,
    }) in [
        SecretsBinding {
            case: "the required capability at its published path, with nothing submitted",
            settings: Value::Null,
            approve: vec!["secretsmanager"],
        },
        SecretsBinding {
            case: "the security group's token beside a declared boolean setting",
            settings: json!({ "security": { "ssrfToken": hex32 }, "refreshOnStart": false }),
            approve: vec!["secretsmanager"],
        },
        SecretsBinding {
            case: "the published capability path and the published security setting",
            settings: json!({ "security": { "ssrfToken": hex32 } }),
            approve: vec!["secretsmanager"],
        },
        SecretsBinding {
            case: "a short token, beside another declared setting",
            settings: json!({ "cacheTtlSeconds": 60, "security": { "ssrfToken": "a1b2" } }),
            approve: vec!["secretsmanager"],
        },
        SecretsBinding {
            case: "a token at the longest length the declared setting admits",
            settings: json!({ "security": { "ssrfToken": longest } }),
            approve: vec!["secretsmanager"],
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("secrets-binding-{row:02}");
        create_profile(&router, &profile).await;
        let mut request = json!({ "approve": approve });
        if !settings.is_null() {
            request["settings"] = settings.clone();
        }
        let (status, entry) = create_entry(&router, &profile, SECRETS_EXTENSION, request).await;
        assert_eq!(
            status,
            201,
            "case {case:?}: expected 201, got {status} {entry} (semanticError {:?})",
            semantic_error(&entry)
        );
        assert_ne!(
            error_code(&entry),
            "ValidationException",
            "case {case:?}: got {entry}"
        );

        if let Some(token) = settings["security"]["ssrfToken"].as_str() {
            assert_eq!(
                entry["effectiveSettings"]["security"]["ssrfToken"],
                json!(token),
                "case {case:?}: the submitted token is in force, got {entry}"
            );
        }
        for path in &approve {
            assert!(
                entry["approvedCapabilities"][path].is_object(),
                "case {case:?}: {path:?} is approved with the specification the release \
                 declares, got {entry}"
            );
        }

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read it back, got {read}");
        assert_eq!(
            read["effectiveSettings"], entry["effectiveSettings"],
            "case {case:?}: a read reports the same settings in force, got {read}"
        );
        assert_eq!(
            read["approvedCapabilities"], entry["approvedCapabilities"],
            "case {case:?}: a read reports the same approvals, got {read}"
        );
    }
}

/// RULE: the checks are about what the release DECLARES, so a setting id and a capability
/// path the published schema does not declare are still refused — the acceptance above is not
/// the checks being switched off.
#[tokio::test]
async fn a_setting_or_capability_the_release_does_not_declare_is_still_refused() {
    for (case, request, expected) in [
        (
            "a setting id no release declares",
            json!({ "settings": { "ssrfToken": "0f8b4c2d" } }),
            ("UNKNOWN_SETTING", "settings.ssrfToken".to_string()),
        ),
        (
            "the group's member submitted as a top-level setting",
            json!({ "settings": { "security": { "ssrfToken": "0f8b" } }, "approve": ["security"] }),
            ("UNKNOWN_CAPABILITY", "approve".to_string()),
        ),
        (
            "a capability path the release no longer declares",
            json!({ "approve": ["awsAccess"] }),
            ("UNKNOWN_CAPABILITY", "approve".to_string()),
        ),
    ] {
        let router = emulator();
        let profile = "undeclared-schema";
        create_profile(&router, profile).await;
        let (status, refused) = create_entry(&router, profile, SECRETS_EXTENSION, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: got {refused}"
        );
        let (problem, item) = semantic_error(&refused)
            .unwrap_or_else(|| panic!("case {case:?}: no semanticError in {refused}"));
        assert_eq!(
            (problem.as_str(), item.clone()),
            (expected.0, expected.1.clone()),
            "case {case:?}: got {refused}"
        );
    }
}
