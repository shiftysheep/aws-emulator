// SPDX-License-Identifier: CC0-1.0

//! The primary identifier Cloud Control API hands back for an AWS AppConfig resource whose
//! registry schema points `primaryIdentifier` at SEVERAL properties — each of them a value the
//! owning service mints rather than one the desired state carries.
//!
//! RULE: the primary identifier of a resource is the values of the pointers its type's schema
//! declares, in the order that schema lists them, joined by the registry's `|` delimiter —
//! whichever side minted those values — and that one value is what the create reports and what
//! `GetResource`, `UpdateResource` and `DeleteResource` take back.
//!
//! The `AWS::AppConfig::*` types are where the second half of that rule bites: none of them
//! carries its identifier in the desired state (every id property its schema declares is
//! `readOnly`, and a hosted configuration version's last pointer is a NUMBER the profile
//! allocates), so the identifier can only be assembled from what the owning store assigned —
//! and the segments have to be the ones AWS AppConfig's own API addresses the resource by, or
//! the resource is created and then unreachable through either API.
//!
//! The rows differ along what the rule generalises over: how many pointers the schema declares
//! (one, two, three), what a segment is (an id the store minted, a version number it
//! allocated), which parent the resource hangs under, and how many versions the profile already
//! holds when the create arrives.

use serde_json::{json, Value};

use super::emulator::{
    code, message, properties_of, text, Emulator, STATUS_FAILED, STATUS_SUCCESS,
};

/// The type whose schema points `primaryIdentifier` at ONE property, the id AWS AppConfig
/// minted (`/properties/ApplicationId`) — the control the compound rows are read against.
const APPLICATION: &str = "AWS::AppConfig::Application";

/// The type whose schema points it at the application and the environment
/// (`[/properties/ApplicationId, /properties/EnvironmentId]`).
const ENVIRONMENT: &str = "AWS::AppConfig::Environment";

/// The type whose schema points it at the application and the profile
/// (`[/properties/ApplicationId, /properties/ConfigurationProfileId]`).
const PROFILE: &str = "AWS::AppConfig::ConfigurationProfile";

/// The type whose schema points it at the application, the profile and the version number
/// (`[/properties/ApplicationId, /properties/ConfigurationProfileId,
/// /properties/VersionNumber]`).
const HOSTED_VERSION: &str = "AWS::AppConfig::HostedConfigurationVersion";

/// The `LocationUri` of a profile whose configuration AWS AppConfig itself hosts, which is the
/// only store a hosted configuration version lives in.
const HOSTED: &str = "hosted";

/// The media type the versions below are written under.
const CONTENT_TYPE: &str = "application/json";

/// The delimiter the registry joins the segments of a compound primary identifier with.
const DELIMITER: char = '|';

/// The segments one reported identifier is made of.
fn segments(identifier: &str) -> Vec<&str> {
    identifier.split(DELIMITER).collect()
}

/// The value a resource model carries at `property`, as the identifier's segment spells it: a
/// segment travels as text, so a property the schema declares as a number names the resource by
/// its digits.
fn segment_of(model: &Value, property: &str) -> String {
    match &model[property] {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

/// The desired state of one hosted configuration version of `profile_id`.
fn version_model(application_id: &str, profile_id: &str, content: &Value) -> Value {
    json!({
        "ApplicationId": application_id,
        "ConfigurationProfileId": profile_id,
        "Content": content.to_string(),
        "ContentType": CONTENT_TYPE,
    })
}

/// The desired state of one configuration profile of `application_id` on the hosted store.
fn profile_model(application_id: &str, name: &str) -> Value {
    json!({
        "ApplicationId": application_id,
        "Name": name,
        "LocationUri": HOSTED,
    })
}

/// One resource the rule is read against: what this API reported for it, and what its type's
/// schema declares the identifier of such a resource to be.
struct Row<'a> {
    /// Which case the row is, named in every assertion it fails.
    case: &'a str,
    /// The type whose schema declares the pointers below.
    type_name: &'a str,
    /// The primary identifier the create reported for the resource.
    identifier: &'a str,
    /// The properties that schema points `primaryIdentifier` at, in the order it lists them.
    pointers: &'a [&'a str],
    /// The identifier of the parent the resource hangs under, for a type whose identifier
    /// EMBEDS it.
    parent: Option<&'a str>,
    /// The last segment, where the owning store's own allocation fixes which value it is.
    allocated: Option<&'a str>,
}

