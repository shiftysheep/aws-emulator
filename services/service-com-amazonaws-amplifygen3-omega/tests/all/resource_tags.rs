// SPDX-License-Identifier: CC0-1.0

//! The tagging surface's read: `ListTagsForResource` over the resources this service
//! stores tags on.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`](smithy_server_runtime::MultiServiceRouter::dispatch),
//! so the `restJson1` protocol, the boundary constraint validation and the handlers all
//! run — and asserts the response BODY.
//!
//! The rules under test:
//!
//! * `ListTagsForResource` reports the tags the resource its `resourceArn` addresses
//!   CARRIES, as the create that stored them gave them, and `Tags` being `@required`
//!   means a resource carrying none is reported with an empty map;
//! * an ARN this service holds no resource under — of another service, of a name never
//!   created, or of one deleted since — is the modelled 404;
//! * the ARN's own `@length` bound decides which refusal a read that resolves to nothing
//!   gets: a value inside the bound is the 404, and only a value outside it is the
//!   `ValidationException` (HTTP 400);
//! * the read is a READ: it leaves what every later caller sees exactly as it was, so a
//!   repeated read agrees with the first and a refused read mints nothing under the ARN it
//!   was refused for.
//!
//! The model these cases quote:
//!
//! * `smithy_query(query="operation",operation="ListTagsForResource",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")`
//!   — `GET /tags/{resourceArn}`, the required `resourceArn` label with its
//!   `@length(min: 20, max: 512)`, the required `Tags` output,
//!   `ResourceNotFoundException` (HTTP 404) and `ValidationException` (HTTP 400).

use serde_json::{json, Value};

use crate::git_repository_file_read::{percent_encoded, Emulator, Reply, REGION};

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The names `CreateApp` gives the two environments it creates, from
/// `state::default_environment_name`.
const PRODUCTION_ENVIRONMENT: &str = "production";

/// The IAM role an environment runs under. Any value within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(app_name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{app_name}")
}

/// The smallest `CreateApp` request for `app_name`, carrying `tags` when the case gives
/// some.
fn create_app_request(app_name: &str, tags: Option<Value>) -> Value {
    let mut request = json!({
        "AppName": app_name,
        "DefaultEnvironmentsConfiguration": [
            {
                "EnvironmentType": "PRODUCTION",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name)},
            },
            {
                "EnvironmentType": "PREVIEW",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name)},
            },
        ],
    });
    if let Some(tags) = tags {
        request["Tags"] = tags;
    }
    request
}

/// `CreateApp`: `POST /apps`.
async fn create_app(emulator: &Emulator, app_name: &str, tags: Option<Value>) {
    emulator
        .send_with("POST", "/apps", Some(&create_app_request(app_name, tags)))
        .await
        .ok(&format!("CreateApp {app_name}"));
}

/// `CreateEnvironment`: `POST /apps/{AppName}/environments`.
async fn create_environment(
    emulator: &Emulator,
    app_name: &str,
    environment_name: &str,
    tags: Option<Value>,
) {
    let mut request = json!({
        "EnvironmentName": environment_name,
        "EnvironmentRoleArn": role_arn(app_name),
    });
    if let Some(tags) = tags {
        request["Tags"] = tags;
    }
    emulator
        .send_with(
            "POST",
            &format!("/apps/{app_name}/environments"),
            Some(&request),
        )
        .await
        .ok(&format!("CreateEnvironment {app_name}/{environment_name}"));
}

/// `ListTagsForResource`: `GET /tags/{resourceArn}`, with the ARN percent-encoded into
/// the label exactly as an SDK sends it.
async fn list_tags(emulator: &Emulator, resource_arn: &str) -> Reply {
    emulator
        .send("GET", &format!("/tags/{}", percent_encoded(resource_arn)))
        .await
}

/// The ARN `CreateApp` mints for `app_name`, as `state::app_arn` builds it.
fn app_arn(app_name: &str) -> String {
    format!("arn:aws:amplifygen3:{REGION}:{ACCOUNT}:app/{app_name}")
}

/// The ARN an environment of `app_name` is minted with, as `state::environment_arn`
/// builds it: the app's own ARN plus the environment segment.
fn environment_arn(app_name: &str, environment_name: &str) -> String {
    format!("{}/environment/{environment_name}", app_arn(app_name))
}

