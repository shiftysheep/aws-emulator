// SPDX-License-Identifier: CC0-1.0

//! The TASK SCALE-IN PROTECTION ENDPOINT a program inside a task reads and sets its own task's
//! protection at: the address Amazon ECS puts in every container's environment for the agent's
//! own API, and what that API answers under it.
//!
//! # The rule this module implements
//!
//! `UpdateTaskProtection` is the API a client protects a task from scale-in with, and its own
//! doc states where a program inside the task does the same: "If you prefer to set task
//! protection from within the container, we recommend using the Task scale-in protection
//! endpoint." That endpoint is the agent's, reached at the address every container's
//! environment carries under [`TASK_PROTECTION_AGENT_URI_VARIABLE`], and it serves ONE path
//! ([`TASK_PROTECTION_PATH`]):
//!
//! * a `GET` of it REPORTS the protection the task holds — the same `protectionEnabled` and
//!   expiry `GetTaskProtection` answers for that task, because both read the one expiry the
//!   store keeps;
//! * a `PUT` of it SETS that protection from the request's own `ProtectionEnabled` and
//!   `ExpiresInMinutes`, held to the very bounds the API holds the same members to
//!   ([`MIN_TASK_PROTECTION_MINUTES`], [`MAX_TASK_PROTECTION_MINUTES`] and the
//!   [`DEFAULT_TASK_PROTECTION_MINUTES`] a request naming no period gets), so a task protected
//!   from inside is protected for exactly as long as one protected through the API.
//!
//! The protection itself is NOT state of this endpoint: it is the expiry the task record holds
//! (`protection_expires_at` on [`super::TaskRecord`]), so what a program sets here is what a
//! client reads back through `GetTaskProtection` and what the scheduler passes over when it
//! scales a service in.
//!
//! A task that belongs to no service is one no task-protection call may act on — "This
//! operation is only supported for tasks belonging to an Amazon ECS service. Invoking this
//! operation for a standalone task will result in an `TASK_NOT_VALID` failure" — and this
//! endpoint reports that failure under the task's own ARN, as the API reports it in `failures`.
//!
//! # No socket, no host
//!
//! Nothing here listens on a port or dials one. The endpoint is a server the container's own
//! HTTP client is given ([`super::container_http_client`]), answering out of this store under
//! its lock through the same seam the task's metadata and its credentials are answered through
//! ([`::service_common::served_http_addresses::ServesHttp`]) — so one request of a container's
//! session is read one way whatever inside the task answers it.

use ::service_common::served_http_addresses::{AddressAnswer, ServesHttp};

use super::task_metadata_endpoint::{
    container_metadata_id, task_metadata_host, DOCUMENT_MEDIA_TYPE, GET_METHOD, OK_STATUS,
};
use super::*;

/// The environment variable Amazon ECS injects the address of the AGENT's own API into, which a
/// program inside the task spells the protection endpoint under
/// (`$ECS_AGENT_URI/task-protection/v1/state`).
pub const TASK_PROTECTION_AGENT_URI_VARIABLE: &str = "ECS_AGENT_URI";

/// The collection the agent's API for one container is served under, beneath the link-local
/// address the task's own endpoints answer at
/// ([`super::task_metadata_endpoint::TASK_METADATA_HOST_OCTETS`]).
const AGENT_API_SEGMENT: &str = "api";

/// The one path the agent's API answers task protection at, under the address its variable
/// carries: the version of that endpoint and the state it holds.
const TASK_PROTECTION_PATH: &str = "/task-protection/v1/state";

/// The method a program SETS the protection with, against the [`GET_METHOD`] that reports it.
const PUT_METHOD: &str = "PUT";

/// The status the endpoint answers a request it will not act on with — a period outside the
/// range the member documents, a body it cannot read, and a task no protection call may act on.
const BAD_REQUEST_STATUS: u16 = 400;

