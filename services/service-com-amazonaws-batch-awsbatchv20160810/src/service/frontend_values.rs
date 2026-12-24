// SPDX-License-Identifier: CC0-1.0

//! How this service's frontend READS six values of a request body, before the model's
//! constraint walk sees them.
//!
//! Every rule is recorded behaviour of AWS Batch that is WIDER than a constraint the model
//! declares, so a request AWS accepts is refused unless the value is read the way Batch reads
//! it. None of them invents a value: each only resolves what the caller sent to the spelling
//! the modelled member holds, or drops a member that states nothing.
//!
//! * **An empty tag map is no tags.** `TagrisTagsMap` is `@length(min: 1, max: 50)` and the
//!   tag map arrives on Batch's own control-plane operations as an OPTIONAL member
//!   (`smithy_query(query="operation", operation="CreateComputeEnvironment")` — `tags` is not
//!   `@required` on any of them but the tagging endpoint's own write). A caller that supplies
//!   no tags — which is what an SDK wrapper or a template interpolating an empty variable
//!   sends — carries the member as an empty map, and the create is ACCEPTED: the resource is
//!   created with no tags and both tag surfaces report an empty map for it. The member's own
//!   minimum governs the entries of a map that is there to carry entries, so an empty one is
//!   read as the absent optional member it amounts to. The tagging endpoint's own write is
//!   left exactly as sent: `TagResource$tags` is `@required`, so an empty map there is a
//!   caller that named no tag to apply and is refused by that layer.
//! * **A listing's job status is read in any case.** `ListJobs$jobStatus` selects jobs by
//!   status, and the same status in either case selects the same jobs: a listing for the
//!   lower-case spelling of a `JobStatus` answers the page the declared spelling answers. So a
//!   status that matches a value the member's enum declares apart from its case is read as
//!   that declared value, and only a status that is no value of the enum in any case is
//!   refused — in that member's own words ([`crate::state::enum_value_detail`]).
//! * **A device's cgroup permission is read in any case.** `Device$permissions` targets
//!   `DeviceCgroupPermissions` of `DeviceCgroupPermission` [READ, WRITE, MKNOD], and the
//!   member's own doc words the set in LOWER case ("read, write, and mknod"): a job definition
//!   whose devices spell their permissions that way registers. So a permission that matches a
//!   declared value apart from its case is read as that declared value, wherever a device
//!   arrives in the request, and only a permission that is no declared value in any case is
//!   refused — naming the device that carried it, as that member's own sentence does. What the
//!   REGISTRATION stores is the spelling the caller sent, which is what AWS keeps
//!   ([`keep_sent_device_permissions`]).
//! * **A retry condition's action is read in any case.** `EvaluateOnExit$action` — the job
//!   plane's spelling of the structure `ServiceJobEvaluateOnExit` repeats — documents that
//!   "the values aren't case sensitive", and a submit whose conditions name their action in
//!   another case is ACCEPTED. So an action that matches a value the member's enum declares
//!   apart from its case is read as that declared value, wherever a retry strategy arrives in
//!   the request, and only an action that is no declared value in any case is refused — in
//!   that member's own words.
//! * **An idempotency token is read whatever its length.** Every `clientToken` this service
//!   takes targets `ClientRequestToken`, which carries `@length(min: 1, max: 64)`, and the
//!   token is the CALLER's own idempotency key: a request carrying a longer one is ACCEPTED on
//!   each operation that takes the token, and what that request minted or applied is keyed by
//!   the token as sent. So a token past the modelled maximum is taken out of the document the
//!   walk sees and read back from the request as sent ([`sent_client_token`]), rather than the
//!   call being refused for the length of a value this service holds to none.
//! * **A zero job execution timeout states no timeout.**
//!   `UpdatePolicy$jobExecutionTimeoutMinutes` is `@range(min: 1, max: 7200)`, so no policy can
//!   hold a job execution to zero minutes: zero is what a caller sends for a timeout it is not
//!   setting, and such an update is accepted — the policy is stored holding the timeout the
//!   member's own doc defaults it to, which is what a later read of the environment reports.
//!   A value that really is outside the range is left as sent and refused in that member's own
//!   sentence ([`crate::state::job_execution_timeout_range_message`]).
//!
//! # Why a seam and not a line in each handler
//!
//! Each value is refused BEFORE any handler runs: the framework's centralized walk checks
//! the constraints the model declares as it builds the input, so a handler never sees the
//! empty map, the lower-case status or the zero timeout at all. The only place the decision is
//! still open is the request, so the rules live in a rewrite of the body the dispatched
//! request carries ([`crate::service::request_id_header`] applies it), and deserialization,
//! constraint validation, the handler and every response stay the framework's and this
//! service's own. The caller's own request is what was authenticated — authentication happens
//! before any operation is named — and the
//! [`OperationContext`](smithy_server_runtime::OperationContext) still carries the parts the
//! client sent.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::serde_json::{Map, Value};
use ::std::collections::HashMap;

