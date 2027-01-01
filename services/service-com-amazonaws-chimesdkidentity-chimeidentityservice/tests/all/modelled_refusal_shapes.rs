// SPDX-License-Identifier: CC0-1.0

//! Which of the TWO HTTP 400 refusals this service models a refused write is.
//!
//! RULE under test: `BadRequestException` and `ResourceLimitExceededException` are distinct
//! error shapes that both render HTTP 400 on the three creates that carry `Tags`
//! (`smithy_query(query="operation",operation="CreateAppInstance")` lists both at
//! `httpError: 400`), and what decides which of them a refusal is, is WHAT the request
//! exceeded:
//!
//! * a tag WRITE the family's shared directory turns away — the merged set would take the
//!   resource past the tag count the family's `TagList` bounds it by, so none of the pairs is
//!   stored — is a request that does not match the service's restrictions, so it is the
//!   `BadRequestException`, `Code` `BadRequest`, carrying the family's one sentence for a
//!   resultant tag set over that ceiling. It is one answer on every route of this service that
//!   writes tags: each create that carries `Tags` and the `TagResource` route they share the
//!   write with.
//! * a COUNT of resources past what this emulator's store holds is the
//!   `ResourceLimitExceededException`, `Code` `ResourceLimitExceeded`.
//!
//! Both members a client reads a failure through are asserted, because they are what tells the
//! two apart at the same status: `x-amzn-errortype`, which is how a REST+JSON client resolves
//! the error SHAPE, and the `Code` member a client branches on.
//!
//! The rows span what the rule generalises over: which ceiling was exceeded (the per-resource
//! tag count, a resource count), which route made the write (each of the three creates that
//! carry `Tags`, and `TagResource`) and which resource the count is of (the app instances of
//! an account, the users and the bots of one app instance) — `CreateAppInstanceUser`, which
//! reaches BOTH ceilings, answering each with its own shape.
//!
//! An over-ceiling merge is reachable end to end only where the ARN the create mints is fully
//! determined by the request, which is the `AppInstanceUser`'s (its instance's ARN plus the
//! `AppInstanceUserId` the caller chose): the other two creates mint an ARN carrying a freshly
//! minted uuid, so the directory can hold no tags for it yet and a request bigger than the
//! whole `TagList` is refused by the model's own bound before the handler runs. The tags that
//! ARN already carries are seeded straight into the shared directory, through this service's
//! own statement of that write, because no tagging call can leave them there while nothing is
//! held under the ARN.

use serde_json::{json, Value};

use service_com_amazonaws_chimesdkidentity_chimeidentityservice::state as identity_state;
use service_com_amazonaws_chimesdkidentity_chimeidentityservice::state::{
    app_instance_user_arn, MAX_APP_INSTANCES, MAX_APP_INSTANCE_BOTS, MAX_APP_INSTANCE_USERS,
};

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// How many tags one resource of this family carries at once, read from the family's single
/// statement of that ceiling: the identity model bounds `TagList` at 50 members
/// (`smithy_query(query="shape",shape="TagList")`: `length 1..50`).
const MAX_TAGS: usize = service_common::chime_tags::MAX_TAGS_PER_RESOURCE;

/// The error SHAPE a REST+JSON client resolves a failure from: the `x-amzn-errortype` header,
/// whose value is the shape's name — a namespace prefix or a URI suffix, where one is written,
/// is not part of that name.
fn error_shape(headers: &http::HeaderMap) -> String {
    headers
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            let name = value.rsplit('#').next().unwrap_or(value);
            name.split(':').next().unwrap_or(name).to_string()
        })
        .unwrap_or_default()
}

/// `count` tag pairs under distinct keys, named by `prefix` so one part of a row cannot
/// collide with the keys another part of it wrote.
fn pairs(prefix: &str, count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| (format!("{prefix}-{index:02}"), "v".to_string()))
        .collect()
}

