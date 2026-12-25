// SPDX-License-Identifier: CC0-1.0

//! The approval gate a binding has to pass, and which conflict blocks a second binding of one
//! extension.
//!
//! The rules under test:
//!
//! * a capability an extension declares as MANDATORY ("Whether this capability is mandatory
//!   for the extension to function") must be approved by the request that binds the
//!   extension, because "Capabilities must be explicitly approved by the deployer before the
//!   extension can use them" — a create that leaves one unapproved is the modelled
//!   `ValidationException`, carrying one `semanticError` per mandatory capability it left
//!   out, and stores nothing;
//! * a profile holds one entry per extension, so what blocks a second binding of an extension
//!   the profile already has is the ENTRY that already binds it — the `dependencyState`
//!   conflict — whatever name the request asks for, including the name it takes by default
//!   from the extension's id. A name an entry of ANOTHER extension holds is the different
//!   rule, and stays the `duplicateValue` conflict.
//!
//! Driven from the catalog itself (`ListExtensions` for the ids, `GetExtension` for what each
//! release declares), so every published extension is a case and nothing here restates the
//! seeded declarations.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_entry, create_profile, dependency_state, duplicate_value, emulator, error_code,
    error_message, id_of, published_extension_ids, required_capability_paths, uri_label,
    CACHE_EXTENSION, PARAMETERS_EXTENSION, SECRETS_EXTENSION,
};

/// The summary every `ValidationException` of this service carries.
const VALIDATION_SUMMARY: &str = "Invalid request";

/// The summary every `ConflictException` of this service carries.
const CONFLICT_SUMMARY: &str = "Conflicting request";

/// Every `semanticError` a `ValidationException` reports, as `(problem, item, value)` in the
/// order it reported them.
fn semantic_errors(body: &Value) -> Vec<(String, String, String)> {
    let member = |error: &Value, name: &str| {
        error
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    body.get("errors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|error| error.get("semanticError").cloned())
        .map(|error| {
            (
                member(&error, "problem"),
                member(&error, "item"),
                member(&error, "value"),
            )
        })
        .collect()
}

/// The name an entry takes when the request states none: "Defaults to the name in the
/// extension's id", the part after the namespace.
fn default_entry_name(extension: &str) -> &str {
    extension
        .split_once(':')
        .map_or(extension, |(_, name)| name)
}

/// How many entries the profile `profile` holds, as the profile itself and its listing report
/// it. Panics unless the two agree, so "stores nothing" is checked through both readers.
async fn entry_count(router: &MultiServiceRouter, profile: &str) -> usize {
    let (status, read) = call(router, "GET", &format!("/profiles/{profile}"), None).await;
    assert_eq!(status, 200, "read the profile {profile}, got {read}");
    let (status, listed) = call(
        router,
        "GET",
        &format!("/profiles/{profile}/entries"),
        None,
    )
    .await;
    assert_eq!(status, 200, "list the entries of {profile}, got {listed}");
    let listed_count = listed["items"]
        .as_array()
        .map(|items| items.len())
        .unwrap_or_default();
    assert_eq!(
        read["entryCount"],
        json!(listed_count),
        "the profile's own count and its listing agree, got {read} and {listed}"
    );
    listed_count
}

/// RULE: a binding that leaves a mandatory capability of its extension unapproved is refused
/// with the modelled `ValidationException` — the fixed summary, the `@required` reason, and
/// one `semanticError` per mandatory capability the request left out, each naming `approve`
/// and the capability's own path — and stores nothing.
///
/// One case per published extension × the ways a request can leave the approval out: no
/// `approve` member at all, an empty list, and a list that approves only a capability the
/// release declares as OPTIONAL (where it declares one). Every path and every expectation is
/// read from `GetExtension`, so an extension added to the catalog is a case here too.
#[tokio::test]
async fn a_binding_that_leaves_a_mandatory_capability_unapproved_is_refused() {
    let router = emulator();
    let published = published_extension_ids(&router).await;
    assert!(
        published.len() > 1,
        "the seeded catalog publishes more than one extension, got {published:?}"
    );
    let mut row = 0;
    for extension in &published {
        let mandatory = required_capability_paths(&router, extension).await;
        assert!(
            !mandatory.is_empty(),
            "case {extension:?}: the release declares a mandatory capability, so the gate has \
             something to require"
        );
        // Every way of asking for the binding without approving what it requires: the member
        // absent, the member present and empty, and only an optional capability approved.
        let mut requests = vec![
            ("no approve member at all", json!({})),
            ("an empty approve list", json!({ "approve": [] })),
        ];
        let optional: Vec<String> = all_capability_paths(&router, extension)
            .await
            .into_iter()
            .filter(|path| !mandatory.contains(path))
            .collect();
        if !optional.is_empty() {
            requests.push((
                "only an optional capability approved",
                json!({ "approve": optional }),
            ));
        }

        for (form, request) in requests {
            let case = format!("{extension} with {form}");
            let profile = format!("approval-gate-{row:02}");
            row += 1;
            create_profile(&router, &profile).await;
            let mut body = request;
            body["extensionIdentifier"] = json!(extension);
            let (status, refused) = call(
                &router,
                "POST",
                &format!("/profiles/{profile}/entries"),
                Some(&body),
            )
            .await;

            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case:?}: got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                VALIDATION_SUMMARY,
                "case {case:?}: got {refused}"
            );
            assert_eq!(
                refused["reason"],
                json!("FIELD_VALIDATION_FAILED"),
                "case {case:?}: got {refused}"
            );
            let expected: Vec<(String, String, String)> = mandatory
                .iter()
                .map(|path| {
                    (
                        "REQUIRED_CAPABILITY_REQUIRES_APPROVAL".to_string(),
                        "approve".to_string(),
                        path.clone(),
                    )
                })
                .collect();
            assert_eq!(
                semantic_errors(&refused),
                expected,
                "case {case:?}: one error per unapproved mandatory capability, got {refused}"
            );

            // Nothing was stored: neither the profile nor a read of the name the entry would
            // have taken knows anything about it.
            assert_eq!(
                entry_count(&router, &profile).await,
                0,
                "case {case:?}: the refused create stored nothing"
            );
            let (status, read) = call(
                &router,
                "GET",
                &format!(
                    "/profiles/{profile}/entries/{}",
                    uri_label(default_entry_name(extension))
                ),
                None,
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: the entry's default name resolves to nothing, got {read}"
            );
            assert_eq!(
                error_code(&read),
                "ResourceNotFoundException",
                "case {case:?}: got {read}"
            );
        }
    }
}