use crate::ops::types::{ContainerProperties, EcsProperties, LinuxParameters, NodeProperties};

use super::{TAGGING_ENDPOINT_OPERATIONS, TAGS_MEMBER};

/// The member a listing's job-status selector arrives on (`ListJobs$jobStatus`,
/// `ListServiceJobs$jobStatus`).
const JOB_STATUS_MEMBER: &str = "jobStatus";

/// The operation whose request carries an infrastructure update policy
/// (`UpdateComputeEnvironment$updatePolicy`), which is the one request the zero-timeout rule
/// is about.
const UPDATE_POLICY_OPERATION: &str = "UpdateComputeEnvironment";

/// The member an `UpdateComputeEnvironment` carries its infrastructure update policy on.
const UPDATE_POLICY_MEMBER: &str = "updatePolicy";

/// The member of that policy that bounds the job execution
/// (`UpdatePolicy$jobExecutionTimeoutMinutes`).
const JOB_EXECUTION_TIMEOUT_MEMBER: &str = "jobExecutionTimeoutMinutes";

/// The member a container's devices arrive on, wherever a container shape is carried
/// (`LinuxParameters$devices`).
const DEVICES_MEMBER: &str = "devices";

/// The member a device's cgroup permissions arrive on (`Device$permissions`).
const PERMISSIONS_MEMBER: &str = "permissions";

/// The member that names the device a permission belongs to (`Device$hostPath`,
/// `@required`).
const HOST_PATH_MEMBER: &str = "hostPath";

/// The member a retry strategy carries its conditions on (`RetryStrategy$evaluateOnExit`,
/// `ServiceJobRetryStrategy$evaluateOnExit`).
const EVALUATE_ON_EXIT_MEMBER: &str = "evaluateOnExit";

/// The member a retry condition's action arrives on (`EvaluateOnExit$action`,
/// `ServiceJobEvaluateOnExit$action`).
const ACTION_MEMBER: &str = "action";

/// The operation whose request carries a service job's retry strategy and idempotency token
/// (`SubmitServiceJob`).
const SERVICE_JOB_SUBMIT_OPERATION: &str = "SubmitServiceJob";

/// The operation whose request carries a consumable resource's idempotency token
/// (`UpdateConsumableResource`).
const CONSUMABLE_RESOURCE_UPDATE_OPERATION: &str = "UpdateConsumableResource";

/// The operations whose request carries an idempotency token — every operation of this model
/// with a `clientToken` member (`smithy_query(query="operation",
/// operation="SubmitServiceJob,UpdateConsumableResource")`: each targets `ClientRequestToken`
/// and is `@idempotencyToken`).
const CLIENT_TOKEN_OPERATIONS: [&str; 2] = [
    SERVICE_JOB_SUBMIT_OPERATION,
    CONSUMABLE_RESOURCE_UPDATE_OPERATION,
];

/// The member an idempotency token arrives on.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";

/// The longest token the model's `ClientRequestToken` declares
/// (`smithy_query(query="shape", shape="ClientRequestToken")`: `@length(min: 1, max: 64)`),
/// which is the bound this service is recorded NOT holding a caller's idempotency token to.
const MAX_CLIENT_REQUEST_TOKEN_LEN: usize = 64;

/// The header a request states the length of its body in, which a rewritten body changes.
const CONTENT_LENGTH_HEADER: &str = "content-length";

/// `req` as this service's frontend reads it, or `None` when it is already read exactly as
/// sent — which is every request but the ones this module's rules apply to.
///
/// `operation` is the name this service's routing table resolved for the request, which is
/// what says whether the tag map arrived on the tagging endpoint and which value set a status
/// selector is read against.
pub(super) fn as_read(operation: &str, req: &RtRequest) -> Option<RtRequest> {
    let bytes = req.body().bytes()?;
    if !carries_a_read_member(bytes) {
        return None;
    }
    let Ok(Value::Object(mut body)) = ::serde_json::from_slice::<Value>(bytes) else {
        return None;
    };
    // Each rule reports whether it changed the document; all of them run, so a request
    // carrying more than one such value is read correctly in one pass.
    let dropped = drop_empty_tag_map(operation, &mut body);
    let folded = fold_job_status(operation, &mut body);
    let unstated = drop_zero_job_execution_timeout(operation, &mut body);
    let permissions = fold_device_permissions(&mut body);
    let actions = fold_retry_actions(operation, &mut body);
    let unbounded = hold_long_client_token(operation, &mut body);
    if !dropped && !folded && !unstated && !permissions && !actions && !unbounded {
        return None;
    }
    rebuilt(req, &Value::Object(body))
}

