// SPDX-License-Identifier: CC0-1.0

//! WHERE the device a command-execution REMOVAL addresses is read: in FRONT of the request's
//! own shape.
//!
//! `DeleteCommandExecution$targetArn` is "The Amazon Resource Number (ARN) of the target
//! device for which you want to delete command executions", and the removal is authorized
//! against the device it would delete from: a value that IS an ARN but names no device the
//! CALLER's account holds — another account's ARN, another service's, another IoT resource
//! type's, and an ARN of this account's own form naming a device neither the thing REGISTRY
//! holds nor any stored execution is addressed to — names a device this caller may not address
//! at all, and AWS refuses such a request on the ARN BEFORE it reports anything about the
//! request's members. The
//! refusal is the authorization one, HTTP 403 with the access-denied shape
//! ([`crate::scaffolded::ACCESS_DENIED_ERROR_TYPE`]) and [`NOT_IN_ACCOUNT_MESSAGE`] under the
//! capitalised `Message` that layer writes — not one of the errors this operation models
//! (`smithy_query(query="operation",operation="DeleteCommandExecution")`: `ConflictException`,
//! `InternalServerException`, `ThrottlingException`, `ValidationException`), because it is the
//! layer in FRONT of the service that answers it, exactly as the IAM decision is
//! ([`super::authorization`]).
//!
//! A `targetArn` naming a device the account DOES hold something of passes straight through:
//! the device is the caller's to address, so what is stored under it is the operation's own
//! question — an execution that is there is removed, and an `executionId` the device holds
//! nothing under leaves the removal nothing to do, which this operation models no not-found
//! error for. An execution is addressed by its `targetArn` alone, so the record a start left
//! keeps its device addressable whether or not the registry ever held it
//! ([`crate::state::command_execution_device`] is that one reading). A value that is no ARN at
//! all passes through too: it carries no
//! account to judge, so it is the malformed MEMBER the operation answers with its modelled
//! `ValidationException`.
//!
//! This decides nothing about the request's shape — the ORDER is the only thing the
//! centralized deserialize -> validate -> handle walk cannot express, since a handler runs
//! only after modelled-constraint enforcement, and a request whose `executionId` also breaks
//! its modelled bound is refused for the target it may not address rather than for the id.
//!
//! The REPORT of one execution (`GetCommandExecution`) takes no such decision: it models a
//! not-found error of its own and answers every ARN it will not read from with it
//! (`crate::ops::get_command_execution`), so the gate is the removal's alone.

use ::aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};

/// The operation this decision is about: the REMOVAL of one command execution, whose
/// `targetArn` is bound to the query (`smithy_query(query="operation",
/// operation="DeleteCommandExecution")`).
const DELETE_OPERATION: &str = "DeleteCommandExecution";

/// The member that removal names the device at, as the model spells it on the wire.
const TARGET_ARN_MEMBER: &str = "targetArn";

/// The sentence this refusal states: FIXED text end to end, naming the MEMBER that was not
/// accepted and interpolating neither the ARN nor the account — so a caller addressing a
/// device of another account learns nothing about what this account holds.
pub const NOT_IN_ACCOUNT_MESSAGE: &str = "targetArn not found in account";

/// The HTTP status the authorization layer in front of this service answers with.
const ACCESS_DENIED_STATUS: u16 = 403;

/// The member that layer writes its message under — capitalised, because the shape is the
/// front end's rather than one of the model's own
/// ([`crate::scaffolded::ACCESS_DENIED_SCHEMA`], where the same spelling is declared).
const MESSAGE_MEMBER: &str = "Message";

/// The refusal this request is answered with when its `targetArn` names no device the
/// caller's account holds, or `None` for every request this decision does not refuse — one
/// naming another operation, one carrying no `targetArn` at all, one whose value is no ARN
/// (the malformed member the operation itself answers) and one naming a device this account
/// holds something of.
pub fn refusal<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    operation: &str,
    req: &WireRequest,
) -> Option<WireResponse> {
    if operation != DELETE_OPERATION {
        return None;
    }
    let target_arn = super::request_query::value(req.uri(), TARGET_ARN_MEMBER)?;
    match crate::state::command_execution_device(engine, &target_arn) {
        Err(crate::state::CommandExecutionTargetRefusal::NotInAccount) => Some(refusal_response()),
        Ok(_) | Err(crate::state::CommandExecutionTargetRefusal::Malformed) => None,
    }
}