/// The `Tags` member of a request, from key/value pairs.
fn tag_list(pairs: &[(String, String)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// A `CreateAppInstanceBot` request body. `Configuration` is `@required` and its
/// `LexBotAliasArn` is pattern-bound
/// (`smithy_query(query="shape",shape="LexConfiguration")`).
fn bot_request(app_instance_arn: &str, name: &str, token: &str) -> Value {
    json!({
        "AppInstanceArn": app_instance_arn,
        "Name": name,
        "ClientRequestToken": token,
        "Configuration": {
            "Lex": {
                "LexBotAliasArn":
                    "arn:aws:lex:us-west-2:123456789012:bot-alias/BOTIDAAAAA/ALIASAAAAA",
                "LocaleId": "en_US",
                "InvokedBy": { "StandardMessages": "ALL", "TargetedMessages": "ALL" },
            }
        },
    })
}

/// One answer a row read off the wire: the status, the shape a client resolves, and the body.
struct Answer {
    case: &'static str,
    status: u16,
    shape: String,
    body: Value,
}

/// RULE: a tag write refused because the merged set would pass the per-resource tag ceiling is
/// the modelled `BadRequestException` (`Code` `BadRequest`) carrying the family's one sentence
/// for it — on the create that writes those tags and on the tagging route that writes the very
/// same set, for every resource of this service either can address.
#[tokio::test]
async fn an_over_ceiling_tag_write_is_the_modelled_bad_request_on_every_route_that_writes_tags() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("refusal-shapes", "tok-shape-parent")
        .await;

    let mut answers: Vec<Answer> = Vec::new();

    // The create: the ARN it mints already carries the whole `TagList`, so one key more is the
    // merge the directory turns away, and the create reports the refusal of that write.
    let seeded_id = "seeded";
    let seeded_arn = app_instance_user_arn(&instance, seeded_id);
    let held = pairs("held", MAX_TAGS);
    {
        let directory = identity_state::chime_tags(&**emulator.engine())
            .expect("the engine holds the family's tag directory");
        let seeded = identity_state::write_tags(&mut directory.lock(), &seeded_arn, held.clone());
        assert!(
            seeded.is_ok(),
            "case \"the tags the ARN starts with\": expected the {MAX_TAGS} seeded tags to be \
             stored for {seeded_arn}, got {seeded:?}"
        );
    }
    let (status, headers, body) = emulator
        .call_with_headers(
            "POST",
            "/app-instance-users",
            Some(json!({
                "AppInstanceArn": instance,
                "AppInstanceUserId": seeded_id,
                "Name": seeded_id,
                "ClientRequestToken": "tok-shape-create",
                "Tags": tag_list(&pairs("added", 1)),
            })),
        )
        .await;
    answers.push(Answer {
        case: "CreateAppInstanceUser whose tags pass the ceiling",
        status,
        shape: error_shape(&headers),
        body,
    });

    // And the tagging route that shares the write, over each kind of resource of this service
    // it can address: the resource is taken to the ceiling first, so one new key is the same
    // refused merge.
    let user = emulator.user(&instance, "live-user", "tok-shape-user").await;
    let (status, body) = emulator
        .call(
            "POST",
            "/app-instance-bots",
            Some(bot_request(&instance, "live-bot", "tok-shape-bot")),
        )
        .await;
    assert_eq!(
        status, 201,
        "case \"a live bot to tag\": expected CreateAppInstanceBot to answer 201, got \
         {status} {body:?}"
    );
    let bot = body["AppInstanceBotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"a live bot to tag\": no AppInstanceBotArn in {body:?}"))
        .to_string();

    for (case, arn) in [
        ("TagResource over an app instance at the ceiling", &instance),
        ("TagResource over a user at the ceiling", &user),
        ("TagResource over a bot at the ceiling", &bot),
    ] {
        let (status, body) = emulator
            .call(
                "POST",
                "/tags?operation=tag-resource",
                Some(json!({ "ResourceARN": arn, "Tags": tag_list(&pairs("held", MAX_TAGS)) })),
            )
            .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the whole TagList to be accepted for {arn}, got \
             {status} {body:?}"
        );
        let (status, headers, body) = emulator
            .call_with_headers(
                "POST",
                "/tags?operation=tag-resource",
                Some(json!({ "ResourceARN": arn, "Tags": tag_list(&pairs("added", 1)) })),
            )
            .await;
        answers.push(Answer {
            case,
            status,
            shape: error_shape(&headers),
            body,
        });
    }

    let expected_message = identity_state::too_many_tags_message();
    for Answer {
        case,
        status,
        shape,
        body,
    } in &answers
    {
        assert_eq!(
            (
                *status,
                shape.as_str(),
                body["Code"].as_str(),
                body["Message"].as_str(),
            ),
            (
                400,
                "BadRequestException",
                Some("BadRequest"),
                Some(expected_message.as_str()),
            ),
            "case {case:?}: expected the family's one over-ceiling refusal, got \
             {status} {shape:?} {body:?}"
        );
    }

    // The refused create left nothing behind: the tags the ARN carried are exactly the seeded
    // ones, and no user is held under the id it asked for.
    let left: Vec<(String, String)> = identity_state::chime_tags(&**emulator.engine())
        .expect("the engine holds the family's tag directory")
        .lock()
        .tags_of(&seeded_arn);
    assert_eq!(
        left, held,
        "case \"CreateAppInstanceUser whose tags pass the ceiling\": expected the seeded tags to \
         be untouched, got {left:?}"
    );
    let (status, body) = emulator
        .call(
            "GET",
            &format!("/app-instance-users/{}", uri_encode(&seeded_arn)),
            None,
        )
        .await;
    assert_eq!(
        (status, body.get("AppInstanceUser").is_some()),
        (403, false),
        "case \"CreateAppInstanceUser whose tags pass the ceiling\": expected no user stored \
         under the refused create's id, got {status} {body:?}"
    );
}