/// The members of the request a `PUT` carries, as that endpoint names them.
const PROTECTION_ENABLED_MEMBER: &str = "ProtectionEnabled";
const EXPIRES_IN_MINUTES_MEMBER: &str = "ExpiresInMinutes";

/// The members of the documents it answers: the protection it reports, the failure it reports
/// about the task, and the error it refuses a request with.
const PROTECTION_MEMBER: &str = "protection";
const FAILURE_MEMBER: &str = "failure";
const ERROR_MEMBER: &str = "Error";
const TASK_ARN_MEMBER: &str = "TaskArn";
const PROTECTION_ENABLED_REPORTED: &str = "ProtectionEnabled";
const EXPIRATION_DATE_MEMBER: &str = "ExpirationDate";
const FAILURE_ARN_MEMBER: &str = "Arn";
const FAILURE_REASON_MEMBER: &str = "Reason";
const FAILURE_DETAIL_MEMBER: &str = "Detail";
const ERROR_CODE_MEMBER: &str = "Code";
const ERROR_MESSAGE_MEMBER: &str = "Message";

/// The error code every refusal of this endpoint carries, which is the one the API refuses the
/// same values under: `UpdateTaskProtection` models `InvalidParameterException` for "the
/// specified parameter isn't valid".
const INVALID_PARAMETER_CODE: &str = "InvalidParameterException";

/// How long a task stays protected when the request names no period.
/// `UpdateTaskProtection$expiresInMinutes`: "If you don't specify the time, then the task is
/// automatically protected for 120 minutes (2 hours)."
pub const DEFAULT_TASK_PROTECTION_MINUTES: i32 = 120;

/// The shortest protection period the request may name. Same member: "You can specify a value
/// from 1 minute to up to 2,880 minutes (48 hours)."
pub const MIN_TASK_PROTECTION_MINUTES: i32 = 1;

/// The longest protection period the request may name — the other end of the same sentence.
pub const MAX_TASK_PROTECTION_MINUTES: i32 = 2_880;

/// How a refusal NAMES that period: `UpdateTaskProtection$expiresInMinutes`, as the wire spells
/// it.
///
/// The three above and this one are held HERE, with the endpoint that serves the same
/// protection in-task, and read from here by the API operation as well
/// ([`crate::ops::update_task_protection`]) — so the period one of them accepts is the period
/// the other accepts, and a value outside it is refused in one sentence however it was stated.
pub const TASK_PROTECTION_MINUTES_MEMBER: &str = "expiresInMinutes";

/// The ADDRESS the agent's API for `container` is reached at, which is what that container's
/// environment carries under [`TASK_PROTECTION_AGENT_URI_VARIABLE`].
///
/// It names the container the same way the task metadata endpoint beside it does
/// ([`super::task_metadata_endpoint::container_metadata_uri`]): one container's endpoints are
/// one container's, so the id in both addresses is the same id.
#[must_use]
pub fn container_agent_uri(container: &ContainerRecord) -> String {
    format!(
        "http://{}/{AGENT_API_SEGMENT}/{}",
        task_metadata_host(),
        container_metadata_id(container)
    )
}

/// The variable and the value one container's environment carries for that endpoint.
#[must_use]
pub fn task_protection_agent_variable(container: &ContainerRecord) -> (String, String) {
    (
        TASK_PROTECTION_AGENT_URI_VARIABLE.to_string(),
        container_agent_uri(container),
    )
}

/// Whether `path` is the protection state of the container whose endpoint id is `id` — the path
/// a program inside that container spells as `$ECS_AGENT_URI/task-protection/v1/state`, however
/// a client writes its trailing separator.
fn protection_asked_for(path: &str, id: &str) -> bool {
    path.trim_end_matches('/') == format!("/{AGENT_API_SEGMENT}/{id}{TASK_PROTECTION_PATH}")
}