/// The tags a create stored are the tags the read reports, for every resource class
/// this service stores tags on and over the span of tag sets a create may carry.
#[tokio::test]
async fn stored_tags_are_what_list_tags_for_resource_reports() {
    let emulator = Emulator::new();

    // Rows differ along what the rule generalises over: the resource class the ARN
    // addresses, and how many tags its create gave it — none at all, one, several, and
    // a value the model allows to be empty (`TagMap`'s value is @length(min: 0)).
    let rows: Vec<(&str, Value)> = vec![
        ("no-tags", Value::Null),
        ("one-tag", json!({"edition": "first"})),
        (
            "many-tags",
            json!({"edition": "first", "team": "web", "cost.center": "42"}),
        ),
        ("empty-value", json!({"edition": ""})),
    ];
    for (app_name, tags) in &rows {
        create_app(&emulator, app_name, tags.as_object().map(|_| tags.clone())).await;

        // The app itself reports exactly the tags its create carried, and an app created
        // with none reports an empty map rather than omitting the required member.
        let reply = list_tags(&emulator, &app_arn(app_name)).await;
        let expected = tags.as_object().cloned().map_or_else(
            || json!({}),
            Value::Object,
        );
        assert_eq!(
            reply.ok(app_name)["Tags"],
            expected,
            "case {app_name:?}: expected the tags the create stored, got {:?}",
            reply.body
        );

        // `Tags` tags the app the create was for; the environments that create
        // MATERIALISED carry the tags of their own create, which is none.
        let environment = environment_arn(app_name, PRODUCTION_ENVIRONMENT);
        let reply = list_tags(&emulator, &environment).await;
        assert_eq!(
            reply.ok(&environment)["Tags"],
            json!({}),
            "case {environment:?}: a default environment carries no tags of its own, got {:?}",
            reply.body
        );
    }

    // An environment a caller adds carries the tags its own create gave it, under the
    // ARN that environment was minted with.
    create_environment(
        &emulator,
        "one-tag",
        "staging",
        Some(json!({"stage": "staging"})),
    )
    .await;
    let staging = environment_arn("one-tag", "staging");
    let reply = list_tags(&emulator, &staging).await;
    assert_eq!(
        reply.ok(&staging)["Tags"],
        json!({"stage": "staging"}),
        "case {staging:?}: expected the environment's own tags, got {:?}",
        reply.body
    );
    // Reading one resource's tags says nothing about another's: the app that holds the
    // environment still reports its own.
    let reply = list_tags(&emulator, &app_arn("one-tag")).await;
    assert_eq!(
        reply.ok("one-tag after its environment was tagged")["Tags"],
        json!({"edition": "first"}),
        "case the app after its environment was tagged: expected the app's own tags, got {:?}",
        reply.body
    );
}

/// An ARN this service holds no resource under is the modelled 404, whichever way it
/// resolves to nothing, and the refusal names the ARN the request carried.
#[tokio::test]
async fn an_arn_naming_nothing_is_refused() {
    let emulator = Emulator::new();
    create_app(&emulator, "present", Some(json!({"edition": "first"}))).await;

    // Deleted since: the app existed, so the ARN is well formed and still resolves to
    // nothing once the app is gone.
    create_app(&emulator, "removed", None).await;
    emulator
        .send("DELETE", "/apps/removed")
        .await
        .ok("DeleteApp removed");

    // Rows differ along HOW the ARN resolves to nothing: a name never created, a name
    // deleted since, an environment the app does not have, another region, another
    // account, and another service's resource entirely.
    let rows = [
        ("a name never created", app_arn("absent")),
        ("a name deleted since", app_arn("removed")),
        (
            "an environment the app does not have",
            environment_arn("present", "absent"),
        ),
        (
            "another region",
            format!("arn:aws:amplifygen3:eu-west-1:{ACCOUNT}:app/present"),
        ),
        (
            "another account",
            format!("arn:aws:amplifygen3:{REGION}:111111111111:app/present"),
        ),
        (
            "another service",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:present"),
        ),
    ];
    for (case, resource_arn) in &rows {
        let reply = list_tags(&emulator, resource_arn).await;
        let message = reply.refused(case, 404, "ResourceNotFoundException");
        assert!(
            message.contains(resource_arn.as_str()),
            "case {case:?}: expected the refusal to name the ARN {resource_arn:?}, got \
             {message:?}"
        );
    }

    // The resource that IS there is unaffected by every refusal above.
    let reply = list_tags(&emulator, &app_arn("present")).await;
    assert_eq!(
        reply.ok("the app that is there")["Tags"],
        json!({"edition": "first"}),
        "case the app that is there: expected its stored tags, got {:?}",
        reply.body
    );
}

