// SPDX-License-Identifier: CC0-1.0

//! The `dynamicSni` member a target-group answer carries, which this model snapshot declares
//! nowhere.
//!
//! # The gap this closes
//!
//! The model a service crate is generated from is a SNAPSHOT of the API, and the live wire has
//! moved past it here: `TargetGroupConfig` declares `port`, `protocol`, `protocolVersion`,
//! `ipAddressType`, `vpcIdentifier`, `healthCheck` and `lambdaEventStructureVersion`
//! (`smithy_query(query="shape",shape="TargetGroupConfig")`) and no `dynamicSni` at all, while
//! every recorded target-group answer carries one inside `config`, reporting whether the
//! target group serves its targets' certificates by the name the client asked for.
//!
//! A member the model declares on no shape cannot be a field of a generated shape
//! (`smithy_macros::smithy` refuses a field corresponding to no Smithy member), so neither a
//! handler nor the schema serializer in this crate can write it. It is written HERE instead,
//! over the body the framework's own serializer just rendered, at the seam every modelled
//! operation of this service is already served through ([`super::request_validation`]).
//!
//! # What it reports, and for which answers
//!
//! The member is reported OFF. Nothing in this model's `CreateTargetGroup` or
//! `UpdateTargetGroup` input can ask for it — the member the create would carry it at is the
//! one missing from the snapshot — so no target group this service holds has it on, and a
//! target group that could report it on is one this emulator cannot create. Nothing is
//! invented beyond that: the flag is a property of the target group, and the only value any
//! target group here has for it is the one a create left it at.
//!
//! WHICH answers carry it follows the same rule the stored config's `ipAddressType` follows
//! ([`crate::state::reaches_targets_over_ip`]): a `LAMBDA` target group's targets are
//! functions this service INVOKES rather than addresses it dials, so there is no client
//! handshake to serve a certificate for and no such member on its config. The type is read
//! off the answer being rewritten — every target-group answer carries `type` beside `config`
//! — so the rewrite reports it for exactly the target groups the stored config reports an
//! address family for.
//!
//! The rewrite ITSELF is not this module's: the body is read and written back value by value
//! through the shared plumbing every service whose wire carries an unmodelled member uses
//! ([`service_common::success_body_members`]), so every value the renderer wrote is written
//! back byte for byte, and a response this rule owns nothing about (a failure, a streamed
//! body, another operation's answer) is left exactly as the renderer wrote it.
//!
//! REMOVE this rewrite when the model is refreshed to a snapshot that declares the member: it
//! is then a field of `TargetGroupConfig` like any other, and
//! `tests/all/target_group_reported_config.rs` pins the wire form either way.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::success_body_members::{raw_value, with_rewritten_success_body, RawObject};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The operations whose success body IS one target group's own record: the create, the single
/// read and the update, each of whose responses carries `type` and `config`
/// (`smithy_query(query="operation",operation="CreateTargetGroup,GetTargetGroup,UpdateTargetGroup")`).
/// The listing is not among them — `TargetGroupSummary` carries no `config` at all.
const TARGET_GROUP_ANSWERS: [&str; 3] = [
    "CreateTargetGroup",
    "GetTargetGroup",
    "UpdateTargetGroup",
];

/// The member the recorded wire carries the flag under, inside the target group's `config`.
const DYNAMIC_SNI_MEMBER: &str = "dynamicSni";

/// The members of a target-group answer this rule reads: the configuration it rewrites and
/// the type that decides whether it rewrites it at all.
const CONFIG_MEMBER: &str = "config";
const TYPE_MEMBER: &str = "type";

/// `body` as this service sends it for `operation` — the target group's configuration with
/// the member the live wire reports beside the modelled ones — or `None` when this rule owns
/// nothing about it: another operation's answer, a body that is not a JSON object, one
/// carrying no configuration or no type, one whose type reaches no target over an address,
/// and one already carrying the member.
#[must_use]
pub fn served_success_body(operation: &str, body: &[u8]) -> Option<Vec<u8>> {
    if !TARGET_GROUP_ANSWERS.contains(&operation) {
        return None;
    }
    // The configuration's own bytes, rewritten before the object that borrows them is built.
    let reported = {
        let object: RawObject = ::serde_json::from_slice(body).ok()?;
        let group_type: String =
            ::serde_json::from_str(object.get(TYPE_MEMBER).copied()?.get()).ok()?;
        if !crate::state::reaches_targets_over_ip(&group_type) {
            return None;
        }
        let mut config: ::serde_json::Map<String, ::serde_json::Value> =
            ::serde_json::from_str(object.get(CONFIG_MEMBER).copied()?.get()).ok()?;
        if config.contains_key(DYNAMIC_SNI_MEMBER) {
            return None;
        }
        config.insert(
            DYNAMIC_SNI_MEMBER.to_string(),
            ::serde_json::Value::Bool(DYNAMIC_SNI),
        );
        ::serde_json::to_vec(&config).ok()?
    };
    let mut object: RawObject = ::serde_json::from_slice(body).ok()?;
    object.insert(CONFIG_MEMBER.to_string(), raw_value(&reported)?);
    ::serde_json::to_vec(&object).ok()
}

/// Whether a target group of this emulator serves its targets' certificates by the name the
/// client asked for: it does not. See the module header — no input of this model's creates or
/// updates can ask for it, so every target group here is left with it off.
const DYNAMIC_SNI: bool = false;