/// Whether `body` names any of the members these rules read, which is what decides whether it
/// is worth parsing at all.
///
/// A scan for the member NAMES, not for the values: the framework parses every body once
/// already, so a request naming none of them must not pay for a second parse. A name that
/// appears somewhere else in the document (inside a tag key, say) only means the body is
/// parsed and then handed on untouched, which is what every rule below answers for it anyway.
fn carries_a_read_member(body: &[u8]) -> bool {
    [
        TAGS_MEMBER,
        JOB_STATUS_MEMBER,
        JOB_EXECUTION_TIMEOUT_MEMBER,
        DEVICES_MEMBER,
        EVALUATE_ON_EXIT_MEMBER,
        CLIENT_TOKEN_MEMBER,
    ]
    .iter()
    .any(|member| {
        body.windows(member.len())
            .any(|window| window == member.as_bytes())
    })
}

/// Drop a `tags` member that arrived as an EMPTY map on an operation of Batch's own control
/// plane, reporting whether it was there.
///
/// The tagging endpoint's operations are left alone: `TagResource$tags` is the one `tags`
/// member this model declares `@required`, so an empty map is a different request there.
fn drop_empty_tag_map(operation: &str, body: &mut Map<String, Value>) -> bool {
    if TAGGING_ENDPOINT_OPERATIONS.contains(&operation) {
        return false;
    }
    let empty = body
        .get(TAGS_MEMBER)
        .and_then(Value::as_object)
        .is_some_and(Map::is_empty);
    if empty {
        body.remove(TAGS_MEMBER);
    }
    empty
}

/// Re-case a `jobStatus` that names a declared status in another case to the spelling that
/// status is declared with, reporting whether the document changed.
///
/// A value that matches no declared status in any case is left exactly as sent, so the walk
/// still refuses it and the refusal still echoes what the caller wrote.
fn fold_job_status(operation: &str, body: &mut Map<String, Value>) -> bool {
    let Some(declared) = status_selector(operation) else {
        return false;
    };
    let Some(status) = body.get_mut(JOB_STATUS_MEMBER) else {
        return false;
    };
    fold_declared(status, declared)
}

/// A `jobExecutionTimeoutMinutes` that states ZERO is read as an update policy that states no
/// timeout, reporting whether it was there.
///
/// Zero is not a timeout: the member's published range starts at 1, so no policy can hold a
/// job execution to zero minutes. It is what a caller sends for a timeout it is not setting —
/// the value an integer carries when it is left unset — and such an update is ACCEPTED, with
/// the policy taking the timeout its own doc defaults it to
/// ([`crate::state::job_execution_timeout_in_force`]). The member is therefore removed here,
/// so the request says what it means before the walk holds the value to a range a stated
/// timeout is what carries.
fn drop_zero_job_execution_timeout(operation: &str, body: &mut Map<String, Value>) -> bool {
    if operation != UPDATE_POLICY_OPERATION {
        return false;
    }
    let Some(policy) = body
        .get_mut(UPDATE_POLICY_MEMBER)
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    let zero = policy
        .get(JOB_EXECUTION_TIMEOUT_MEMBER)
        .and_then(Value::as_i64)
        == Some(0);
    if zero {
        policy.remove(JOB_EXECUTION_TIMEOUT_MEMBER);
    }
    zero
}

/// Re-case every device cgroup permission the body carries that names a declared
/// `DeviceCgroupPermission` in another case, reporting whether the document changed.
///
/// A device arrives wherever a container shape does — a job definition's container
/// properties, each node range's container, the containers of an ECS task — so the search is
/// for the `devices` member itself, at any depth, rather than for one path per operation. A
/// permission that matches no declared value in any case is left exactly as sent, so the walk
/// still refuses it and the refusal still names the value and its device.
fn fold_device_permissions(body: &mut Map<String, Value>) -> bool {
    fold_lists(body, DEVICES_MEMBER, &fold_devices)
}

/// Re-case every retry-condition action the body carries that names a declared action in
/// another case, reporting whether the document changed.
///
/// The set is the model's own, through the generated value constant of the enum the
/// operation's own member targets ([`retry_actions`]), and an action that matches no declared
/// value in any case is left exactly as sent for the walk to refuse.
fn fold_retry_actions(operation: &str, body: &mut Map<String, Value>) -> bool {
    let Some(declared) = retry_actions(operation) else {
        return false;
    };
    fold_lists(body, EVALUATE_ON_EXIT_MEMBER, &|conditions| {
        fold_retry_conditions(conditions, declared)
    })
}

/// The value set the retry-condition actions of `operation` are read against, and `None` for
/// an operation that carries no retry strategy.
///
/// Each set is the model's own, through the generated value constant of the enum that
/// operation's member targets (`RetryStrategy$evaluateOnExit` -> `EvaluateOnExit$action` ->
/// `RetryAction`, `ServiceJobRetryStrategy$evaluateOnExit` -> `ServiceJobEvaluateOnExit$action`
/// -> `ServiceJobRetryAction`), so nothing here restates the model.
fn retry_actions(operation: &str) -> Option<&'static [&'static str]> {
    match operation {
        "SubmitJob" | "RegisterJobDefinition" => Some(crate::ops::types::RETRY_ACTION_VALUES),
        SERVICE_JOB_SUBMIT_OPERATION => Some(crate::ops::types::SERVICE_JOB_RETRY_ACTION_VALUES),
        _ => None,
    }
}