/// The wire answer to a `targetArn` naming no device this account holds: HTTP 403 with the
/// access-denied shape in the body's discriminator and in
/// [`super::ERROR_TYPE_HEADER`], and this decision's fixed sentence under the capitalised
/// `Message` — rendered through the ONE refusal envelope the gates in front of this service
/// share ([`super::json_refusal`]), so the layer that answered it is not something a client
/// can tell.
fn refusal_response() -> WireResponse {
    super::json_refusal(
        ACCESS_DENIED_STATUS,
        crate::scaffolded::ACCESS_DENIED_ERROR_TYPE,
        MESSAGE_MEMBER,
        NOT_IN_ACCOUNT_MESSAGE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A removal request addressing `target_arn`, encoded as an SDK client encodes one, or
    /// addressing no target at all.
    fn delete_request(target_arn: Option<&str>) -> WireRequest {
        let uri = match target_arn {
            Some(target_arn) => format!(
                "/command-executions/exec-1?{}",
                ::form_urlencoded::Serializer::new(String::new())
                    .append_pair(TARGET_ARN_MEMBER, target_arn)
                    .finish()
            ),
            None => "/command-executions/exec-1".to_string(),
        };
        let mut req = WireRequest::new(::aws_smithy_types::body::SdkBody::empty());
        req.set_uri(uri).expect("a target the test states");
        req
    }

    /// RULE: the removal is refused 403 for a `targetArn` that is an ARN naming no device the
    /// account holds, and for nothing else — an ARN naming a device the registry holds, or one
    /// a stored execution is addressed to, passes through, and a value that is no ARN is the
    /// operation's own malformed member.
    ///
    /// The rows differ along the FIELD that puts the ARN outside this account's devices: the
    /// account, the partition, the service, the IoT resource type and the device name, what
    /// the account holds of the device the ARN names (a registered thing, a device only an
    /// execution addresses, neither), plus the values that are no ARN at all and the request
    /// that carries no target.
    #[test]
    fn only_an_arn_naming_no_device_of_this_account_is_refused() {
        let account = ::engine::emulator_account_id();
        let engine = ::engine::InMemoryEngine::new();
        crate::state::service_state(&engine)
            .expect("the registry")
            .lock()
            .register_thing(
                "us-east-1",
                "laser-1".to_string(),
                crate::state::ThingConfiguration::default(),
            )
            .expect("the device is registered");
        // (case, the value the query carries, whether the gate refuses it)
        let rows: Vec<(&str, Option<String>, bool)> = vec![
            (
                "a thing ARN of this account the registry holds",
                Some(format!("arn:aws:iot:us-east-1:{account}:thing/laser-1")),
                false,
            ),
            (
                "a thing ARN of this account naming a device it holds nothing of",
                Some(format!("arn:aws:iot:us-east-1:{account}:thing/never-created")),
                true,
            ),
            (
                "a thing ARN of another account",
                Some("arn:aws:iot:us-east-1:111122223333:thing/laser-1".to_string()),
                true,
            ),
            (
                "a thing ARN in another partition of this account",
                Some(format!("arn:aws-us-gov:iot:us-east-1:{account}:thing/laser-1")),
                false,
            ),
            (
                "another service's ARN of this account",
                Some(format!("arn:aws:s3:us-east-1:{account}:thing/laser-1")),
                true,
            ),
            (
                "a thing GROUP of this account",
                Some(format!("arn:aws:iot:us-east-1:{account}:thinggroup/fleet")),
                true,
            ),
            (
                "a thing ARN of this account with no device name",
                Some(format!("arn:aws:iot:us-east-1:{account}:thing/")),
                true,
            ),
            (
                "a value that is no ARN",
                Some("laser-1".to_string()),
                false,
            ),
            ("the empty value", Some(String::new()), false),
            ("no target at all", None, false),
        ];

        for (case, value, expected) in rows {
            let req = delete_request(value.as_deref());
            let refused = refusal(&engine, DELETE_OPERATION, &req).is_some();
            assert_eq!(
                refused, expected,
                "case {case:?}: expected refused={expected} for {value:?}, got {refused}"
            );
            // Every other operation passes through, whatever its query carries.
            assert!(
                refusal(&engine, "GetCommandExecution", &req).is_none(),
                "case {case:?}: expected no refusal for another operation, got one"
            );
        }
    }

    /// RULE: the refusal this decision answers with is the authorization one — 403, the
    /// access-denied shape in the header and in the body's discriminator, and the fixed
    /// sentence under the capitalised `Message`.
    #[test]
    fn the_refusal_is_the_access_denied_answer() {
        let response = refusal_response();
        assert_eq!(
            response.status().as_u16(),
            ACCESS_DENIED_STATUS,
            "the target refusal is answered at {ACCESS_DENIED_STATUS}"
        );
        assert_eq!(
            response.headers().get(super::super::ERROR_TYPE_HEADER),
            Some(crate::scaffolded::ACCESS_DENIED_ERROR_TYPE),
            "a restJson1 client resolves the shape from this header"
        );
        let body: ::serde_json::Value = ::serde_json::from_slice(
            response.body().bytes().expect("the body is built in memory"),
        )
        .expect("the body is JSON");
        assert_eq!(
            (
                body.get("__type").and_then(::serde_json::Value::as_str),
                body.get("Message").and_then(::serde_json::Value::as_str),
            ),
            (
                Some(crate::scaffolded::ACCESS_DENIED_ERROR_TYPE),
                Some(NOT_IN_ACCOUNT_MESSAGE),
            ),
            "expected the access-denied shape and its message, got {body:?}"
        );
    }
}