/// What a `PUT` of the protection state ASKS FOR: whether the task is to be protected, and for
/// how long where the request names a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RequestedProtection {
    /// `ProtectionEnabled` — "Specify `true` to mark a task for protection and `false` to unset
    /// protection", which is the API member's own meaning and its own default of `false`.
    enabled: bool,
    /// `ExpiresInMinutes`, for a request that names one.
    minutes: Option<i32>,
}

/// The protection a `PUT` carrying `body` asks for, or the sentence the request is refused with.
///
/// The body is a JSON object naming those two members, read case-insensitively because the
/// agent's own reading of it is. A request naming no `ProtectionEnabled` asks for the member's
/// documented default — `UpdateTaskProtection$protectionEnabled` is "(Boolean, default false)"
/// — so a body that names nothing unsets protection rather than being refused; a member whose
/// value is of another type than the member takes is a value this endpoint cannot read, and is
/// refused naming that member.
pub(super) fn requested_protection(body: Option<&str>) -> Result<RequestedProtection, String> {
    let Some(body) = body.map(str::trim).filter(|body| !body.is_empty()) else {
        return Ok(RequestedProtection {
            enabled: false,
            minutes: None,
        });
    };
    let Ok(::serde_json::Value::Object(document)) =
        ::serde_json::from_str::<::serde_json::Value>(body)
    else {
        return Err(unreadable_member_message(PROTECTION_ENABLED_MEMBER));
    };
    let named = |member: &str| {
        document
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(member))
            .map(|(_, value)| value)
    };
    let enabled = match named(PROTECTION_ENABLED_MEMBER) {
        None | Some(::serde_json::Value::Null) => false,
        Some(::serde_json::Value::Bool(stated)) => *stated,
        Some(_) => return Err(unreadable_member_message(PROTECTION_ENABLED_MEMBER)),
    };
    let minutes = match named(EXPIRES_IN_MINUTES_MEMBER) {
        None | Some(::serde_json::Value::Null) => None,
        Some(::serde_json::Value::Number(stated)) => Some(
            stated
                .as_i64()
                .and_then(|stated| i32::try_from(stated).ok())
                .ok_or_else(|| unreadable_member_message(EXPIRES_IN_MINUTES_MEMBER))?,
        ),
        Some(_) => return Err(unreadable_member_message(EXPIRES_IN_MINUTES_MEMBER)),
    };
    Ok(RequestedProtection { enabled, minutes })
}

/// The sentence a member whose value is not of the type that member takes is refused with: the
/// member, and nothing of the value the request carried.
///
/// Only the BOUND refusal of this endpoint is recorded behavior (and it is the API's own
/// sentence, [`super::integer_bound_message`]); a body the endpoint cannot read at all is
/// refused in the same shape, naming the member whose value could not be read.
fn unreadable_member_message(member: &str) -> String {
    format!("{member} is not of the type the member takes")
}

/// The document the endpoint reports a task's protection with.
fn protection_document(reported: &ProtectedTask) -> ::serde_json::Value {
    let mut protection = ::serde_json::Map::new();
    protection.insert(
        TASK_ARN_MEMBER.to_string(),
        reported.task_arn.clone().unwrap_or_default().into(),
    );
    protection.insert(
        PROTECTION_ENABLED_REPORTED.to_string(),
        reported.protection_enabled.into(),
    );
    // "The epoch time when protection for the task will expire" — reported in the form every
    // document this emulator serves inside a task carries an instant in, and LEFT OUT for a task
    // that holds no protection, which has no expiry at all.
    if let Some(expiry) = reported
        .expiration_date
        .and_then(super::task_events::date_time_text)
    {
        protection.insert(EXPIRATION_DATE_MEMBER.to_string(), expiry.into());
    }
    ::serde_json::json!({ PROTECTION_MEMBER: ::serde_json::Value::Object(protection) })
}

/// The document it reports a FAILURE about the task with: the task the call could not act on
/// and the reason, as the API reports the same failure in `failures`.
fn failure_document(task_arn: &str, reason: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        FAILURE_MEMBER: {
            FAILURE_ARN_MEMBER: task_arn,
            FAILURE_REASON_MEMBER: reason,
            FAILURE_DETAIL_MEMBER: ::serde_json::Value::Null,
        }
    })
}