/// Every capability path the release of `extension` declares, mandatory or not, read from
/// `GetExtension`.
async fn all_capability_paths(router: &MultiServiceRouter, extension: &str) -> Vec<String> {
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
    fn walk(configuration: &Value, prefix: &str, paths: &mut Vec<String>) {
        let path = |id: &str| match prefix.is_empty() {
            true => id.to_string(),
            false => format!("{prefix}.{id}"),
        };
        for capability in configuration["capabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if let Some(id) = capability["id"].as_str() {
                paths.push(path(id));
            }
        }
        for setting in configuration["settings"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if let (Some(group), Some(id)) =
                (setting["definition"].get("group"), setting["id"].as_str())
            {
                walk(group, &path(id), paths);
            }
        }
    }
    let mut paths = Vec::new();
    walk(&read["configuration"], "", &mut paths);
    paths
}

/// RULE: approving exactly the mandatory capabilities is what the gate asks for, so such a
/// binding is created and reports each approved capability with the specification its release
/// declares.
///
/// The counterpart of the refusal above, one case per published extension: the gate is a
/// requirement on the request, not a refusal of every binding.
#[tokio::test]
async fn a_binding_that_approves_the_mandatory_capabilities_is_created() {
    let router = emulator();
    for (row, extension) in published_extension_ids(&router).await.iter().enumerate() {
        let mandatory = required_capability_paths(&router, extension).await;
        let profile = format!("approval-granted-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(
            &router,
            &profile,
            extension,
            json!({ "approve": mandatory.clone() }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {extension:?}: expected 201, got {status} {entry}"
        );
        for path in &mandatory {
            assert!(
                entry["approvedCapabilities"][path].is_object(),
                "case {extension:?}: {path:?} is approved with the specification the release \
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
        assert_eq!(status, 200, "case {extension:?}: read it back, got {read}");
        assert_eq!(
            read["approvedCapabilities"], entry["approvedCapabilities"],
            "case {extension:?}: a read reports the same approvals, got {read}"
        );
    }
}

/// One second binding asked of a profile that already holds an entry, and the conflict member
/// it is answered with.
struct SecondBinding {
    case: &'static str,
    /// The extension the second request binds.
    extension: &'static str,
    /// The `name` the second request states, or `None` for the name it takes by default.
    name: Option<&'static str>,
    /// Whether the conflict is expected to name the entry already binding the extension
    /// (`dependencyState`) rather than the field whose value is taken (`duplicateValue`).
    blocked_by_the_entry: bool,
}

/// RULE: a request for an extension the profile already binds is refused for the EXISTING
/// ENTRY — `dependencyState` naming it, with the problem it causes — whatever name the
/// request asks for, while a name an entry of another extension holds stays the
/// `duplicateValue` conflict on that field.
///
/// The rows differ along what the second request asks for: the defaulted name (which the
/// bound entry necessarily holds too), an explicit free name, an explicit name the bound entry
/// holds, and another extension under the taken name — the one row the field rule still owns.
#[tokio::test]
async fn an_already_bound_extension_is_refused_for_the_entry_that_binds_it() {
    for (row, SecondBinding {
        case,
        extension,
        name,
        blocked_by_the_entry,
    }) in [
        SecondBinding {
            case: "the same extension under the name it takes by default",
            extension: SECRETS_EXTENSION,
            name: None,
            blocked_by_the_entry: true,
        },
        SecondBinding {
            case: "the same extension under a name no entry holds",
            extension: SECRETS_EXTENSION,
            name: Some("free-name"),
            blocked_by_the_entry: true,
        },
        SecondBinding {
            case: "the same extension under the name the bound entry holds",
            extension: SECRETS_EXTENSION,
            name: Some("secretsmanager"),
            blocked_by_the_entry: true,
        },
        SecondBinding {
            case: "another extension under the name the bound entry holds",
            extension: PARAMETERS_EXTENSION,
            name: Some("secretsmanager"),
            blocked_by_the_entry: false,
        },
        SecondBinding {
            case: "a third extension under the name the bound entry holds",
            extension: CACHE_EXTENSION,
            name: Some("secretsmanager"),
            blocked_by_the_entry: false,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("second-binding-{row:02}");
        create_profile(&router, &profile).await;
        // The first entry: the Secrets Manager extension under the name it defaults to.
        let (status, first) = create_entry(&router, &profile, SECRETS_EXTENSION, json!({})).await;
        assert_eq!(status, 201, "case {case:?}: the first entry, got {first}");
        let first_id = id_of(&first);
        assert_eq!(
            first["name"],
            json!(default_entry_name(SECRETS_EXTENSION)),
            "case {case:?}: the first entry took its default name, got {first}"
        );

        let mut request = json!({});
        if let Some(name) = name {
            request["name"] = json!(name);
        }
        let (status, refused) = create_entry(&router, &profile, extension, request).await;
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
            CONFLICT_SUMMARY,
            "case {case:?}: got {refused}"
        );
        match blocked_by_the_entry {
            true => {
                assert_eq!(
                    dependency_state(&refused),
                    Some((
                        "ProfileEntry".to_string(),
                        first_id.clone(),
                        "EXTENSION_ALREADY_IN_PROFILE".to_string(),
                    )),
                    "case {case:?}: the conflict names the entry that already binds the \
                     extension, got {refused}"
                );
                assert_eq!(
                    duplicate_value(&refused),
                    None,
                    "case {case:?}: exactly one conflict member is set, got {refused}"
                );
            }
            false => {
                assert_eq!(
                    duplicate_value(&refused),
                    Some((
                        "name".to_string(),
                        name.unwrap_or_default().to_string(),
                        first_id.clone(),
                    )),
                    "case {case:?}: the conflict names the field whose value is taken, got \
                     {refused}"
                );
                assert_eq!(
                    dependency_state(&refused),
                    None,
                    "case {case:?}: exactly one conflict member is set, got {refused}"
                );
            }
        }

        assert_eq!(
            entry_count(&router, &profile).await,
            1,
            "case {case:?}: the refused create stored nothing"
        );
    }
}
