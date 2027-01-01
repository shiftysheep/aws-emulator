// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SCOPE an `AppInstanceArn` member addresses: every operation of
//! this service that takes one resolves it against the app instances the family HOLDS, and
//! answers one standing of that ARN one way.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types
//! directly. The rules under test:
//!
//! * a request addressed in the scope of an app instance the family holds is SERVED: the
//!   create mints its resource and the listing pages it back;
//! * a request addressed in a scope the family holds no app instance in — one it never held,
//!   or one it held and withdrew — is refused PERMANENTLY with the modelled
//!   `ForbiddenException` (HTTP 403, `Code` `Forbidden`), never answered with the empty page
//!   an existing-but-empty app instance earns and never used as the parent of a resource
//!   nothing owns. The two standings are worded apart: one sentence for an ARN nothing of
//!   this emulator ever carried, another for an app instance it held and holds no longer;
//! * an `AppInstanceArn` that satisfies the modelled `ChimeArn` pattern but names no app
//!   instance AT ALL is a defect in the INPUT, refused with the modelled
//!   `BadRequestException` (HTTP 400); and
//! * a refused request writes nothing, so the app instance that scope names, once the family
//!   does hold it, holds no channel and no channel flow from the request that was refused.
//!
//! The rows span what the rule generalises over rather than re-running one request: every
//! operation of this service that takes an `AppInstanceArn` member, each of the three
//! standings that ARN can be in, app-instance ARNs of another account, another Region and
//! another partition, an app instance published again after a withdrawal, and five shapes of
//! ARN that name no app instance.
//!
//! An app instance exists here because the service that OWNS app instances published it in
//! the family's shared directory, which is what these cases seed the way that service writes
//! it; the cross-service half — a real `CreateAppInstance` and `DeleteAppInstance` driving
//! these answers — is
//! `core/router/tests/all/chime_messaging_streaming_configurations_follow_their_app_instance.rs`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use service_common::chime_app_instances::ChimeAppInstanceDirectory;
use smithy_server_runtime::MultiServiceRouter;

// The restJson1 label and query encoders this binary's main suite already states: one copy
// for the whole test target, so two suites cannot encode an ARN differently.
use super::channel_messaging::{encode, query};

/// The app instance the cases that are SERVED are addressed in the scope of.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";
/// The `x-amz-chime-bearer` identity every request is made as: an identity of the app
/// instance above, which is the caller a channel is created by.
const BEARER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice";
/// A processor Lambda ARN inside the modelled `LambdaFunctionArn` pattern, for the channel
/// flows these cases create.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact";

/// The `Message` an `AppInstanceArn` that names no app instance the family holds is refused
/// with: fixed text, with no value from the request in it. Stated here independently of the
/// crate under test.
const INVALID_APP_INSTANCE_ARN: &str =
    "An invalid App Instance ARN was supplied for the input parameter.";

/// The `Message` an app-instance ARN whose app instance the family HELD and holds no longer
/// is refused with — also fixed text naming nothing from the request. Stated here
/// independently of the crate under test.
const SUSPENDED_OR_DELETED_APP_INSTANCE: &str = "App Instance has been suspended or deleted.";

/// The `Code` every `ForbiddenException` of this service carries, which is what a client
/// branches on.
const FORBIDDEN_CODE: &str = "Forbidden";

/// One response, reduced to the three things the wire contract pins here: the HTTP status,
/// the restJson1 `__type` discriminator and the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: Value,
}

impl Reply {
    fn message(&self) -> &str {
        self.body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or("<no Message>")
    }

    fn code(&self) -> &str {
        self.body
            .get("Code")
            .and_then(Value::as_str)
            .unwrap_or("<no Code>")
    }
}