/// The document it REFUSES a request with: the code the API refuses the same values under and
/// the sentence it states them in.
fn error_document(message: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        ERROR_MEMBER: {
            ERROR_CODE_MEMBER: INVALID_PARAMETER_CODE,
            ERROR_MESSAGE_MEMBER: message,
        }
    })
}

/// One answer of this endpoint: a document and the status it is served with.
fn answered(status: u16, document: &::serde_json::Value) -> AddressAnswer {
    AddressAnswer {
        status,
        content_type: Some(DOCUMENT_MEDIA_TYPE.to_string()),
        body: document.to_string().into_bytes(),
    }
}

/// The task scale-in protection endpoint of ONE container: the agent API a program inside that
/// container reads and sets its own task's protection through.
///
/// Holds the store rather than a copy of the protection: what it reports is the expiry the task
/// record holds at the instant the program asks, and what a `PUT` of it sets is that same
/// expiry — so a client reading `GetTaskProtection` afterwards reads what the program set.
#[derive(Clone)]
pub struct TaskProtectionEndpoint {
    /// The store the protection is read from and written to.
    state: ::engine::ServiceState<ComAmazonawsEcsAmazonec2containerservicev20141113State>,
    /// The container whose endpoint this is, which is what the address carries.
    container_arn: String,
}

/// Written by hand rather than derived, as the endpoints beside it are: the store carries no
/// `Debug` worth a log line, and what is diagnosable here is which container's endpoint this is.
impl ::std::fmt::Debug for TaskProtectionEndpoint {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("TaskProtectionEndpoint")
            .field("container_arn", &self.container_arn)
            .finish()
    }
}

impl TaskProtectionEndpoint {
    /// The endpoint of the container `container_arn` names, answering out of `state`.
    #[must_use]
    pub fn new(
        state: ::engine::ServiceState<ComAmazonawsEcsAmazonec2containerservicev20141113State>,
        container_arn: String,
    ) -> Self {
        Self {
            state,
            container_arn,
        }
    }

    /// What this endpoint answers for one request of a program inside the container — `None` for
    /// every path that is not its own, so the endpoints beside it answer that request instead
    /// ([`super::container_credentials_endpoint`], [`super::task_metadata_endpoint`]).
    ///
    /// A `GET` REPORTS and writes nothing of its own; a `PUT` SETS the protection, which is what
    /// that request is for ("If you prefer to set task protection from within the container, we
    /// recommend using the Task scale-in protection endpoint"). Both advance the store's clock
    /// first, so a protection the clock has already run past is gone before either answers —
    /// the lapse the doc describes was owed at that instant whether or not anybody asked.
    #[must_use]
    pub fn answer(&self, method: &str, path: &str, body: Option<&str>) -> Option<AddressAnswer> {
        if method != GET_METHOD && method != PUT_METHOD {
            return None;
        }
        let now = ::std::time::SystemTime::now();
        let mut guard = self.state.lock();
        let (task_arn, protectable) = {
            let (task, container) = guard.container_of(&self.container_arn)?;
            if !protection_asked_for(path, &container_metadata_id(container)) {
                return None;
            }
            (task.task_arn.clone(), task.is_protectable())
        };
        guard.advance_clock(now);
        // "Invoking this operation for a standalone task will result in an TASK_NOT_VALID
        // failure" — the one condition about the TASK itself, answered before the request's own
        // values are read, because no value of the request would make such a task protectable.
        if !protectable {
            return Some(answered(
                BAD_REQUEST_STATUS,
                &failure_document(&task_arn, super::FAILURE_TASK_NOT_VALID),
            ));
        }
        if method == PUT_METHOD {
            let requested = match requested_protection(body) {
                Ok(requested) => requested,
                Err(message) => {
                    return Some(answered(BAD_REQUEST_STATUS, &error_document(&message)))
                }
            };
            // The SAME bounds the API holds the same member to, so a period this endpoint
            // accepts is one `UpdateTaskProtection` accepts and both refuse the rest in one
            // sentence ([`super::integer_bound_message`]).
            if let Some(message) = requested.minutes.and_then(|minutes| {
                super::integer_bound_message(
                    TASK_PROTECTION_MINUTES_MEMBER,
                    minutes,
                    MIN_TASK_PROTECTION_MINUTES,
                    MAX_TASK_PROTECTION_MINUTES,
                )
            }) {
                // A refused call leaves the protection the task already holds exactly where it
                // was: nothing is written before the request is read whole.
                return Some(answered(BAD_REQUEST_STATUS, &error_document(&message)));
            }
            let expires_at = requested.enabled.then(|| {
                super::minutes_from(
                    now,
                    requested
                        .minutes
                        .unwrap_or(DEFAULT_TASK_PROTECTION_MINUTES),
                )
            });
            let task = guard.tasks.get_mut(&task_arn)?;
            task.protection_expires_at = expires_at;
        }
        let reported = guard.tasks.get(&task_arn)?.protection_view();
        Some(answered(OK_STATUS, &protection_document(&reported)))
    }
}

