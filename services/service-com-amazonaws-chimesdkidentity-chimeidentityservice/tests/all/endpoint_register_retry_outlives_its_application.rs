// SPDX-License-Identifier: CC0-1.0

//! What a Chime SDK Identity endpoint register's `ClientRequestToken` already bought is
//! answered BEFORE the Amazon PINPOINT APPLICATION precondition that can refuse the call.
//!
//! RULE: a create whose `@idempotencyToken` this service has already spent answers from the
//! request that token MADE — the resource it minted for a byte-identical repeat, the modelled
//! conflict for a repeat carrying different members — and that answer is resolved before every
//! precondition the call can be refused on, so a change made to the world after the first call
//! was served cannot turn an honest retry into a failure.
//!
//! The change this suite makes to the world is Pinpoint's: the application each register below
//! resolves is one Pinpoint's own `CreateApp` minted on the SAME engine that serves Chime SDK
//! Identity — through the harness its sibling `endpoint_resolves_its_pinpoint_application`
//! states — and it is withdrawn through Pinpoint's own `DeleteApp` between the register and its
//! retry: the one precondition of this operation that is not this service's own state, and the
//! only one a caller can flip between two otherwise identical calls.
//!
//! The rows differ along what the rule generalises over: the endpoint `Type` the register
//! carries (every value of `AppInstanceUserEndpointType`), which optional members it carries
//! (`Name` and `AllowMessages`, each of its two values, present and absent), whether the
//! application the register resolved is still held or has since been deleted, and — for the
//! repeat that is NOT a retry — which single member of the request the repeat changes
//! (`Type`, `ResourceArn`, `Name`, `AllowMessages`, `EndpointAttributes`).
//!
//! Sources: `smithy_query(query="operation",operation="RegisterAppInstanceUserEndpoint")` —
//! `ClientRequestToken` carrying `@idempotencyToken`, success `code: 201`, `ConflictException`
//! at 409 and `ForbiddenException` at 403;
//! `smithy_query(query="shape",shape="AppInstanceUserEndpointType")` for the endpoint types,
//! `smithy_query(query="shape",shape="AllowMessages")` for `ALL` / `NONE`, and
//! `smithy_query(query="shape",shape="EndpointAttributes")` for `DeviceToken` /
//! `VoipDeviceToken`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::endpoint_resolves_its_pinpoint_application::{
    app_instance_user, create_application, delete_application, endpoint_state, pinpoint_arn,
    register, register_body, registered_endpoint_ids, router, Reply, ENDPOINT_TYPES,
};

/// The sentence the modelled conflict carries when a token already names a resource and the
/// request it is presented with is not the one that token made.
const TOKEN_ALREADY_ASSOCIATED: &str =
    "The provided ClientRequestToken is already associated with an existing resource.";

/// The sentence a register whose `ResourceArn`'s application does not resolve is refused with.
const UNAUTHORIZED_ACTION: &str = "You are not authorized to perform this action.";

/// One register request, as the members a retry has to repeat byte for byte.
#[derive(Clone)]
struct Registration {
    token: String,
    endpoint_type: &'static str,
    resource_arn: String,
    name: Option<&'static str>,
    allow_messages: Option<&'static str>,
    device_token: &'static str,
}

impl Registration {
    /// The request body, carrying only the optional members this registration sets.
    fn body(&self) -> Value {
        let mut body = json!({
            "ClientRequestToken": self.token,
            "Type": self.endpoint_type,
            "ResourceArn": self.resource_arn,
            "EndpointAttributes": { "DeviceToken": self.device_token },
        });
        let map = body.as_object_mut().expect("the body is a JSON object");
        if let Some(name) = self.name {
            map.insert("Name".to_string(), json!(name));
        }
        if let Some(allow) = self.allow_messages {
            map.insert("AllowMessages".to_string(), json!(allow));
        }
        body
    }
}

/// Send `registration` as a register of `user`.
async fn send(router: &MultiServiceRouter, user: &str, registration: &Registration) -> Reply {
    register_body(router, user, &registration.body()).await
}

/// Assert `answer` is a served register and answer the `EndpointId` it minted.
fn served_endpoint_id(case: &str, answer: &Reply) -> String {
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected the register to be served 201, got {} {:?}",
        answer.status, answer.body
    );
    let endpoint_id = answer.string("EndpointId").to_string();
    assert!(
        !endpoint_id.is_empty(),
        "case {case:?}: a served register answers with an EndpointId, got {:?}",
        answer.body
    );
    endpoint_id
}