/// Re-case the `action` of each condition in one `evaluateOnExit` list, reporting whether any
/// of them changed.
fn fold_retry_conditions(conditions: &mut Value, declared: &[&str]) -> bool {
    let Some(entries) = conditions.as_array_mut() else {
        return false;
    };
    let mut folded = false;
    for condition in entries.iter_mut() {
        let Some(action) = condition
            .as_object_mut()
            .and_then(|condition| condition.get_mut(ACTION_MEMBER))
        else {
            continue;
        };
        folded |= fold_declared(action, declared);
    }
    folded
}

/// Apply `fold` to every member named `list` in `body`, at any depth, reporting whether the
/// document changed.
///
/// A container shape arrives on several members of several operations — a job definition's
/// own container, each node range's container, each container of an ECS task — so a rule about
/// a list such a shape nests is stated as the member's NAME rather than as one path per
/// operation.
///
/// The descent is as deep as the document, which the parse that produced it already bounds: a
/// body nested past `serde_json`'s own nesting limit is not a document this module ever sees.
fn fold_lists(body: &mut Map<String, Value>, list: &str, fold: &dyn Fn(&mut Value) -> bool) -> bool {
    let mut folded = false;
    for (member, value) in body.iter_mut() {
        if member == list {
            folded |= fold(value);
        }
        folded |= fold_nested_lists(value, list, fold);
    }
    folded
}

/// [`fold_lists`] over a value of any shape: the members of a structure or map, and the
/// elements of a list.
fn fold_nested_lists(value: &mut Value, list: &str, fold: &dyn Fn(&mut Value) -> bool) -> bool {
    match value {
        Value::Object(members) => fold_lists(members, list, fold),
        Value::Array(elements) => {
            let mut folded = false;
            for element in elements {
                folded |= fold_nested_lists(element, list, fold);
            }
            folded
        }
        _ => false,
    }
}

/// Re-case one string value to the spelling `declared` gives it, reporting whether it
/// changed.
///
/// A value that matches no declared one in any case is left exactly as sent, so the walk still
/// refuses it and the refusal still echoes what the caller wrote.
fn fold_declared(value: &mut Value, declared: &[&str]) -> bool {
    let Some(stated) = value.as_str() else {
        return false;
    };
    let Some(resolved) = declared
        .iter()
        .find(|declared| declared.eq_ignore_ascii_case(stated))
    else {
        return false;
    };
    if *resolved == stated {
        return false;
    }
    *value = Value::String((*resolved).to_string());
    true
}

/// Re-case the permissions of every device in one `devices` list, reporting whether any of
/// them changed.
fn fold_devices(devices: &mut Value) -> bool {
    let Some(entries) = devices.as_array_mut() else {
        return false;
    };
    let mut folded = false;
    for device in entries.iter_mut() {
        let Some(permissions) = device
            .as_object_mut()
            .and_then(|device| device.get_mut(PERMISSIONS_MEMBER))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        for permission in permissions.iter_mut() {
            // The set is the model's own, through the generated value constant of the enum
            // the member targets (`Device$permissions` -> `DeviceCgroupPermission`), so
            // nothing here restates the model.
            folded |= fold_declared(
                permission,
                crate::ops::types::DEVICE_CGROUP_PERMISSION_VALUES,
            );
        }
    }
    folded
}

/// The value set the job-status selector of `operation` is read against, and `None` for an
/// operation that has no such selector.
///
/// Each set is the model's own, through the generated value constant of the enum that
/// operation's member targets (`ListJobs$jobStatus` -> `JobStatus`,
/// `ListServiceJobs$jobStatus` -> `ServiceJobStatus`), so nothing here restates the model.
fn status_selector(operation: &str) -> Option<&'static [&'static str]> {
    match operation {
        "ListJobs" => Some(crate::ops::types::JOB_STATUS_VALUES),
        "ListServiceJobs" => Some(crate::ops::types::SERVICE_JOB_STATUS_VALUES),
        _ => None,
    }
}

/// Take a request's `clientToken` out of the document the constraint walk sees when it is
/// longer than the modelled maximum, reporting whether it was there.
///
/// The token is the caller's own idempotency key and this service holds it to no length, so a
/// request carrying a longer one is accepted on every operation that takes the token
/// ([`CLIENT_TOKEN_OPERATIONS`]); the member is removed here and the handler reads the token
/// back from the request as sent ([`sent_client_token`]), which is the token what the request
/// minted or applied is keyed by. A token WITHIN the bound is dispatched exactly as sent, so
/// the walk still reads it and every other rule about it stands.
fn hold_long_client_token(operation: &str, body: &mut Map<String, Value>) -> bool {
    if !CLIENT_TOKEN_OPERATIONS.contains(&operation) {
        return false;
    }
    let long = body
        .get(CLIENT_TOKEN_MEMBER)
        .and_then(Value::as_str)
        .is_some_and(|token| token.len() > MAX_CLIENT_REQUEST_TOKEN_LEN);
    if long {
        body.remove(CLIENT_TOKEN_MEMBER);
    }
    long
}