/// Serves every modelled operation of this service through the input-validation layer
/// ([`super::request_validation::RequestValidation`]) and then reports, on the answers that
/// carry one target group's record, the member the live wire carries inside its configuration
/// ([`served_success_body`]).
///
/// It wraps that layer rather than sitting beside it because `Service::override_operation`
/// hands back ONE operation for a request: the validation layer owns the shape of a refusal of
/// the request and the framework owns everything else, and this wrapper owns only the rendered
/// SUCCESS body.
pub struct ServedResponse {
    validation: super::request_validation::RequestValidation,
}

impl ServedResponse {
    /// The one value a service holds, built once in its constructor — for the reason the
    /// validation layer it wraps is built there.
    pub fn new<Eng: Send + Sync + 'static>() -> Self {
        Self {
            validation: super::request_validation::RequestValidation::new::<Eng>(),
        }
    }

    /// Whether one of this service's modelled operations serves `req`, which is the condition
    /// the service claims a request for this wrapper under — the validation layer's own
    /// condition, so the claim and what is served cannot disagree.
    pub fn serves(&self, definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
        self.validation.serves(definition, req)
    }
}

impl ErasedOperation for ServedResponse {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The operation the request was routed to, resolved the way the layer below
            // resolves it, so both read the same request as the same operation.
            let operation = svc
                .definition()
                .protocol()
                .routing_key(req)
                .ok()
                .map(ToString::to_string);
            let served = self.validation.run(svc, req, ctx).await;
            let Some(operation) = operation else {
                return served;
            };
            with_rewritten_success_body(served, |body| served_success_body(&operation, body))
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", exactly as the
        // layer this wraps answers, so neither wrapper can weaken the model's schemes.
        None
    }
}

#[cfg(test)]
mod tests {
    //! The rewriting rule, driven on bodies built by hand. The wire behaviour it adds up to —
    //! which members a served target group's configuration carries — is
    //! `tests/all/target_group_reported_config.rs`.

    use super::*;
    use ::serde_json::Value;

    /// RULE: every answer carrying one target group's record reports the flag inside its
    /// configuration, and every other value the body carried is written back unchanged. The
    /// rows differ along which operation answered and which modelled members the configuration
    /// already held.
    #[test]
    fn a_served_target_group_reports_the_flag_inside_its_configuration() {
        for (case, operation, body, kept) in [
            (
                "a created IP target group",
                "CreateTargetGroup",
                r#"{"id":"tg-0123456789abcdefg","type":"IP","status":"CREATE_IN_PROGRESS",
                   "config":{"port":80,"protocol":"HTTP","ipAddressType":"IPV4"}}"#,
                r#""port":80"#,
            ),
            (
                "a read INSTANCE target group, with its health check",
                "GetTargetGroup",
                r#"{"id":"tg-0123456789abcdefg","type":"INSTANCE","createdAt":1794894495.950,
                   "config":{"protocol":"HTTPS","healthCheck":{"enabled":true,"path":"/"}}}"#,
                "1794894495.950",
            ),
            (
                "an updated ALB target group",
                "UpdateTargetGroup",
                r#"{"id":"tg-0123456789abcdefg","type":"ALB","config":{"protocol":"HTTP"}}"#,
                r#""protocol":"HTTP""#,
            ),
        ] {
            let rewritten = served_success_body(operation, body.as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a rewritten body"));
            let rendered = String::from_utf8(rewritten.clone())
                .unwrap_or_else(|_| panic!("case {case:?}: the rewritten body is text"));
            assert!(
                rendered.contains(kept),
                "case {case:?}: expected {kept:?} written back unchanged, got {rendered}"
            );
            let document: Value = ::serde_json::from_slice(&rewritten)
                .unwrap_or_else(|_| panic!("case {case:?}: the rewritten body is JSON"));
            assert_eq!(
                document[CONFIG_MEMBER][DYNAMIC_SNI_MEMBER],
                Value::Bool(false),
                "case {case:?}: expected the flag reported off, got {document}"
            );
        }
    }

    /// A body this rule does not own is left alone: another operation's answer, a `LAMBDA`
    /// target group (whose targets are reached at no address), a body carrying no
    /// configuration, one already carrying the member, and one that is not JSON at all.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        for (case, operation, body) in [
            (
                "another operation's answer",
                "ListTargetGroups",
                r#"{"items":[{"id":"tg-0123456789abcdefg","type":"IP"}]}"#,
            ),
            (
                "a LAMBDA target group",
                "GetTargetGroup",
                r#"{"id":"tg-0123456789abcdefg","type":"LAMBDA",
                   "config":{"lambdaEventStructureVersion":"V1"}}"#,
            ),
            (
                "an answer carrying no configuration",
                "GetTargetGroup",
                r#"{"id":"tg-0123456789abcdefg","type":"IP"}"#,
            ),
            (
                "an answer carrying no type",
                "GetTargetGroup",
                r#"{"id":"tg-0123456789abcdefg","config":{"protocol":"HTTP"}}"#,
            ),
            (
                "an answer already carrying the member",
                "GetTargetGroup",
                r#"{"type":"IP","config":{"protocol":"HTTP","dynamicSni":false}}"#,
            ),
            ("a body that is not JSON", "GetTargetGroup", "<Error/>"),
        ] {
            assert!(
                served_success_body(operation, body.as_bytes()).is_none(),
                "case {case:?}: the body must be left alone"
            );
        }
    }
}