/// Which resource COUNT a row fills to this emulator's ceiling, and so which create answers
/// for it.
#[derive(Debug, Clone, Copy)]
enum Ceiling {
    /// The app instances of one account (`CreateAppInstance`).
    AppInstances,
    /// The users of one app instance (`CreateAppInstanceUser`).
    UsersOfOneInstance,
    /// The bots of one app instance (`CreateAppInstanceBot`).
    BotsOfOneInstance,
}

/// RULE: a create refused because the resources of its kind are at this emulator's COUNT
/// ceiling is the OTHER modelled 400 of the same operations — `ResourceLimitExceededException`,
/// `Code` `ResourceLimitExceeded` — whichever of the three creates reached it, so the shape
/// alone tells a client which ceiling it ran into.
#[tokio::test]
async fn a_resource_count_ceiling_is_the_modelled_resource_limit_on_every_create() {
    for (case, ceiling, ceiling_count) in [
        (
            "one app instance past the account's ceiling",
            Ceiling::AppInstances,
            MAX_APP_INSTANCES,
        ),
        (
            "one user past the instance's ceiling",
            Ceiling::UsersOfOneInstance,
            MAX_APP_INSTANCE_USERS,
        ),
        (
            "one bot past the instance's ceiling",
            Ceiling::BotsOfOneInstance,
            MAX_APP_INSTANCE_BOTS,
        ),
    ] {
        let emulator = Emulator::new();
        let parent = emulator
            .app_instance("count-ceiling", "tok-count-parent")
            .await;

        let (status, headers, body) = match ceiling {
            Ceiling::AppInstances => {
                // The parent above is the account's first instance, so the rest fill it up.
                for index in 1..MAX_APP_INSTANCES {
                    emulator
                        .app_instance(&format!("fill-{index}"), &format!("tok-count-a{index}"))
                        .await;
                }
                emulator
                    .call_with_headers(
                        "POST",
                        "/app-instances",
                        Some(json!({
                            "Name": "one-too-many",
                            "ClientRequestToken": "tok-count-over-a",
                        })),
                    )
                    .await
            }
            Ceiling::UsersOfOneInstance => {
                for index in 0..MAX_APP_INSTANCE_USERS {
                    emulator
                        .user(
                            &parent,
                            &format!("u{index:06}"),
                            &format!("tok-count-u{index}"),
                        )
                        .await;
                }
                emulator
                    .call_with_headers(
                        "POST",
                        "/app-instance-users",
                        Some(json!({
                            "AppInstanceArn": parent,
                            "AppInstanceUserId": "one-too-many",
                            "Name": "one-too-many",
                            "ClientRequestToken": "tok-count-over-u",
                        })),
                    )
                    .await
            }
            Ceiling::BotsOfOneInstance => {
                for index in 0..MAX_APP_INSTANCE_BOTS {
                    let (status, body) = emulator
                        .call(
                            "POST",
                            "/app-instance-bots",
                            Some(bot_request(
                                &parent,
                                &format!("fill-{index}"),
                                &format!("tok-count-b{index}"),
                            )),
                        )
                        .await;
                    assert_eq!(
                        status, 201,
                        "case {case:?}: expected bot {index} of the fill to be created, got \
                         {status} {body:?}"
                    );
                }
                emulator
                    .call_with_headers(
                        "POST",
                        "/app-instance-bots",
                        Some(bot_request(&parent, "one-too-many", "tok-count-over-b")),
                    )
                    .await
            }
        };

        let shape = error_shape(&headers);
        assert_eq!(
            (status, shape.as_str(), body["Code"].as_str()),
            (
                400,
                "ResourceLimitExceededException",
                Some("ResourceLimitExceeded"),
            ),
            "case {case:?}: expected the modelled resource-limit refusal, got \
             {status} {shape:?} {body:?}"
        );
        // The refusal reports the ceiling the request ran into, which is the only number a
        // client can act on.
        let message = body["Message"].as_str().unwrap_or_default();
        assert!(
            message.contains(&ceiling_count.to_string()),
            "case {case:?}: expected the refusal to name the ceiling of {ceiling_count}, got \
             {message:?}"
        );
    }
}