#[tokio::test]
async fn an_appconfig_resource_answers_to_its_schemas_pointers_joined_by_the_delimiter() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(APPLICATION, &json!({ "Name": "cc-identifiers" }))
        .await;

    // An environment and a profile are independent children of the application, so the two
    // creates are started together and waited for afterwards.
    let children = [
        (
            ENVIRONMENT,
            json!({ "ApplicationId": application, "Name": "cc-identifiers-env" }),
        ),
        (PROFILE, profile_model(&application, "cc-identifiers-profile")),
    ];
    let mut tokens = Vec::new();
    for (type_name, desired) in &children {
        let accepted = emulator.create_ok(type_name, desired, None).await;
        tokens.push(text(&accepted, "RequestToken"));
    }
    let mut assigned = Vec::new();
    for token in &tokens {
        assigned.push(text(&emulator.settled(token).await, "Identifier"));
    }
    let [environment, profile] = <[String; 2]>::try_from(assigned)
        .expect("one identifier per child create");
    let profile_id = segments(&profile)
        .last()
        .copied()
        .expect("the profile answers to at least one segment")
        .to_string();

    // Two versions of the same profile: the number is the profile's to allocate, so the second
    // create has to be the one that learns it took the version after the first.
    let first_content = json!({ "flag": true });
    let second_content = json!({ "flag": false });
    let first = emulator
        .provision(
            HOSTED_VERSION,
            &version_model(&application, &profile_id, &first_content),
        )
        .await;
    let second = emulator
        .provision(
            HOSTED_VERSION,
            &version_model(&application, &profile_id, &second_content),
        )
        .await;

    let rows: [Row; 5] = [
        Row {
            case: "an application: one pointer, the id the owning store minted",
            type_name: APPLICATION,
            identifier: &application,
            pointers: &["ApplicationId"],
            parent: None,
            allocated: None,
        },
        Row {
            case: "an environment: the application id and the environment id",
            type_name: ENVIRONMENT,
            identifier: &environment,
            pointers: &["ApplicationId", "EnvironmentId"],
            parent: Some(&application),
            allocated: None,
        },
        Row {
            case: "a configuration profile: the application id and the profile id",
            type_name: PROFILE,
            identifier: &profile,
            pointers: &["ApplicationId", "ConfigurationProfileId"],
            parent: Some(&application),
            allocated: None,
        },
        Row {
            case: "the first hosted version: both parent ids and the version number",
            type_name: HOSTED_VERSION,
            identifier: &first,
            pointers: &["ApplicationId", "ConfigurationProfileId", "VersionNumber"],
            parent: Some(&profile),
            allocated: Some("1"),
        },
        Row {
            case: "the second hosted version of the same profile",
            type_name: HOSTED_VERSION,
            identifier: &second,
            pointers: &["ApplicationId", "ConfigurationProfileId", "VersionNumber"],
            parent: Some(&profile),
            allocated: Some("2"),
        },
    ];

    for Row {
        case,
        type_name,
        identifier,
        pointers,
        parent,
        allocated,
    } in rows
    {
        let parts = segments(identifier);
        assert_eq!(
            parts.len(),
            pointers.len(),
            "case {case:?}: expected one segment per declared pointer {pointers:?}, got \
             {identifier:?}"
        );
        assert!(
            parts.iter().all(|part| !part.is_empty()),
            "case {case:?}: every segment names a part of the resource, got {identifier:?}"
        );
        if let Some(parent) = parent {
            assert!(
                identifier.starts_with(&format!("{parent}{DELIMITER}")),
                "case {case:?}: expected the parent's identifier {parent:?} at the front, got \
                 {identifier:?}"
            );
        }
        if let Some(last) = allocated {
            assert_eq!(
                parts.last().copied(),
                Some(last),
                "case {case:?}: expected the allocated segment {last:?}, got {identifier:?}"
            );
        }

        // That one value is what the read takes back, and the resource it resolves reports the
        // same identifier — assembled from the model's own identifier properties, which is the
        // owning store's record rather than anything this answer made up.
        let fetched = emulator
            .cc_ok(
                "GetResource",
                json!({ "TypeName": type_name, "Identifier": identifier }),
            )
            .await;
        let described = &fetched["ResourceDescription"];
        assert_eq!(
            text(described, "Identifier"),
            identifier,
            "case {case:?}: expected the read to report the identifier it was given, got \
             {fetched:?}"
        );
        let model = properties_of(described);
        for (pointer, part) in pointers.iter().zip(&parts) {
            assert_eq!(
                segment_of(&model, pointer),
                *part,
                "case {case:?}: expected the model's {pointer:?} to be the segment {part:?}, \
                 got {model:?}"
            );
        }
        let listed = emulator.walk(type_name, None).await;
        assert!(
            listed.iter().any(|held| held == identifier),
            "case {case:?}: expected the listing to report {identifier:?}, got {listed:?}"
        );
    }

    // And the segments address the resource in AWS AppConfig's own API, which is what makes the
    // identifier a handle rather than a label: the version number of each identifier reads back
    // the bytes that create wrote.
    for (case, identifier, expected) in [
        ("the first hosted version", &first, &first_content),
        ("the second hosted version", &second, &second_content),
    ] {
        let parts = segments(identifier);
        let (status, held) = emulator
            .appconfig(
                "GET",
                &format!(
                    "/applications/{}/configurationprofiles/{}/hostedconfigurationversions/{}",
                    parts[0], parts[1], parts[2]
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: AWS AppConfig must hold the version {identifier:?} names, got \
             {status} with body {held:?}"
        );
        assert_eq!(
            &held, expected,
            "case {case:?}: expected the content this create wrote, got {held:?}"
        );
    }
}