/// The registrations one user is served, one per combination the rule generalises over: every
/// endpoint `Type`, with and without `Name`, and each value of `AllowMessages` as well as none.
fn rows(application_arn: &str) -> Vec<(String, Registration)> {
    let optional: [(&str, Option<&'static str>, Option<&'static str>); 4] = [
        ("no Name and no AllowMessages", None, None),
        (
            "a Name and AllowMessages ALL",
            Some("primary device"),
            Some("ALL"),
        ),
        (
            "a Name and AllowMessages NONE",
            Some("muted device"),
            Some("NONE"),
        ),
        ("AllowMessages ALL and no Name", None, Some("ALL")),
    ];
    let mut rows = Vec::new();
    for endpoint_type in ENDPOINT_TYPES {
        for (index, (label, name, allow_messages)) in optional.iter().enumerate() {
            rows.push((
                format!("{endpoint_type} with {label}"),
                Registration {
                    // `ClientRequestToken` is `^[-_a-zA-Z0-9]*$`.
                    token: format!("retry-{endpoint_type}-{index}"),
                    endpoint_type,
                    resource_arn: application_arn.to_string(),
                    name: *name,
                    allow_messages: *allow_messages,
                    device_token: "device-token",
                },
            ));
        }
    }
    rows
}

/// RULE: a byte-identical repeat of a register this service already served answers with the
/// endpoint that register minted, registering nothing new, even once the Pinpoint application
/// the register resolved has been deleted — the answer the token owes was settled when the
/// register was served, and the endpoint it minted is still the user's, still reported by
/// `DescribeAppInstanceUserEndpoint` and `ListAppInstanceUserEndpoints`.
#[tokio::test]
async fn an_identical_retry_is_replayed_after_its_application_is_deleted() {
    let router = router();
    let user = app_instance_user(&router, "retry-owner").await;
    let withdrawn = create_application(&router, "retry-withdrawn").await;
    let held = create_application(&router, "retry-held").await;

    // Every row is served first, against an application Pinpoint holds.
    let withdrawn_rows = rows(&pinpoint_arn(&withdrawn));
    let held_rows = rows(&pinpoint_arn(&held))
        .into_iter()
        .map(|(case, mut registration)| {
            registration.token = format!("{}-held", registration.token);
            (format!("{case}, application still held"), registration)
        })
        .collect::<Vec<_>>();

    let mut minted = Vec::new();
    for (case, registration) in withdrawn_rows.iter().chain(held_rows.iter()) {
        let answer = send(&router, &user, registration).await;
        minted.push(served_endpoint_id(case, &answer));
    }

    // The world changes under the served registers: the application half of them resolved is
    // withdrawn through Pinpoint's own delete.
    delete_application(&router, &withdrawn).await;

    for ((case, registration), endpoint_id) in withdrawn_rows
        .iter()
        .chain(held_rows.iter())
        .zip(minted.iter())
    {
        let retried = send(&router, &user, registration).await;
        assert_eq!(
            (retried.status, retried.string("EndpointId")),
            (201, endpoint_id.as_str()),
            "case {case:?}: expected the retry to replay the endpoint the first register \
             minted ({endpoint_id}), got {} {:?}",
            retried.status,
            retried.body
        );

        // The endpoint the retry named is the one the user still holds.
        let state = endpoint_state(&router, &user, endpoint_id).await;
        assert_eq!(
            (state.0.as_str(), state.1.as_deref()),
            ("ACTIVE", None),
            "case {case:?}: the registered endpoint is unchanged by the retry, got {state:?}"
        );
    }

    let listed = registered_endpoint_ids(&router, &user).await;
    assert_eq!(
        listed.len(),
        minted.len(),
        "expected the retries to register nothing new: {} endpoint(s) listed against the {} \
         served registers {minted:?}",
        listed.len(),
        minted.len()
    );
    for endpoint_id in &minted {
        assert!(
            listed.contains(endpoint_id),
            "expected the listing to still report the endpoint {endpoint_id}, got {listed:?}"
        );
    }
}

