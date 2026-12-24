// SPDX-License-Identifier: CC0-1.0

//! What this service answers a tagging call that names ANOTHER family member's resource with,
//! end to end over HTTP.
//!
//! The wire harness is the lifecycle suite's ([`crate::app_instance_lifecycle::Emulator`]): this
//! service mounted on the production router over one shared engine, so what is pinned is the
//! emulator's HTTP behaviour rather than an internal helper.
//!
//! The RULE pinned here, one level above the one member and one status a recording shows:
//!
//! > This service is the family's declared owner of the generic `/tags` routes for a request
//! > that names no family endpoint host, so it answers them for EVERY member's resource — and it
//! > cannot read a sibling's store. For an ARN of a resource kind a sibling owns, what it
//! > answers is therefore that OWNER's refusal as the owner published it in the family's shared
//! > directory: the owner's error CLASS — and so the HTTP STATUS the owner answers in — with the
//! > owner's `Code` and sentence carried through unchanged, and this service's own `RequestId`
//! > naming the call. The class is mapped onto the shape THIS model declares for it.
//!
//! The rows span what the rule generalises over: which class the owner published (the family's
//! invalid-request, forbidden and not-found ones — three classes, three statuses, three error
//! shapes), which of the three routes serves the call, and whether the ARN is among the live
//! resources the owner published for its kind (served) or not (refused).

use serde_json::{json, Value};
use service_common::chime_tags::{ChimeTagDirectory, Withdrawal, WithdrawnClass};

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// A resource kind NO operation of this service mints — a sibling member's — so every ARN of it
/// is answered from what that sibling published and never from this service's own store.
/// Source: the resource type the Chime SDK Media Pipelines member mints its pipelines under
/// (`arn:aws:chime:<region>:<account>:media-pipeline/<id>`).
const SIBLING_KIND: &str = "media-pipeline";

/// The sentences the rows' owners word their refusals with. Each is this suite's stand-in for
/// "whatever the owner says": the rule is that the sentence is carried through unchanged, not
/// what any one member words it with.
const ABSENT_SENTENCE: &str = "that resource is not held here";

/// The refusals a row publishes, one per class the shared directory carries. Plain functions
/// because that is what the directory records for a KIND: the owner's answer for every absent
/// ARN of it at once.
fn absent_is_invalid_request(_resource_arn: &str) -> Withdrawal {
    Withdrawal::new(
        WithdrawnClass::InvalidRequest,
        "BadRequest",
        ABSENT_SENTENCE,
    )
}

fn absent_is_forbidden(_resource_arn: &str) -> Withdrawal {
    Withdrawal::new(WithdrawnClass::Forbidden, "Forbidden", ABSENT_SENTENCE)
}

fn absent_is_not_found(_resource_arn: &str) -> Withdrawal {
    Withdrawal::new(WithdrawnClass::NotFound, "NotFound", ABSENT_SENTENCE)
}

/// One row: the class an owner published for its kind, and the status and error shape this
/// service answers it in.
struct OwnersClass {
    case: &'static str,
    refusal: fn(&str) -> Withdrawal,
    code: &'static str,
    status: u16,
    error_shape: &'static str,
}

/// Every route of the shared tagging space, as `(route, method, path, body)` for `resource_arn`.
fn tagging_routes(resource_arn: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        (
            "ListTagsForResource",
            "GET",
            format!("/tags?arn={}", uri_encode(resource_arn)),
            None,
        ),
        (
            "TagResource",
            "POST",
            "/tags?operation=tag-resource".to_string(),
            Some(json!({
                "ResourceARN": resource_arn,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            })),
        ),
        (
            "UntagResource",
            "POST",
            "/tags?operation=untag-resource".to_string(),
            Some(json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
        ),
    ]
}