#[tokio::test]
async fn the_composite_identifier_is_what_a_change_and_a_removal_take_back() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(APPLICATION, &json!({ "Name": "cc-identifier-handles" }))
        .await;
    let profile = emulator
        .provision(PROFILE, &profile_model(&application, "cc-handles-profile"))
        .await;
    let profile_id = segments(&profile)
        .last()
        .copied()
        .expect("the profile answers to at least one segment")
        .to_string();
    let version = emulator
        .provision(
            HOSTED_VERSION,
            &version_model(&application, &profile_id, &json!({ "flag": true })),
        )
        .await;

    // A reference of the right shape that names no resource of the type resolves to nothing, so
    // the refusal below is a LOOKUP's answer and the acceptance above is not blanket. What the
    // refusal NAMES the resource as is the handler's business — for a type identified by a
    // combination of properties, the identifier object its schema declares
    // (`handler_named_identifier_is_one_json_value`) — so what this case reads out of it is the
    // segment that resolved nothing.
    let (status, body) = emulator
        .update(
            PROFILE,
            &format!("{application}{DELIMITER}zzzz999"),
            &json!([{ "op": "add", "path": "/Description", "value": "nothing" }]),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "a profile nothing holds must not resolve, got {status} with body {body:?}"
    );
    assert_eq!(
        code(&body),
        "ResourceNotFoundException",
        "unexpected error code in {body:?}"
    );
    assert!(
        message(&body).contains("zzzz999") && message(&body).contains(application.as_str()),
        "expected the refusal to name the reference it could not resolve, got {:?}",
        message(&body)
    );

    // The profile's own composite identifier RESOLVES the profile: the patch reaches it, and
    // AWS AppConfig's own read reports what the patch wrote.
    let changed = emulator
        .update_and_settle(
            PROFILE,
            &profile,
            &json!([{ "op": "add", "path": "/Description", "value": "patched here" }]),
        )
        .await;
    assert_eq!(
        text(&changed, "Identifier"),
        profile,
        "expected the change to name the resource by the identifier it was addressed by, got \
         {changed:?}"
    );
    let held = emulator
        .appconfig_ok(
            "GET",
            &format!("/applications/{application}/configurationprofiles/{profile_id}"),
            None,
        )
        .await;
    assert_eq!(
        text(&held, "Description"),
        "patched here",
        "expected AWS AppConfig to hold the description the patch wrote, got {held:?}"
    );

    // The version's three-part identifier removes the version: the request reaches a TERMINAL
    // event rather than polling forever, and the owning service no longer holds it.
    let removed = emulator.delete_and_settle(HOSTED_VERSION, &version).await;
    assert_eq!(
        text(&removed, "OperationStatus"),
        STATUS_SUCCESS,
        "expected the delete to reach a terminal success, got {removed:?}"
    );
    let parts = segments(&version);
    let version_path = format!(
        "/applications/{}/configurationprofiles/{}/hostedconfigurationversions/{}",
        parts[0], parts[1], parts[2]
    );
    let (status, body) = emulator.appconfig("GET", &version_path, None).await;
    assert_eq!(
        status, 404,
        "AWS AppConfig must no longer hold the deleted version, got {status} with body {body:?}"
    );
    let (status, body) = emulator.get(HOSTED_VERSION, &version).await;
    assert_eq!(
        status, 400,
        "the deleted version must resolve to nothing, got {status} with body {body:?}"
    );

    // A second removal of the same identifier is the owning handler's not-found verdict, which
    // the caller polls the request token to — again terminal.
    let (status, body) = emulator.delete(HOSTED_VERSION, &version).await;
    assert_eq!(
        status, 200,
        "a repeated delete is accepted and judged by the handler, got {status} with body \
         {body:?}"
    );
    let again = emulator
        .terminal(&text(&body["ProgressEvent"], "RequestToken"))
        .await;
    assert_eq!(
        (
            text(&again, "OperationStatus"),
            text(&again, "ErrorCode")
        ),
        (STATUS_FAILED.to_string(), "NotFound".to_string()),
        "expected the repeated delete to fail as not found, got {again:?}"
    );

    // The profile itself answers to its own two-part identifier the same way, with the version
    // it held gone.
    let gone = emulator.delete_and_settle(PROFILE, &profile).await;
    assert_eq!(
        text(&gone, "OperationStatus"),
        STATUS_SUCCESS,
        "expected the profile's delete to reach a terminal success, got {gone:?}"
    );
    let (status, body) = emulator
        .appconfig(
            "GET",
            &format!("/applications/{application}/configurationprofiles/{profile_id}"),
            None,
        )
        .await;
    assert_eq!(
        status, 404,
        "AWS AppConfig must no longer hold the deleted profile, got {status} with body {body:?}"
    );
}
