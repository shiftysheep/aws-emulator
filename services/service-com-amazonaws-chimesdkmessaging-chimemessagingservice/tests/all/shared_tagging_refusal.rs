// SPDX-License-Identifier: CC0-1.0

//! The ONE verdict the three generic tagging routes judge a `ResourceARN` by.
//!
//! RULE pinned here: whether a tagging call may address the ARN it named is decided the same
//! way whichever of `ListTagsForResource`, `TagResource` and `UntagResource` serves it — this
//! store first, for an ARN of a resource type this service mints, and then the family's
//! shared directory, for an ARN whose OWNING member reports it names none of its live
//! resources — and of the owner's record only the CLASS is mapped, onto the error shape and
//! so the status THIS model declares for it, with the `Code` a client branches on and the
//! sentence carried through unchanged.
//!
//! The table spans what the rule generalises over: which of the two steps decides (this
//! store's own miss, and a published record), every class a published record can carry
//! (invalid request, forbidden, not found), and an ARN both steps have something to say
//! about — against each of the three routes, so no route can answer one ARN differently from
//! its two siblings.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use service_common::chime_tags::{Withdrawal, WithdrawnClass};
use smithy_server_runtime::MultiServiceRouter;

// The restJson1 label/query encoder this binary's other suites already state: one copy for
// the whole test target, so two suites cannot encode an ARN differently.
use super::channel_messaging::encode;

/// The `AppInstanceArn` the ARNs below hang off.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";
/// The `x-amz-chime-bearer` identity every request is made as.
const BEARER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice";

/// The emulator under test, plus the ENGINE it was mounted on — the engine because a
/// published record is not written through this service's API: it is what the member OWNING
/// a resource records in the family's shared directory, which every member serving these
/// routes reads.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        // ONE shared engine, exactly as `router/src/lib.rs` builds it.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        crate::channel_messaging::publish_app_instance(&engine, APP_INSTANCE);
        let mut router = MultiServiceRouter::new();
        router
            .set_request_authentication(false)
            .register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> (u16, Value) {
        let bytes = match body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize the request")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://messaging-chime.us-east-1.amazonaws.com{uri}"))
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
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, body)
    }

    /// What each of the three tagging routes answers for `resource_arn`.
    async fn tagging_answers(&self, resource_arn: &str) -> Vec<(&'static str, u16, Value)> {
        let listed = self
            .call("GET", &format!("/tags?arn={}", encode(resource_arn)), None)
            .await;
        let tagged = self
            .call(
                "POST",
                "/tags?operation=tag-resource",
                Some(&json!({
                    "ResourceARN": resource_arn,
                    "Tags": [{ "Key": "env", "Value": "dev" }],
                })),
            )
            .await;
        let untagged = self
            .call(
                "POST",
                "/tags?operation=untag-resource",
                Some(&json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
            )
            .await;
        vec![
            ("ListTagsForResource", listed.0, listed.1),
            ("TagResource", tagged.0, tagged.1),
            ("UntagResource", untagged.0, untagged.1),
        ]
    }

    /// Record, in the family's shared directory, what the member OWNING `resource_arn` says
    /// about it: the class, the `Code` and the sentence IT serves for a tagging call naming an
    /// id it no longer holds.
    fn publish_refusal(&self, resource_arn: &str, refusal: Withdrawal) {
        service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::chime_tags(
            &*self.engine,
        )
        .expect("the shared Chime tag directory is reachable on this engine")
        .lock()
        .withdraw(resource_arn, refusal);
    }
}

fn string_member(body: &Value, name: &str) -> Option<String> {
    body.get(name).and_then(Value::as_str).map(str::to_string)
}