impl ServesHttp for TaskProtectionEndpoint {
    /// What it answers a request carrying NO body: a `GET` reports the protection, and a `PUT`
    /// that carries nothing asks for the default the member documents
    /// ([`Self::answer`] is where both are decided, and where a request carrying a body is
    /// answered).
    fn serve(&self, method: &str, path: &str) -> Option<AddressAnswer> {
        self.answer(method, path, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the endpoint answers the one protection path of its OWN container, under the
    /// address that container's environment carries.
    #[test]
    fn the_endpoint_answers_the_protection_path_of_its_own_container() {
        let id = "a1b2c3d4";
        // (case, the path asked for, whether it is this container's protection state)
        let rows: &[(&str, &str, bool)] = &[
            (
                "the path the container's own program spells",
                "/api/a1b2c3d4/task-protection/v1/state",
                true,
            ),
            (
                "the same path with a trailing separator",
                "/api/a1b2c3d4/task-protection/v1/state/",
                true,
            ),
            (
                "another container's protection state",
                "/api/9f8e7d6c/task-protection/v1/state",
                false,
            ),
            ("the agent API itself", "/api/a1b2c3d4", false),
            (
                "another version of the endpoint",
                "/api/a1b2c3d4/task-protection/v2/state",
                false,
            ),
            ("the task metadata endpoint's own path", "/v4/a1b2c3d4", false),
            ("the root of the address", "/", false),
        ];
        for (case, path, expected) in rows {
            let answered = protection_asked_for(path, id);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected}, got {answered}"
            );
        }
    }

    /// One row of the table below: the case, the body a `PUT` carries, and what that body asks
    /// for — the flag and the period, or the sentence it is refused with.
    type RequestRow = (&'static str, Option<&'static str>, Result<(bool, Option<i32>), String>);