/// The emulator under test: this one service mounted in the production router, with the
/// shared engine kept so a case can publish and withdraw an app instance the way the service
/// that OWNS app instances does.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        // ONE shared engine, exactly as `router/src/lib.rs` builds it, so every request in a
        // case observes the same store.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere;
        // these cases are about the service's behaviour.
        router
            .set_request_authentication(false)
            .register_service(EmulatedService::new(Arc::clone(&engine)));
        let emulator = Self { router, engine };
        emulator.publish_app_instance(APP_INSTANCE);
        // The identity every request below is made as EXISTS: a create records its caller as
        // the channel's creator and as its first participant, so the bearer is registered the
        // way Chime SDK Identity registers an identity it creates
        // ([`crate::channel_membership::publish_identities`]).
        crate::channel_membership::publish_identities(&emulator.engine, &[BEARER]);
        emulator
    }

    /// Publish `app_instance_arn` as an app instance the family HOLDS — what Chime SDK
    /// Identity does when a caller creates one.
    fn publish_app_instance(&self, app_instance_arn: &str) {
        self.engine
            .state::<ChimeAppInstanceDirectory>()
            .lock()
            .publish(app_instance_arn);
    }

    /// Record that the family has stopped holding it — what Chime SDK Identity does when a
    /// caller deletes the app instance.
    fn withdraw_app_instance(&self, app_instance_arn: &str) {
        self.engine
            .state::<ChimeAppInstanceDirectory>()
            .lock()
            .withdraw(app_instance_arn);
    }

    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Reply {
        let bytes = match body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize the request")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "messaging-chime.us-east-1.amazonaws.com")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/chime/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("content-type", "application/json")
            .header("x-amz-chime-bearer", BEARER)
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }

    async fn list_channels(&self, app_instance_arn: &str) -> Reply {
        self.call(
            "GET",
            &format!(
                "/channels{}",
                query(&[("app-instance-arn", app_instance_arn.to_string())])
            ),
            None,
        )
        .await
    }

    async fn list_channel_flows(&self, app_instance_arn: &str) -> Reply {
        self.call(
            "GET",
            &format!(
                "/channel-flows{}",
                query(&[("app-instance-arn", app_instance_arn.to_string())])
            ),
            None,
        )
        .await
    }

    async fn create_channel(&self, app_instance_arn: &str, id: &str) -> Reply {
        self.call(
            "POST",
            "/channels",
            Some(&json!({
                "AppInstanceArn": app_instance_arn,
                "Name": id,
                "ChannelId": id,
                "ClientRequestToken": format!("token-{id}"),
            })),
        )
        .await
    }

    async fn create_channel_flow(&self, app_instance_arn: &str, id: &str) -> Reply {
        self.call(
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": app_instance_arn,
                "Name": id,
                "ClientRequestToken": format!("token-{id}"),
                "Processors": [{
                    "Name": id,
                    "ExecutionOrder": 1,
                    "FallbackAction": "ABORT",
                    "Configuration": {"Lambda": {
                        "ResourceArn": PROCESSOR_LAMBDA,
                        "InvocationType": "ASYNC",
                    }},
                }],
            })),
        )
        .await
    }

    async fn get_streaming_configurations(&self, app_instance_arn: &str) -> Reply {
        self.call(
            "GET",
            &format!(
                "/app-instances/{}/streaming-configurations",
                encode(app_instance_arn)
            ),
            None,
        )
        .await
    }

    async fn describe_channel(&self, channel_arn: &str) -> Reply {
        self.call("GET", &format!("/channels/{}", encode(channel_arn)), None)
            .await
    }

    /// Every operation that takes an `AppInstanceArn` member, each answered for the same
    /// scope — the set the one decision has to answer the same way.
    ///
    /// `id` makes each row's create ask for a resource of its own, so no answer here can come
    /// from an idempotency record another row wrote.
    async fn every_scoped_operation(&self, app_instance_arn: &str, id: &str) -> Vec<(&str, Reply)> {
        vec![
            ("ListChannels", self.list_channels(app_instance_arn).await),
            (
                "ListChannelFlows",
                self.list_channel_flows(app_instance_arn).await,
            ),
            (
                "CreateChannel",
                self.create_channel(app_instance_arn, id).await,
            ),
            (
                "CreateChannelFlow",
                self.create_channel_flow(app_instance_arn, id).await,
            ),
            (
                "GetMessagingStreamingConfigurations",
                self.get_streaming_configurations(app_instance_arn).await,
            ),
        ]
    }
}

/// How an app instance the request names STANDS when the call is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The family holds an app instance under the ARN.
    Held,
    /// Nothing was ever published under it.
    NeverPublished,
    /// The family held one and withdrew it.
    Withdrawn,
}