/// Which single member a repeat of a served register changes, which is what makes it a reuse of
/// the token rather than a retry of the request.
fn mismatching_members(
    original: &Registration,
    other_application: &str,
) -> Vec<(&'static str, Registration)> {
    let mut rows = Vec::new();

    let mut other_type = original.clone();
    other_type.endpoint_type = ENDPOINT_TYPES
        .iter()
        .find(|candidate| **candidate != original.endpoint_type)
        .expect("the model declares more than one endpoint type");
    rows.push(("a different Type", other_type));

    let mut other_resource = original.clone();
    other_resource.resource_arn = other_application.to_string();
    rows.push(("a different ResourceArn", other_resource));

    let mut other_name = original.clone();
    other_name.name = Some("renamed device");
    rows.push(("a different Name", other_name));

    let mut other_allow = original.clone();
    other_allow.allow_messages = Some(match original.allow_messages {
        Some("NONE") => "ALL",
        _ => "NONE",
    });
    rows.push(("a different AllowMessages", other_allow));

    let mut other_attributes = original.clone();
    other_attributes.device_token = "another-device-token";
    rows.push(("different EndpointAttributes", other_attributes));

    rows
}

/// RULE: a repeat that differs in any member the register persists is a reuse of a spent token
/// rather than a retry, so it earns the modelled conflict — and that too is decided before the
/// Pinpoint precondition, so a repeat whose application no longer resolves is answered as the
/// reuse it is rather than as an authorization failure.
#[tokio::test]
async fn a_repeat_with_other_members_earns_the_token_conflict_after_the_deletion() {
    let router = router();
    let user = app_instance_user(&router, "reuse-owner").await;
    let withdrawn = create_application(&router, "reuse-withdrawn").await;
    let never_created = format!("{:032x}", 0x7a57u128);

    let mut served = Vec::new();
    for (case, registration) in rows(&pinpoint_arn(&withdrawn)) {
        let answer = send(&router, &user, &registration).await;
        let endpoint_id = served_endpoint_id(&case, &answer);
        served.push((case, registration, endpoint_id));
    }

    delete_application(&router, &withdrawn).await;

    for (case, registration, endpoint_id) in &served {
        // The repeat's other application resolves no further than the deleted one: before the
        // token is resolved there is nothing to tell the two refusals apart.
        for (member, mismatched) in
            mismatching_members(registration, &pinpoint_arn(&never_created))
        {
            let case = format!("{case}, repeated with {member}");
            let answer = send(&router, &user, &mismatched).await;
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (409, "ConflictException"),
                "case {case:?}: expected the modelled token conflict, got {} {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                answer.message(),
                TOKEN_ALREADY_ASSOCIATED,
                "case {case:?}: expected the token-already-associated sentence, got {:?}",
                answer.body
            );
        }

        // Nothing the reuse did touched the endpoint the token stands for.
        let state = endpoint_state(&router, &user, endpoint_id).await;
        assert_eq!(
            (state.0.as_str(), state.1.as_deref()),
            ("ACTIVE", None),
            "case {case:?}: the registered endpoint is unchanged by a reused token, got \
             {state:?}"
        );
    }

    let listed = registered_endpoint_ids(&router, &user).await;
    assert_eq!(
        listed.len(),
        served.len(),
        "expected every refused reuse to register nothing: {} endpoint(s) listed against {} \
         served registers",
        listed.len(),
        served.len()
    );
}

/// RULE: resolving the token first takes nothing away from the precondition itself — a register
/// carrying a token this service has NOT spent is still refused 403 when Pinpoint answers it
/// holds no application under the `ResourceArn`, whether that application never existed or has
/// been deleted since.
#[tokio::test]
async fn a_fresh_token_is_still_refused_for_an_application_that_does_not_resolve() {
    let router = router();
    let user = app_instance_user(&router, "fresh-owner").await;
    let withdrawn = create_application(&router, "fresh-withdrawn").await;
    delete_application(&router, &withdrawn).await;

    let unresolvable = [
        (
            "an application Pinpoint held and has deleted",
            withdrawn.clone(),
        ),
        (
            "an application of the minted form that was never created",
            format!("{:032x}", 0x7a57u128),
        ),
    ];

    for (row, (label, application_id)) in unresolvable.into_iter().enumerate() {
        for endpoint_type in ENDPOINT_TYPES {
            let case = format!("{label} ({endpoint_type})");
            let answer = register(
                &router,
                &user,
                &format!("fresh-{row}-{endpoint_type}"),
                endpoint_type,
                &pinpoint_arn(&application_id),
            )
            .await;
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (403, "ForbiddenException"),
                "case {case:?}: expected the modelled 403 refusal, got {} {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                answer.message(),
                UNAUTHORIZED_ACTION,
                "case {case:?}: expected the fixed refusal sentence, got {:?}",
                answer.body
            );
        }
    }

    let listed = registered_endpoint_ids(&router, &user).await;
    assert!(
        listed.is_empty(),
        "expected a refused register to leave no endpoint, got {listed:?}"
    );
}
