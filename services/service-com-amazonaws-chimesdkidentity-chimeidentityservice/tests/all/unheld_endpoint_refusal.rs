// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal every endpoint-keyed operation serves for an `EndpointId` the live
//! `AppInstanceUser` it was addressed to holds no endpoint under.
//!
//! The RULE pinned here: `DescribeAppInstanceUserEndpoint`, `UpdateAppInstanceUserEndpoint`
//! and `DeregisterAppInstanceUserEndpoint` all answer such a call with the modelled
//! permanent refusal — HTTP 403, `Code` `Forbidden`, the service's one forbidden sentence —
//! whichever way the id came to name no endpoint of that user, and store nothing for it, so
//! an endpoint the user does hold is still served afterwards.
//!
//! The table spans the ways a live user holds no endpoint under an id: an id nothing ever
//! minted, a respelling of a minted one, an id minted for another user, an id this user has
//! deregistered, and any id at all put to a user that has registered nothing — crossed with
//! the three operations, which is the one path all three now read the refusal from.

use serde_json::{json, Value};

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The fixed sentence the service refuses a request with that addresses something the
/// caller may not act on, as the modelled `ForbiddenException` ("The client is permanently
/// forbidden from making the request") carries it.
const FORBIDDEN_MESSAGE: &str = "You are not allowed to make this request.";

/// The `Code` of that permanent refusal, one of the values the model's `ErrorCode`
/// enumerates (`smithy_query(query="shape",shape="ErrorCode")`).
const FORBIDDEN_CODE: &str = "Forbidden";

/// A well-formed Amazon Pinpoint application ARN, the `ResourceArn` a register carries.
///
/// Source: Pinpoint publishes `mobiletargeting` as its ARN namespace and writes an
/// application as `apps/<application-id>` (32 hexadecimal characters);
/// `smithy_query(query="operation",operation="RegisterAppInstanceUserEndpoint")` documents
/// `ResourceArn` as that application's ARN.
fn pinpoint_arn(seed: u128) -> String {
    format!("arn:aws:mobiletargeting:us-east-1:123456789012:apps/{seed:032x}")
}