    /// RULE: a `PUT` states whether the task is protected and for how long; a member it names
    /// nothing for takes the default its own documentation gives it, and a member whose value
    /// is of another type is refused naming that member.
    ///
    /// The rows span what the rule generalises over: both values of the flag, a period named
    /// and not named, each member left out, the spelling the agent's own reading is
    /// insensitive to, and a value of the wrong type in each member.
    #[test]
    fn a_put_states_the_protection_it_asks_for() {
        // (case, the body, what it asks for)
        let rows: &[RequestRow] = &[
            (
                "protection on for a stated period",
                Some(r#"{"ProtectionEnabled":true,"ExpiresInMinutes":2880}"#),
                Ok((true, Some(2880))),
            ),
            (
                "protection on for the documented default",
                Some(r#"{"ProtectionEnabled":true}"#),
                Ok((true, None)),
            ),
            (
                "protection off",
                Some(r#"{"ProtectionEnabled":false}"#),
                Ok((false, None)),
            ),
            (
                "the members spelled as the API spells them",
                Some(r#"{"protectionEnabled":true,"expiresInMinutes":1}"#),
                Ok((true, Some(1))),
            ),
            ("a body naming neither member", Some("{}"), Ok((false, None))),
            ("no body at all", None, Ok((false, None))),
            (
                "a period stated as text",
                Some(r#"{"ProtectionEnabled":true,"ExpiresInMinutes":"2880"}"#),
                Err(unreadable_member_message(EXPIRES_IN_MINUTES_MEMBER)),
            ),
            (
                "a flag stated as text",
                Some(r#"{"ProtectionEnabled":"true"}"#),
                Err(unreadable_member_message(PROTECTION_ENABLED_MEMBER)),
            ),
            (
                "a body that is no object at all",
                Some("not a document"),
                Err(unreadable_member_message(PROTECTION_ENABLED_MEMBER)),
            ),
            (
                "a period past what the endpoint can hold",
                Some(r#"{"ProtectionEnabled":true,"ExpiresInMinutes":99999999999}"#),
                Err(unreadable_member_message(EXPIRES_IN_MINUTES_MEMBER)),
            ),
        ];
        for (case, body, expected) in rows {
            let asked = requested_protection(*body);
            let stated = asked
                .clone()
                .map(|asked| (asked.enabled, asked.minutes));
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the documents name the task, the protection it holds and the expiry it holds one
    /// for — and a task holding no protection reports no expiry at all.
    #[test]
    fn the_documents_report_the_protection_the_task_holds() {
        let task_arn = "arn:aws:ecs:us-west-2:000000000000:task/protection/0a1b2c3d";
        let protected = protection_document(&ProtectedTask {
            task_arn: Some(task_arn.to_string()),
            protection_enabled: true,
            expiration_date: Some(DateTime::from_secs(1_700_000_000)),
        });
        assert_eq!(
            protected[PROTECTION_MEMBER][TASK_ARN_MEMBER].as_str(),
            Some(task_arn),
            "expected the task's own ARN in {protected}"
        );
        assert_eq!(
            protected[PROTECTION_MEMBER][PROTECTION_ENABLED_REPORTED].as_bool(),
            Some(true),
            "expected the protection reported on in {protected}"
        );
        assert_eq!(
            protected[PROTECTION_MEMBER][EXPIRATION_DATE_MEMBER].as_str(),
            super::super::task_events::date_time_text(DateTime::from_secs(1_700_000_000))
                .as_deref(),
            "expected the expiry the task holds in {protected}"
        );
        let unprotected = protection_document(&ProtectedTask {
            task_arn: Some(task_arn.to_string()),
            protection_enabled: false,
            expiration_date: None,
        });
        assert!(
            unprotected[PROTECTION_MEMBER]
                .get(EXPIRATION_DATE_MEMBER)
                .is_none(),
            "expected no expiry for an unprotected task, got {unprotected}"
        );
        let failed = failure_document(task_arn, super::super::FAILURE_TASK_NOT_VALID);
        assert_eq!(
            failed[FAILURE_MEMBER][FAILURE_REASON_MEMBER].as_str(),
            Some(super::super::FAILURE_TASK_NOT_VALID),
            "expected the failure a standalone task earns in {failed}"
        );
        let refused = error_document("expiresInMinutes must be at most 2880");
        assert_eq!(
            refused[ERROR_MEMBER][ERROR_CODE_MEMBER].as_str(),
            Some(INVALID_PARAMETER_CODE),
            "expected the code the API refuses the same values under in {refused}"
        );
        assert_eq!(
            refused[ERROR_MEMBER][ERROR_MESSAGE_MEMBER].as_str(),
            Some("expiresInMinutes must be at most 2880"),
            "expected the sentence the refusal states in {refused}"
        );
    }
}
