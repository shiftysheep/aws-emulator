// SPDX-License-Identifier: CC0-1.0

//! The ONE verdict the three generic tagging routes judge a `ResourceARN` by.
//!
//! RULE pinned here: whether a tagging call may address the ARN it named is decided the same
//! way whichever of `ListTagsForResource`, `TagResource` and `UntagResource` serves it — this
//! store first, for an ARN of a resource type this service mints, and then the family's
//! shared directory, for an ARN whose OWNING member reports it names none of its live
//! resources — and whatever it decides is answered through an error shape the SERVING
//! operation's own error list declares, with the `Code` a client branches on and the sentence
//! carried through unchanged.
//!
//! Those three operations declare `BadRequestException` (400) and `ForbiddenException` (403)
//! and no 404 shape of any name, so an absence — this store's own, or one an owning member
//! published in the not-found class of ITS model — is answered through the one absence shape
//! they do declare, the modelled `BadRequestException`.
//!
//! The table spans what the rule generalises over: which of the two steps decides (this
//! store's own miss, and a published record), every class a published record can carry
//! (invalid request, forbidden, not found), which `Code` and sentence the owner put in it,
//! the resource kind of the ARN, and an ARN both steps have something to say about — against
//! each of the three routes, so no route can answer one ARN differently from its two
//! siblings.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use service_common::chime_tags::{Withdrawal, WithdrawnClass};
use smithy_server_runtime::MultiServiceRouter;

// The restJson1 label/query encoder this binary's other suites already state: one copy for
// the whole test target, so two suites cannot encode an ARN differently.
use super::channel_messaging::encode;
// The answer every suite in this binary reads a refusal out of, and the ONE reader of the
// error SHAPE the restJson1 `x-amzn-errortype` header names.
use super::channel_membership::Reply;
use super::channel_resource_refusals::error_shape;

/// The error shapes `ListTagsForResource` and `UntagResource` declare, in the order the
/// model lists them.
///
/// Source: `smithy_query(query="operation",operation="ListTagsForResource,UntagResource")`.
/// Neither list holds a shape whose status is 404, which is what makes the absence shape
/// below the only one either can report an absent resource through.
const READ_AND_UNTAG_ERROR_SHAPES: &[&str] = &[
    "BadRequestException",
    "ForbiddenException",
    "ServiceFailureException",
    "ServiceUnavailableException",
    "ThrottledClientException",
    "UnauthorizedClientException",
];

/// The error shapes `TagResource` declares: the six above and the resource-limit refusal a
/// write past the tag maximum earns.
///
/// Source: `smithy_query(query="operation",operation="TagResource")` — again with no 404
/// shape in the list.
const TAG_ERROR_SHAPES: &[&str] = &[
    "BadRequestException",
    "ForbiddenException",
    "ResourceLimitExceededException",
    "ServiceFailureException",
    "ServiceUnavailableException",
    "ThrottledClientException",
    "UnauthorizedClientException",
];

/// The shape an absence is answered through on all three routes: the only client-error shape
/// they declare for an input that names no resource.
const ABSENCE_SHAPE: &str = "BadRequestException";
/// The shape a permanently revoked resource is answered through.
const FORBIDDEN_SHAPE: &str = "ForbiddenException";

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

    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Reply {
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

    /// What each of the three tagging routes answers for `resource_arn`, beside the error
    /// shapes THAT route's own error list declares.
    async fn tagging_answers(
        &self,
        resource_arn: &str,
    ) -> Vec<(&'static str, &'static [&'static str], Reply)> {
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
            (
                "ListTagsForResource",
                READ_AND_UNTAG_ERROR_SHAPES,
                listed,
            ),
            ("TagResource", TAG_ERROR_SHAPES, tagged),
            ("UntagResource", READ_AND_UNTAG_ERROR_SHAPES, untagged),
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
    /// The HTTP status the shape the serving operation declares for the class carries.
    status: u16,
    /// The error SHAPE the answer names, which every route of the row has to declare.
    shape: &'static str,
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
/// An ARN of a THIRD member's resource kind, so a row spans an owner other than the one the
/// rows above borrow their kind from.
const SIBLINGS_OTHER_KIND: &str = "arn:aws:chime:us-east-1:111122223333:vc/vc1";

#[tokio::test]
async fn the_three_tagging_routes_refuse_one_arn_the_one_way() {
    let rows = [
        Case {
            case: "this store holds no resource under an ARN of its own type",
            resource_arn: ABSENT_CHANNEL,
            published: None,
            status: 400,
            shape: ABSENCE_SHAPE,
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
            shape: ABSENCE_SHAPE,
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
            shape: FORBIDDEN_SHAPE,
            code: "Forbidden",
            message: format!("access to {SIBLINGS_RESOURCE} is forbidden"),
        },
        Case {
            // The class the Chime SDK Media Pipelines member publishes for every ARN of its
            // kinds: a 404 shape in ITS model, and none of the three routes here declares
            // one, so the absence is answered through the shape they do declare.
            case: "the owner published the not-found class",
            resource_arn: SIBLINGS_OTHER_RESOURCE,
            published: Some(Withdrawal::new(
                WithdrawnClass::NotFound,
                "NotFound",
                format!("resource {SIBLINGS_OTHER_RESOURCE} was not found"),
            )),
            status: 400,
            shape: ABSENCE_SHAPE,
            code: "NotFound",
            message: format!("resource {SIBLINGS_OTHER_RESOURCE} was not found"),
        },
        Case {
            // The same class from an owner of another kind, carrying another `Code` of the
            // family's error-code space (`smithy_query(query="shape",shape="ErrorCode")`:
            // `BadRequest`, `NotFound`, `Unprocessable`, …) and another sentence: the shape
            // is this model's, both of those are the owner's.
            case: "the not-found class of another owner, with its own code and sentence",
            resource_arn: SIBLINGS_OTHER_KIND,
            published: Some(Withdrawal::new(
                WithdrawnClass::NotFound,
                "Unprocessable",
                format!("{SIBLINGS_OTHER_KIND} names nothing this account holds"),
            )),
            status: 400,
            shape: ABSENCE_SHAPE,
            code: "Unprocessable",
            message: format!("{SIBLINGS_OTHER_KIND} names nothing this account holds"),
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
            shape: ABSENCE_SHAPE,
            code: "NotFound",
            message: format!("resource {ABSENT_CHANNEL} does not exist"),
        },
    ];

    for Case {
        case,
        resource_arn,
        published,
        status: expected_status,
        shape: expected_shape,
        code: expected_code,
        message: expected_message,
    } in rows
    {
        let emulator = Emulator::new();
        if let Some(refusal) = published {
            emulator.publish_refusal(resource_arn, refusal);
        }

        for (operation, declared_shapes, reply) in emulator.tagging_answers(resource_arn).await {
            let shape = error_shape(&reply).to_string();
            assert!(
                declared_shapes.contains(&shape.as_str()),
                "case {case:?} ({operation}): expected one of the error shapes this operation \
                 declares ({declared_shapes:?}), got {shape:?} with status {}",
                reply.status
            );
            assert_eq!(
                (
                    reply.status,
                    shape.clone(),
                    string_member(&reply.body, "Code"),
                    string_member(&reply.body, "Message")
                ),
                (
                    expected_status,
                    expected_shape.to_string(),
                    Some(expected_code.to_string()),
                    Some(expected_message.clone())
                ),
                "case {case:?} ({operation}): expected the one refusal this ARN earns \
                 ({expected_status} {expected_shape} {expected_code:?} {expected_message:?}), \
                 got {reply:?}"
            );
        }
    }
}