/// RULE: the owner's class decides the status and the error shape this service answers a
/// tagging call for a sibling's absent resource in, and the owner's `Code` and sentence travel
/// with it — on every one of the three routes.
#[tokio::test]
async fn a_siblings_published_refusal_is_answered_in_the_class_the_owner_published() {
    let rows: [OwnersClass; 3] = [
        OwnersClass {
            case: "the owner refuses an absent resource as an invalid request",
            refusal: absent_is_invalid_request,
            code: "BadRequest",
            status: 400,
            error_shape: "BadRequestException",
        },
        OwnersClass {
            case: "the owner refuses an absent resource as forbidden",
            refusal: absent_is_forbidden,
            code: "Forbidden",
            status: 403,
            error_shape: "ForbiddenException",
        },
        OwnersClass {
            case: "the owner refuses an absent resource as one that is not there",
            refusal: absent_is_not_found,
            code: "NotFound",
            status: 404,
            error_shape: "NotFoundException",
        },
    ];

    for row in rows {
        let OwnersClass {
            case,
            refusal,
            code,
            status: expected_status,
            error_shape,
        } = row;
        let emulator = Emulator::new();
        // The sibling states the kind it owns, exactly as a mounted owner does — before any
        // resource of it exists, which is the state a client that created nothing is in.
        emulator
            .engine()
            .state::<ChimeTagDirectory>()
            .lock()
            .publish_resource_kind(SIBLING_KIND, refusal);

        let absent = format!(
            "arn:aws:chime:us-west-2:000000000000:{SIBLING_KIND}/\
             8f14e45f-ceea-467a-9ba1-3d1e2b3c4d5e"
        );
        for (route, method, path, body) in tagging_routes(&absent) {
            let (status, headers, payload) =
                emulator.call_with_headers(method, &path, body).await;
            assert_eq!(
                (status, payload["Code"].as_str(), payload["Message"].as_str()),
                (expected_status, Some(code), Some(ABSENT_SENTENCE)),
                "case {case:?} ({route}): expected the owner's refusal carried through, got \
                 {status} {payload:?}"
            );
            let errortype = headers
                .get("x-amzn-errortype")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string();
            assert!(
                errortype.starts_with(error_shape),
                "case {case:?} ({route}): expected the error shape {error_shape} on the wire, \
                 got {errortype:?}"
            );
            // Every client-error body of this service names the request it answers, whichever
            // member's refusal it carries.
            let request_id = payload["RequestId"].as_str().unwrap_or_default();
            assert!(
                !request_id.is_empty(),
                "case {case:?} ({route}): expected the refusal to name the request it answers, \
                 got {payload:?}"
            );
        }
    }
}

/// RULE (the other direction): an ARN the owner published as a LIVE resource of that kind is
/// SERVED — the publication refuses the absent ARNs of a kind, never the ones that exist — and
/// the tags written through these routes are read back through them.
#[tokio::test]
async fn an_arn_the_owner_published_as_live_is_served_by_these_routes() {
    let emulator = Emulator::new();
    let live = "arn:aws:chime:us-west-2:000000000000:media-pipeline/\
                11111111-2222-4333-8444-555555555555";
    {
        let directory = emulator.engine().state::<ChimeTagDirectory>();
        let mut directory = directory.lock();
        directory.publish_resource_kind(SIBLING_KIND, absent_is_not_found);
        directory.publish_live_resource(live, absent_is_not_found);
    }

    let (status, body) = emulator
        .call(
            "POST",
            "/tags?operation=tag-resource",
            Some(json!({
                "ResourceARN": live,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            })),
        )
        .await;
    assert_eq!(
        status, 204,
        "expected a live resource of a sibling's kind to be tagged, got {status} {body:?}"
    );

    let (status, body) = emulator
        .call("GET", &format!("/tags?arn={}", uri_encode(live)), None)
        .await;
    assert_eq!(
        (status, body["Tags"].as_array().map(Vec::len)),
        (200, Some(1)),
        "expected the tag written through these routes to be read back, got {status} {body:?}"
    );

    let (status, body) = emulator
        .call(
            "POST",
            "/tags?operation=untag-resource",
            Some(json!({ "ResourceARN": live, "TagKeys": ["env"] })),
        )
        .await;
    assert_eq!(
        status, 204,
        "expected the untag of a live resource to be served, got {status} {body:?}"
    );
}