/// One row: the ARN a tagging call names, what (if anything) its owning member published
/// about it, and the one refusal all three routes owe it.
struct Case {
    case: &'static str,
    /// The ARN every route of the row is called with.
    resource_arn: &'static str,
    /// The record the owning member published for it, or `None` for a row the first step
    /// decides on its own.
    published: Option<Withdrawal>,
    /// The HTTP status the shape this model declares for the class carries.
    status: u16,
    /// The `Code` member of the refusal.
    code: &'static str,
    /// The `Message` member of the refusal.
    message: String,
}

/// An ARN of a channel of this service that no `CreateChannel` ever minted: this store's own
/// miss, which is the first of the two steps.
const ABSENT_CHANNEL: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/channel/gone";
/// An ARN of a resource type this service does not mint, so only the owning member's
/// published record says anything about it.
const SIBLINGS_RESOURCE: &str = "arn:aws:chime:us-east-1:111122223333:media-pipeline/mp1";
/// A second one, so two rows of the table can publish different classes at once.
const SIBLINGS_OTHER_RESOURCE: &str = "arn:aws:chime:us-east-1:111122223333:media-pipeline/mp2";

#[tokio::test]
async fn the_three_tagging_routes_refuse_one_arn_the_one_way() {
    let rows = [
        Case {
            case: "this store holds no resource under an ARN of its own type",
            resource_arn: ABSENT_CHANNEL,
            published: None,
            status: 400,
            code: "NotFound",
            message: format!("resource {ABSENT_CHANNEL} does not exist"),
        },
        Case {
            case: "the owner published the invalid-request class",
            resource_arn: SIBLINGS_RESOURCE,
            published: Some(Withdrawal::new(
                WithdrawnClass::InvalidRequest,
                "NotFound",
                format!("resource {SIBLINGS_RESOURCE} does not exist"),
            )),
            status: 400,
            code: "NotFound",
            message: format!("resource {SIBLINGS_RESOURCE} does not exist"),
        },
        Case {
            case: "the owner published the forbidden class",
            resource_arn: SIBLINGS_RESOURCE,
            published: Some(Withdrawal::new(
                WithdrawnClass::Forbidden,
                "Forbidden",
                format!("access to {SIBLINGS_RESOURCE} is forbidden"),
            )),
            status: 403,
            code: "Forbidden",
            message: format!("access to {SIBLINGS_RESOURCE} is forbidden"),
        },
        Case {
            case: "the owner published the not-found class",
            resource_arn: SIBLINGS_OTHER_RESOURCE,
            published: Some(Withdrawal::new(
                WithdrawnClass::NotFound,
                "NotFound",
                format!("resource {SIBLINGS_OTHER_RESOURCE} was not found"),
            )),
            status: 404,
            code: "NotFound",
            message: format!("resource {SIBLINGS_OTHER_RESOURCE} was not found"),
        },
        Case {
            case: "this store's own miss outranks a record published for the same ARN",
            resource_arn: ABSENT_CHANNEL,
            published: Some(Withdrawal::new(
                WithdrawnClass::Forbidden,
                "Forbidden",
                format!("access to {ABSENT_CHANNEL} is forbidden"),
            )),
            status: 400,
            code: "NotFound",
            message: format!("resource {ABSENT_CHANNEL} does not exist"),
        },
    ];

    for Case {
        case,
        resource_arn,
        published,
        status: expected_status,
        code: expected_code,
        message: expected_message,
    } in rows
    {
        let emulator = Emulator::new();
        if let Some(refusal) = published {
            emulator.publish_refusal(resource_arn, refusal);
        }

        for (operation, status, body) in emulator.tagging_answers(resource_arn).await {
            assert_eq!(
                (
                    status,
                    string_member(&body, "Code"),
                    string_member(&body, "Message")
                ),
                (
                    expected_status,
                    Some(expected_code.to_string()),
                    Some(expected_message.clone())
                ),
                "case {case:?} ({operation}): expected the one refusal this ARN earns \
                 ({expected_status} {expected_code:?} {expected_message:?}), got {status} \
                 {body:?}"
            );
        }
    }
}