/// The bounds `ResourceArn` declares (`@length(min: 20, max: 512)`, quoted from the model
/// call named in this file's header).
const MIN_RESOURCE_ARN_LENGTH: usize = 20;
const MAX_RESOURCE_ARN_LENGTH: usize = 512;

/// An ARN of exactly `length` characters that this service holds no resource under: the
/// ARN text clipped to `length`, or padded past the longest one this emulator mints.
fn arn_of_length(length: usize) -> String {
    let base = format!("arn:aws:amplifygen3:{REGION}:{ACCOUNT}:app/none");
    match length.checked_sub(base.len()) {
        Some(padding) => format!("{base}{}", "x".repeat(padding)),
        None => base[..length].to_string(),
    }
}

/// The whole `message` of a refusal for an ARN outside the declared bound, as the service
/// words a broken `@length` for any member.
fn length_violation_message(resource_arn: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{resource_arn}' at 'resourceArn' failed to \
         satisfy constraint: Member must have length {requirement}"
    )
}

/// The ARN's own length bound decides WHICH refusal a read that resolves to nothing gets:
/// a value inside the bound reaches the handler and is the modelled 404, and only a value
/// outside it is the constraint refusal.
#[tokio::test]
async fn the_resource_arn_length_bound_decides_which_refusal_a_read_gets() {
    let emulator = Emulator::new();
    create_app(&emulator, "present", Some(json!({"edition": "first"}))).await;

    // Rows: each published bound, and one character past it on each side.
    let rows = [
        (
            "one character under the minimum",
            arn_of_length(MIN_RESOURCE_ARN_LENGTH - 1),
            400,
        ),
        (
            "exactly the minimum",
            arn_of_length(MIN_RESOURCE_ARN_LENGTH),
            404,
        ),
        (
            "exactly the maximum",
            arn_of_length(MAX_RESOURCE_ARN_LENGTH),
            404,
        ),
        (
            "one character past the maximum",
            arn_of_length(MAX_RESOURCE_ARN_LENGTH + 1),
            400,
        ),
    ];
    for (case, resource_arn, status) in &rows {
        let reply = list_tags(&emulator, resource_arn).await;
        let (code, expected) = if *status == 400 {
            let requirement = if resource_arn.len() < MIN_RESOURCE_ARN_LENGTH {
                format!("greater than or equal to {MIN_RESOURCE_ARN_LENGTH}")
            } else {
                format!("less than or equal to {MAX_RESOURCE_ARN_LENGTH}")
            };
            (
                "ValidationException",
                length_violation_message(resource_arn, &requirement),
            )
        } else {
            (
                "ResourceNotFoundException",
                format!("Resource with ARN '{resource_arn}' not found"),
            )
        };
        let message = reply.refused(case, *status, code);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // Every refusal above left the resource that IS there exactly as it was.
    let reply = list_tags(&emulator, &app_arn("present")).await;
    assert_eq!(
        reply.ok("the app that is there")["Tags"],
        json!({"edition": "first"}),
        "case the app that is there: expected its stored tags, got {:?}",
        reply.body
    );
}

/// The read reports and never writes: reading twice agrees, and an ARN refused as naming
/// nothing is still free for the create that mints it.
#[tokio::test]
async fn reading_tags_leaves_what_a_later_caller_sees_unchanged() {
    let emulator = Emulator::new();
    create_app(&emulator, "present", Some(json!({"edition": "first"}))).await;

    // Rows differ along what the resource is: a tagged app, an untagged environment of it,
    // and an ARN no resource stands under.
    let later = app_arn("later");
    let rows = [
        ("a tagged app", app_arn("present")),
        (
            "an untagged environment",
            environment_arn("present", PRODUCTION_ENVIRONMENT),
        ),
        ("an ARN naming nothing", later.clone()),
    ];
    for (case, resource_arn) in &rows {
        let first = list_tags(&emulator, resource_arn).await;
        let second = list_tags(&emulator, resource_arn).await;
        assert_eq!(
            (first.status, &first.body),
            (second.status, &second.body),
            "case {case:?}: expected the second read to agree with the first {:?}, got {:?}",
            first.body,
            second.body
        );
    }

    // The reads of `later` created nothing under that ARN: the app the name addresses is
    // still free, and once created it reports its OWN tags.
    create_app(&emulator, "later", Some(json!({"team": "web"}))).await;
    let reply = list_tags(&emulator, &later).await;
    assert_eq!(
        reply.ok("the app created after its ARN was read")["Tags"],
        json!({"team": "web"}),
        "case the app created after its ARN was read: expected the tags its create stored, \
         got {:?}",
        reply.body
    );
}