/// The `clientToken` the request being served was SENT with, and `None` for a request that
/// carried none or was dispatched exactly as it arrived.
///
/// Read by the handler whose request may carry a token past the modelled maximum
/// ([`hold_long_client_token`]), so the job it mints is keyed by the token the caller chose
/// rather than by no token at all.
pub(crate) fn sent_client_token() -> Option<String> {
    let sent = super::served_request::with_served_request(|served| served.as_sent.clone())
        .flatten()?;
    let document: Value = ::serde_json::from_slice(&sent).ok()?;
    Some(document.get(CLIENT_TOKEN_MEMBER)?.as_str()?.to_string())
}

/// Put back the SPELLING each device permission was sent with, on the container properties a
/// registration is about to store.
///
/// The fold above resolves a permission to the spelling the modelled member declares so the
/// constraint walk admits the request; AWS KEEPS the one the caller sent, and a read of the
/// registered revision reports it. So the properties stored are corrected here, from the
/// request as sent ([`super::served_request::ServedRequest::as_sent`]), before anything is
/// written — a device whose permissions the frontend did not fold is left exactly as it is.
///
/// Every container-properties object a registration can carry is walked, because a device
/// arrives on each of them: the definition's own container, the container of each node range,
/// and each container of each ECS task — the same objects every other write-time
/// normalisation of a revision walks (`crate::state::normalize_environments`).
pub(crate) fn keep_sent_device_permissions(
    container_properties: Option<&mut ContainerProperties>,
    node_properties: Option<&mut NodeProperties>,
    ecs_properties: Option<&mut EcsProperties>,
) {
    let Some(sent) = super::served_request::with_served_request(|served| served.as_sent.clone())
        .flatten()
    else {
        return;
    };
    let as_sent = sent_device_permissions(&sent);
    if as_sent.is_empty() {
        return;
    }
    for parameters in carried_linux_parameters(container_properties, node_properties, ecs_properties)
    {
        for device in parameters.devices.iter_mut().flatten() {
            let Some(held) = device.permissions.as_ref() else {
                continue;
            };
            let Some(spelled) = as_sent.get(&device.host_path) else {
                continue;
            };
            // Only the CASE may differ: the same permissions in the same order, which is
            // what the fold leaves behind. Anything else is a device this rule is not
            // about.
            if spelled.len() == held.len()
                && spelled
                    .iter()
                    .zip(held)
                    .all(|(sent, held)| sent.eq_ignore_ascii_case(held))
            {
                device.permissions = Some(spelled.clone());
            }
        }
    }
}

/// Every `LinuxParameters` object a registration carries, which is where its devices are.
fn carried_linux_parameters<'p>(
    container_properties: Option<&'p mut ContainerProperties>,
    node_properties: Option<&'p mut NodeProperties>,
    ecs_properties: Option<&'p mut EcsProperties>,
) -> Vec<&'p mut LinuxParameters> {
    let mut carried: Vec<&mut LinuxParameters> = Vec::new();
    carried.extend(container_properties.and_then(|container| container.linux_parameters.as_mut()));
    if let Some(node) = node_properties {
        for range in &mut node.node_range_properties {
            carried.extend(
                range
                    .container
                    .as_mut()
                    .and_then(|container| container.linux_parameters.as_mut()),
            );
            if let Some(ecs) = range.ecs_properties.as_mut() {
                carried.extend(task_linux_parameters(ecs));
            }
        }
    }
    if let Some(ecs) = ecs_properties {
        carried.extend(task_linux_parameters(ecs));
    }
    carried
}

/// The `LinuxParameters` of every container of every task of one `ecsProperties`.
fn task_linux_parameters(ecs: &mut EcsProperties) -> Vec<&mut LinuxParameters> {
    ecs.task_properties
        .iter_mut()
        .flat_map(|task| task.containers.iter_mut())
        .filter_map(|container| container.linux_parameters.as_mut())
        .collect()
}

/// The permissions each device of the request as SENT carried, keyed by the `hostPath` that
/// names the device (`Device$hostPath`, `@required`).
///
/// Read in the same search the fold takes — every `devices` member, at any depth — so the two
/// halves of the rule cannot disagree about which devices it is about. Two devices of one
/// request name one host device twice, which AWS Batch has no reading for, so the first is
/// the one kept. The search is bounded the same way the fold's is ([`fold_lists`]).
fn sent_device_permissions(body: &[u8]) -> HashMap<String, Vec<String>> {
    let mut sent = HashMap::new();
    if let Ok(document) = ::serde_json::from_slice::<Value>(body) {
        collect_sent_device_permissions(&document, &mut sent);
    }
    sent
}