/// One row of the standing table: the ARN a call names, how it stands, and what every
/// operation addressed in its scope must answer.
#[derive(Debug)]
struct ScopeCase {
    case: &'static str,
    arn: String,
    standing: Standing,
    /// The HTTP status and `Message` every scoped operation refuses this standing with, or
    /// `None` when the scope is SERVED.
    refusal: Option<(u16, &'static str)>,
}

/// A row naming an app instance the family holds no app instance under.
fn unheld(case: &'static str, arn: &str, standing: Standing, sentence: &'static str) -> ScopeCase {
    ScopeCase {
        case,
        arn: arn.to_string(),
        standing,
        refusal: Some((403, sentence)),
    }
}

#[tokio::test]
async fn every_app_instance_scoped_operation_answers_one_standing_one_way() {
    // (case, the ARN the call names, how that app instance stands when the call is made, the
    // HTTP status every scoped operation refuses it with, the sentence that refusal states).
    // The rows span what the rule generalises over: an app-instance ARN nothing of this
    // emulator ever published — of this account and Region, of another account, of another
    // Region, of another partition — one withdrawn after the app instance had existed, and
    // one published again after that withdrawal.
    let cases: [ScopeCase; 6] = [
        ScopeCase {
            case: "an app instance the family holds",
            arn: APP_INSTANCE.to_string(),
            standing: Standing::Held,
            refusal: None,
        },
        unheld(
            "an app-instance ARN nothing ever published",
            "arn:aws:chime:us-east-1:111122223333:app-instance/never-created",
            Standing::NeverPublished,
            INVALID_APP_INSTANCE_ARN,
        ),
        unheld(
            "an app-instance ARN of another account",
            "arn:aws:chime:us-east-1:444455556666:app-instance/ai1",
            Standing::NeverPublished,
            INVALID_APP_INSTANCE_ARN,
        ),
        unheld(
            "an app-instance ARN of another Region",
            "arn:aws:chime:ap-southeast-2:111122223333:app-instance/ai1",
            Standing::NeverPublished,
            INVALID_APP_INSTANCE_ARN,
        ),
        unheld(
            "an app-instance ARN of another partition",
            "arn:aws-cn:chime:cn-north-1:111122223333:app-instance/ai1",
            Standing::NeverPublished,
            INVALID_APP_INSTANCE_ARN,
        ),
        unheld(
            "an app instance the family held and withdrew",
            "arn:aws:chime:us-east-1:111122223333:app-instance/was-held",
            Standing::Withdrawn,
            SUSPENDED_OR_DELETED_APP_INSTANCE,
        ),
    ];

    for (
        index,
        ScopeCase {
            case,
            arn,
            standing,
            refusal,
        },
    ) in cases.into_iter().enumerate()
    {
        let emulator = Emulator::new();
        match standing {
            Standing::Held | Standing::NeverPublished => {}
            Standing::Withdrawn => {
                emulator.publish_app_instance(&arn);
                emulator.withdraw_app_instance(&arn);
            }
        }

        let id = format!("r{index}");
        for (operation, reply) in emulator.every_scoped_operation(&arn, &id).await {
            match refusal {
                None => {
                    let served = if operation == "CreateChannel" || operation == "CreateChannelFlow"
                    {
                        201
                    } else {
                        200
                    };
                    assert_eq!(
                        reply.status, served,
                        "case {case:?}: {operation} must serve a scope the family holds with \
                         {served}, got {} {:?}",
                        reply.status, reply.body
                    );
                }
                Some((status, sentence)) => {
                    let actual = (reply.status, reply.message());
                    assert_eq!(
                        actual,
                        (status, sentence),
                        "case {case:?}: {operation} must refuse this standing with HTTP {status} \
                         and the sentence it earns, got {actual:?} ({:?})",
                        reply.body
                    );
                    assert_eq!(
                        reply.error_type, "ForbiddenException",
                        "case {case:?}: {operation} must name the modelled ForbiddenException, got \
                         {:?} ({:?})",
                        reply.error_type, reply.body
                    );
                    assert_eq!(
                        reply.code(),
                        FORBIDDEN_CODE,
                        "case {case:?}: {operation} must carry Code {FORBIDDEN_CODE:?}, got {:?}",
                        reply.body
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn an_app_instance_published_again_is_served_again() {
    // The standing follows the DIRECTORY rather than anything this service stored: the same
    // ARN is refused while the family holds no app instance under it and served once the
    // family holds one again.
    let arn = "arn:aws:chime:us-east-1:111122223333:app-instance/readmitted";
    let emulator = Emulator::new();

    let refused = emulator.list_channels(arn).await;
    assert_eq!(
        refused.status, 403,
        "case {:?}: expected the scope to be refused before it is published, got {} {:?}",
        "an ARN nothing published yet", refused.status, refused.body
    );

    emulator.publish_app_instance(arn);
    emulator.withdraw_app_instance(arn);
    let withdrawn = emulator.list_channels(arn).await;
    assert_eq!(
        (withdrawn.status, withdrawn.message()),
        (403, SUSPENDED_OR_DELETED_APP_INSTANCE),
        "case {:?}: expected the withdrawal's own sentence, got {} {:?}",
        "an app instance withdrawn",
        withdrawn.status,
        withdrawn.body
    );

    emulator.publish_app_instance(arn);
    let served = emulator.list_channels(arn).await;
    assert_eq!(
        served.status, 200,
        "case {:?}: expected the scope to be served again, got {} {:?}",
        "an app instance published again", served.status, served.body
    );
    assert_eq!(
        served.body["Channels"],
        json!([]),
        "case {:?}: an app instance that holds no channel pages an empty list, got {:?}",
        "an app instance published again",
        served.body
    );
}

#[tokio::test]
async fn an_arn_that_names_no_app_instance_is_refused_on_the_input() {
    // Rows: ARNs that satisfy the modelled `ChimeArn` pattern and name no app instance at
    // all — a resource of this service, an identity of an app instance, an app instance of
    // another vendor's namespace, an empty id, and a path one segment too long. None of them
    // resolves to a scope, so each is a defect in the INPUT rather than a standing of an app
    // instance, whatever the directory holds.
    let cases: [(&str, String); 5] = [
        (
            "a channel ARN of an app instance the family holds",
            format!("{APP_INSTANCE}/channel/c1"),
        ),
        (
            "an identity ARN of an app instance the family holds",
            BEARER.to_string(),
        ),
        (
            "an app-instance ARN of another vendor's namespace",
            "arn:aws:sqs:us-east-1:111122223333:app-instance/ai1".to_string(),
        ),
        (
            "an app-instance ARN with no id",
            "arn:aws:chime:us-east-1:111122223333:app-instance/".to_string(),
        ),
        (
            "an app-instance ARN carrying a longer resource path",
            format!("{APP_INSTANCE}/channel/c1/messages"),
        ),
    ];

    for (index, (case, arn)) in cases.into_iter().enumerate() {
        let emulator = Emulator::new();
        let id = format!("i{index}");
        for (operation, reply) in emulator.every_scoped_operation(&arn, &id).await {
            let actual = (reply.status, reply.message());
            assert_eq!(
                actual,
                (400, INVALID_APP_INSTANCE_ARN),
                "case {case:?}: {operation} must refuse the input with HTTP 400 and the sentence \
                 that member earns, got {actual:?} ({:?})",
                reply.body
            );
            assert_eq!(
                reply.error_type, "BadRequestException",
                "case {case:?}: {operation} must name the modelled BadRequestException, got {:?} \
                 ({:?})",
                reply.error_type, reply.body
            );
        }
    }
}

#[tokio::test]
async fn a_refused_create_mints_nothing_under_the_scope_it_named() {
    // A create the scope decision refuses writes NOTHING: once the family does hold an app
    // instance under that ARN, it holds neither the channel nor the channel flow the refused
    // requests asked for — and the channel ARN they would have minted resolves to no channel.
    let arn = "arn:aws:chime:us-east-1:111122223333:app-instance/minted-nothing";
    let emulator = Emulator::new();

    for (operation, reply) in [
        ("CreateChannel", emulator.create_channel(arn, "ghost").await),
        (
            "CreateChannelFlow",
            emulator.create_channel_flow(arn, "ghost").await,
        ),
    ] {
        assert_eq!(
            reply.status, 403,
            "case {:?}: {operation} must be refused before anything is written, got {} {:?}",
            "a create in a scope the family holds no app instance in", reply.status, reply.body
        );
    }

    // The app instance now exists, so the listings are answered rather than refused: they are
    // what says whether the refused creates left a resource behind.
    emulator.publish_app_instance(arn);
    for (member, reply) in [
        ("Channels", emulator.list_channels(arn).await),
        ("ChannelFlows", emulator.list_channel_flows(arn).await),
    ] {
        assert_eq!(
            reply.status, 200,
            "case {:?}: the listing of a held app instance must answer 200, got {} {:?}",
            "a refused create writes nothing", reply.status, reply.body
        );
        assert_eq!(
            reply.body[member],
            json!([]),
            "case {:?}: expected {member} to be empty after the refused create, got {:?}",
            "a refused create writes nothing",
            reply.body
        );
    }

    let described = emulator.describe_channel(&format!("{arn}/channel/ghost")).await;
    assert_eq!(
        described.status, 403,
        "case {:?}: the channel ARN the refused create would have minted must resolve to no \
         channel, got {} {:?}",
        "a refused create writes nothing", described.status, described.body
    );
}