/// `POST /app-instance-users/{AppInstanceUserArn}/endpoints`, answering with the minted
/// `EndpointId`.
async fn register(emulator: &Emulator, user_arn: &str, token: &str, seed: u128) -> String {
    let (status, answer) = emulator
        .call(
            "POST",
            &format!("/app-instance-users/{}/endpoints", uri_encode(user_arn)),
            Some(json!({
                "ClientRequestToken": token,
                "Type": "APNS",
                "ResourceArn": pinpoint_arn(seed),
                "EndpointAttributes": { "DeviceToken": format!("device-token-{seed}") },
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "expected the register for {token:?} to answer 201, got {status} {answer:?}"
    );
    answer["EndpointId"]
        .as_str()
        .unwrap_or_else(|| panic!("the register for {token:?} returned no EndpointId: {answer:?}"))
        .to_string()
}

/// `GET /app-instance-users/{AppInstanceUserArn}/endpoints/{EndpointId}`.
async fn describe_endpoint(emulator: &Emulator, user_arn: &str, endpoint_id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!(
                "/app-instance-users/{}/endpoints/{}",
                uri_encode(user_arn),
                uri_encode(endpoint_id)
            ),
            None,
        )
        .await
}

/// `PUT /app-instance-users/{AppInstanceUserArn}/endpoints/{EndpointId}`.
async fn update_endpoint(emulator: &Emulator, user_arn: &str, endpoint_id: &str) -> (u16, Value) {
    emulator
        .call(
            "PUT",
            &format!(
                "/app-instance-users/{}/endpoints/{}",
                uri_encode(user_arn),
                uri_encode(endpoint_id)
            ),
            Some(json!({ "Name": "renamed", "AllowMessages": "NONE" })),
        )
        .await
}

/// `DELETE /app-instance-users/{AppInstanceUserArn}/endpoints/{EndpointId}`.
async fn deregister_endpoint(
    emulator: &Emulator,
    user_arn: &str,
    endpoint_id: &str,
) -> (u16, Value) {
    emulator
        .call(
            "DELETE",
            &format!(
                "/app-instance-users/{}/endpoints/{}",
                uri_encode(user_arn),
                uri_encode(endpoint_id)
            ),
            None,
        )
        .await
}

/// An `AppInstance` and one user under it.
async fn user(emulator: &Emulator, label: &str) -> String {
    let instance = emulator
        .app_instance(&format!("unheld-{label}"), &format!("tok-unheld-{label}"))
        .await;
    emulator
        .user(&instance, label, &format!("tok-unheld-{label}-user"))
        .await
}

/// The same minted id with its last character changed, which is an id of the same shape
/// that names no endpoint.
fn respelled(endpoint_id: &str) -> String {
    let mut respelling = endpoint_id.to_string();
    let last = respelling
        .pop()
        .expect("a minted EndpointId is never empty");
    let replacement = if last == 'a' { 'b' } else { 'a' };
    respelling.push(replacement);
    respelling
}

/// RULE: every endpoint-keyed operation refuses an `EndpointId` the live
/// `AppInstanceUser` it is addressed to holds no endpoint under with the modelled permanent
/// refusal — 403, `Forbidden`, the one forbidden sentence — whichever way the id came to
/// name no endpoint of that user, and writes nothing for it.
#[tokio::test]
async fn every_endpoint_keyed_call_refuses_an_id_the_user_does_not_hold_the_same_way() {
    let emulator = Emulator::new();
    let holder = user(&emulator, "holder").await;
    let other = user(&emulator, "other").await;
    let empty_handed = user(&emulator, "empty").await;

    // The endpoint the holder keeps for the whole test, so the refusals can be shown to
    // leave a live endpoint of the same user alone.
    let kept = register(&emulator, &holder, "tok-unheld-kept", 1).await;
    // An id this holder registered and then deregistered.
    let deregistered = register(&emulator, &holder, "tok-unheld-gone", 2).await;
    let (status, answer) = deregister_endpoint(&emulator, &holder, &deregistered).await;
    assert_eq!(
        (status, &answer),
        (204, &Value::Null),
        "expected the deregister of a held endpoint to answer 204 with no body, got \
         {status} {answer:?}"
    );
    // An id minted for ANOTHER user, which this holder still does not hold.
    let another_users = register(&emulator, &other, "tok-unheld-other", 3).await;
    let respelling = respelled(&kept);

    // Rows: (label, the user the call is addressed to, the id it names).
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "an id nothing ever minted",
            holder.as_str(),
            "endpoint-id-no-register-ever-minted".to_string(),
        ),
        (
            "a respelling of an id this user holds",
            holder.as_str(),
            respelling,
        ),
        (
            "an id minted for another user",
            holder.as_str(),
            another_users.clone(),
        ),
        (
            "an id this user deregistered",
            holder.as_str(),
            deregistered.clone(),
        ),
        (
            "an id put to a user that has registered nothing",
            empty_handed.as_str(),
            kept.clone(),
        ),
    ];

    for (label, user_arn, endpoint_id) in rows {
        for (operation, (status, answer)) in [
            (
                "DescribeAppInstanceUserEndpoint",
                describe_endpoint(&emulator, user_arn, &endpoint_id).await,
            ),
            (
                "UpdateAppInstanceUserEndpoint",
                update_endpoint(&emulator, user_arn, &endpoint_id).await,
            ),
            (
                "DeregisterAppInstanceUserEndpoint",
                deregister_endpoint(&emulator, user_arn, &endpoint_id).await,
            ),
        ] {
            let case = format!("{operation}/{label}");
            assert_eq!(
                (status, answer["Code"].as_str(), answer["Message"].as_str()),
                (403, Some(FORBIDDEN_CODE), Some(FORBIDDEN_MESSAGE)),
                "case {case:?}: expected the modelled permanent refusal \
                 (403, {FORBIDDEN_CODE:?}, {FORBIDDEN_MESSAGE:?}), got {status} {answer:?}"
            );
        }
    }

    // None of those refusals touched the endpoint the holder does hold, nor the one the
    // other user holds: both are still described.
    for (owner, held) in [(&holder, &kept), (&other, &another_users)] {
        let (status, answer) = describe_endpoint(&emulator, owner, held).await;
        assert_eq!(
            (
                status,
                answer["AppInstanceUserEndpoint"]["EndpointId"].as_str()
            ),
            (200, Some(held.as_str())),
            "case {owner:?}: expected the held endpoint {held:?} to still be described, got \
             {status} {answer:?}"
        );
    }
}