/// [`sent_device_permissions`] over a value of any shape.
fn collect_sent_device_permissions(value: &Value, sent: &mut HashMap<String, Vec<String>>) {
    match value {
        Value::Object(members) => {
            for (member, nested) in members {
                if member == DEVICES_MEMBER {
                    collect_sent_devices(nested, sent);
                }
                collect_sent_device_permissions(nested, sent);
            }
        }
        Value::Array(elements) => {
            for element in elements {
                collect_sent_device_permissions(element, sent);
            }
        }
        _ => {}
    }
}

/// The permissions of each device in one `devices` list, as the request spelled them.
fn collect_sent_devices(devices: &Value, sent: &mut HashMap<String, Vec<String>>) {
    for device in devices.as_array().into_iter().flatten() {
        let Some(host_path) = device.get(HOST_PATH_MEMBER).and_then(Value::as_str) else {
            continue;
        };
        let Some(permissions) = device.get(PERMISSIONS_MEMBER).and_then(Value::as_array) else {
            continue;
        };
        let spelled: Vec<String> = permissions
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if spelled.len() == permissions.len() {
            sent.entry(host_path.to_string()).or_insert(spelled);
        }
    }
}

/// `req` carrying `body` instead of the document it arrived with: the same method, URI and
/// headers, with the stated length of the body corrected.
fn rebuilt(req: &RtRequest, body: &Value) -> Option<RtRequest> {
    let rendered = ::serde_json::to_vec(body).ok()?;
    let length = rendered.len().to_string();
    let mut out = RtRequest::new(SdkBody::from(rendered));
    out.set_uri(req.uri()).ok()?;
    out.set_method(req.method()).ok()?;
    for (name, value) in req.headers().iter() {
        // `append`, not `insert`: a repeated or multi-valued header must keep every value,
        // exactly as the router's own request rebuild does.
        out.headers_mut().append(name.to_string(), value.to_string());
    }
    // The rewritten body is a different number of bytes, so a request that declared its
    // length declares the new one. A decimal length is always a valid header value; a value
    // the HTTP layer refused would leave a length describing the body that is no longer
    // there, so the header is REMOVED in that case.
    if out.headers().get(CONTENT_LENGTH_HEADER).is_some()
        && out
            .headers_mut()
            .try_insert(CONTENT_LENGTH_HEADER, length)
            .is_err()
    {
        out.headers_mut().remove(CONTENT_LENGTH_HEADER);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The document `as_read` makes of `body` on `operation`, as a JSON value — and the
    /// document itself when the request is read exactly as sent.
    fn read(operation: &str, body: &Value) -> Value {
        let req = RtRequest::new(SdkBody::from(body.to_string()));
        match as_read(operation, &req) {
            Some(rewritten) => ::serde_json::from_slice(
                rewritten.body().bytes().expect("a buffered body"),
            )
            .expect("a JSON document"),
            None => body.clone(),
        }
    }

    /// RULE: an empty `tags` map on an operation of Batch's own plane is read as the absent
    /// optional member it amounts to, and the tagging endpoint's own write keeps the map it
    /// was sent.
    #[test]
    fn an_empty_optional_tag_map_is_read_as_no_tags() {
        // (case, operation, the body as sent, whether `tags` survives the read)
        let rows: Vec<(&str, &str, Value, bool)> = vec![
            (
                "a create carrying an empty map",
                "CreateComputeEnvironment",
                ::serde_json::json!({"computeEnvironmentName": "ce", "type": "MANAGED", "tags": {}}),
                false,
            ),
            (
                "a registration carrying an empty map",
                "RegisterJobDefinition",
                ::serde_json::json!({"jobDefinitionName": "jd", "type": "container", "tags": {}}),
                false,
            ),
            (
                "a submit carrying an empty map",
                "SubmitJob",
                ::serde_json::json!({"jobName": "j", "jobQueue": "q", "tags": {}}),
                false,
            ),
            (
                "a create carrying one tag",
                "CreateJobQueue",
                ::serde_json::json!({"jobQueueName": "q", "tags": {"team": "batch"}}),
                true,
            ),
            (
                "the tagging endpoint's write carrying an empty map",
                "TagResource",
                ::serde_json::json!({"tags": {}}),
                true,
            ),
        ];

        for (case, operation, body, survives) in rows {
            let read = read(operation, &body);
            assert_eq!(
                read.get(TAGS_MEMBER).is_some(),
                survives,
                "case {case:?}: expected the tag map to survive the read: {survives}, got {read}"
            );
            // Nothing but that member is touched.
            for (member, value) in body.as_object().expect("an object") {
                if member == TAGS_MEMBER {
                    continue;
                }
                assert_eq!(
                    read.get(member),
                    Some(value),
                    "case {case:?}: member {member} must be read as sent, got {read}"
                );
            }
        }
    }

    /// RULE: a listing's `jobStatus` is read in any case — every declared status of both
    /// listings, in several spellings — while a status that is no declared value in any case
    /// is left as sent for the walk to refuse.
    #[test]
    fn a_listings_job_status_is_read_in_any_case() {
        let spellings: [fn(&str) -> String; 3] = [
            str::to_lowercase,
            |status| status.to_lowercase().to_uppercase(),
            |status| {
                let mut letters = status.to_lowercase();
                letters.replace_range(..1, &status[..1].to_uppercase());
                letters
            },
        ];
        // Both listings, each against the value set its own member's enum declares.
        for (operation, declared) in [
            ("ListJobs", crate::ops::types::JOB_STATUS_VALUES),
            (
                "ListServiceJobs",
                crate::ops::types::SERVICE_JOB_STATUS_VALUES,
            ),
        ] {
            for status in declared {
                for spelling in spellings {
                    let sent = spelling(status);
                    let body = ::serde_json::json!({"jobQueue": "q", "jobStatus": &sent});
                    let read = read(operation, &body);
                    assert_eq!(
                        read.get(JOB_STATUS_MEMBER).and_then(Value::as_str),
                        Some(*status),
                        "case {operation} with {sent:?}: expected the declared spelling \
                         {status:?}, got {read}"
                    );
                }
            }
        }

        // A status that is no declared value, and a selector on an operation that has none:
        // read exactly as sent.
        for (case, operation, sent) in [
            ("a status outside the enum", "ListJobs", "COMPLETED"),
            ("its lower-case spelling", "ListJobs", "completed"),
            ("a declared status on another operation", "DescribeJobs", "RUNNING"),
        ] {
            let body = ::serde_json::json!({"jobStatus": sent});
            let read = read(operation, &body);
            assert_eq!(
                read.get(JOB_STATUS_MEMBER).and_then(Value::as_str),
                Some(sent),
                "case {case:?}: expected the value as sent, got {read}"
            );
        }
    }

    /// RULE: an update policy stating a ZERO job execution timeout is read as one stating no
    /// timeout, while every value that really is a timeout — inside the published range or
    /// outside it, at either end — is read exactly as sent.
    #[test]
    fn a_zero_job_execution_timeout_is_read_as_no_timeout() {
        // (case, the timeout the policy states, whether the member survives the read)
        let rows: Vec<(&str, i64, bool)> = vec![
            ("zero", 0, false),
            ("the published minimum", 1, true),
            ("the documented default", 30, true),
            ("the published maximum", 7200, true),
            ("one past the maximum", 7201, true),
            ("a negative timeout", -1, true),
        ];

        for (case, minutes, survives) in rows {
            let body = ::serde_json::json!({
                "computeEnvironment": "ce",
                "updatePolicy": {"jobExecutionTimeoutMinutes": minutes, "terminateJobsOnUpdate": true},
            });
            let read = read("UpdateComputeEnvironment", &body);
            let policy = &read[UPDATE_POLICY_MEMBER];
            assert_eq!(
                policy.get(JOB_EXECUTION_TIMEOUT_MEMBER).is_some(),
                survives,
                "case {case:?}: expected the timeout to survive the read: {survives}, got {read}"
            );
            assert_eq!(
                policy.get("terminateJobsOnUpdate"),
                Some(&::serde_json::json!(true)),
                "case {case:?}: the policy's other member must be read as sent, got {read}"
            );
        }
    }

    /// RULE: a device's cgroup permissions are read in any case, wherever in the request the
    /// container that exposes the device arrives, while a permission that is no declared
    /// value in any case is left as sent for the walk to refuse.
    #[test]
    fn a_device_permission_is_read_in_any_case() {
        let devices = ::serde_json::json!([
            {"hostPath": "/dev/null", "permissions": ["read", "MKNOD"]},
            {"hostPath": "/dev/fuse", "permissions": ["WrItE", "execute"]},
        ]);
        // Every place a container shape arrives on a registration.
        for (case, body) in [
            (
                "the definition's own container",
                ::serde_json::json!({
                    "containerProperties": {"linuxParameters": {"devices": devices.clone()}},
                }),
            ),
            (
                "a node range's container",
                ::serde_json::json!({
                    "nodeProperties": {"nodeRangeProperties": [
                        {"container": {"linuxParameters": {"devices": devices.clone()}}},
                    ]},
                }),
            ),
            (
                "a container of an ECS task",
                ::serde_json::json!({
                    "ecsProperties": {"taskProperties": [
                        {"containers": [{"linuxParameters": {"devices": devices.clone()}}]},
                    ]},
                }),
            ),
        ] {
            let read = read("RegisterJobDefinition", &body);
            let mut found = Vec::new();
            collect_read_permissions(&read, &mut found);
            assert_eq!(
                found,
                vec![
                    vec!["READ".to_string(), "MKNOD".to_string()],
                    vec!["WRITE".to_string(), "execute".to_string()],
                ],
                "case {case:?}: expected each declared permission in its declared spelling \
                 and the undeclared one as sent, got {read}"
            );
        }
    }

    /// Every device permission list `document` carries, in the order the walk finds them.
    fn collect_read_permissions(document: &Value, found: &mut Vec<Vec<String>>) {
        match document {
            Value::Object(members) => {
                for (member, value) in members {
                    if member == DEVICES_MEMBER {
                        for device in value.as_array().into_iter().flatten() {
                            found.push(
                                device[PERMISSIONS_MEMBER]
                                    .as_array()
                                    .cloned()
                                    .unwrap_or_default()
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_string)
                                    .collect(),
                            );
                        }
                    }
                    collect_read_permissions(value, found);
                }
            }
            Value::Array(elements) => {
                for element in elements {
                    collect_read_permissions(element, found);
                }
            }
            _ => {}
        }
    }

    /// RULE: a retry condition's action is read in any case, on each operation that carries a
    /// retry strategy, while an action that is no declared value in any case is left as sent.
    #[test]
    fn a_retry_conditions_action_is_read_in_any_case() {
        for (case, operation, sent, expected) in [
            ("a submit, lower case", "SubmitJob", "retry", "RETRY"),
            ("a submit, capitalised", "SubmitJob", "Exit", "EXIT"),
            (
                "a service job submit, lower case",
                "SubmitServiceJob",
                "exit",
                "EXIT",
            ),
            (
                "a registration, lower case",
                "RegisterJobDefinition",
                "retry",
                "RETRY",
            ),
            (
                "an action no enum declares",
                "SubmitJob",
                "ignore",
                "ignore",
            ),
            (
                "an operation with no retry strategy",
                "CreateJobQueue",
                "retry",
                "retry",
            ),
        ] {
            let body = ::serde_json::json!({
                "retryStrategy": {"attempts": 2, "evaluateOnExit": [{"action": sent}]},
            });
            let read = read(operation, &body);
            assert_eq!(
                read["retryStrategy"]["evaluateOnExit"][0][ACTION_MEMBER],
                ::serde_json::json!(expected),
                "case {case:?}: expected the action read as {expected:?}, got {read}"
            );
        }
    }

    /// RULE: an idempotency token is taken out of the document the constraint walk sees only
    /// when it is longer than the modelled maximum, on every operation that takes the token,
    /// and is then readable as sent.
    #[test]
    fn a_long_client_token_is_held_out_of_the_walk() {
        // (case, operation, the token's length, whether the member survives the read)
        for (case, operation, length, survives) in [
            ("a submit at the published maximum", SERVICE_JOB_SUBMIT_OPERATION, 64, true),
            ("a submit one past it", SERVICE_JOB_SUBMIT_OPERATION, 65, false),
            ("a submit far past it", SERVICE_JOB_SUBMIT_OPERATION, 512, false),
            (
                "a quantity update at the published maximum",
                CONSUMABLE_RESOURCE_UPDATE_OPERATION,
                64,
                true,
            ),
            (
                "a quantity update one past it",
                CONSUMABLE_RESOURCE_UPDATE_OPERATION,
                65,
                false,
            ),
            (
                "a quantity update far past it",
                CONSUMABLE_RESOURCE_UPDATE_OPERATION,
                512,
                false,
            ),
            (
                "an operation that takes no token",
                "CreateConsumableResource",
                65,
                true,
            ),
        ] {
            let sent = "t".repeat(length);
            let body = ::serde_json::json!({"jobName": "j", "clientToken": &sent});
            let read = read(operation, &body);
            assert_eq!(
                read.get(CLIENT_TOKEN_MEMBER).is_some(),
                survives,
                "case {case:?}: expected the token to survive the read: {survives}, got {read}"
            );
            assert_eq!(
                read.get("jobName"),
                Some(&::serde_json::json!("j")),
                "case {case:?}: every other member is read as sent, got {read}"
            );
        }
    }

    /// RULE: a body this module has nothing to read differently is handed on untouched — and
    /// a request whose body is not a JSON object at all is never rewritten.
    #[test]
    fn a_request_with_nothing_to_resolve_is_read_as_sent() {
        for (case, operation, body) in [
            ("an empty body", "CreateComputeEnvironment", String::new()),
            ("a body that is not an object", "ListJobs", "[1, 2]".to_string()),
            (
                "a create with no tag map",
                "CreateComputeEnvironment",
                ::serde_json::json!({"computeEnvironmentName": "ce"}).to_string(),
            ),
        ] {
            let req = RtRequest::new(SdkBody::from(body.clone()));
            assert!(
                as_read(operation, &req).is_none(),
                "case {case:?}: expected the request to be read as sent, got a rewrite of \
                 {body:?}"
            );
        }
    }
}
