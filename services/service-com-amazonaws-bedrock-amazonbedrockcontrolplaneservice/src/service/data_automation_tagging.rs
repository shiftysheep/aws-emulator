// SPDX-License-Identifier: CC0-1.0

//! The Bedrock Data Automation half of the three tagging paths this service binds.
//!
//! WHY THIS LAYER EXISTS. `POST /tagResource`, `POST /untagResource` and
//! `POST /listTagsForResource` are bound IDENTICALLY by this control plane and by
//! `bedrock-data-automation` (`smithy_query(query="digest")` on either model), both sign
//! as `bedrock`, and both are served on one local endpoint. Nothing in the request's PATH
//! tells the two apart, so the family's claim rule (`service_common::bedrock`) gives the
//! whole segment to ONE claimant, this service, and a request about a Bedrock Data
//! Automation resource arrives here.
//!
//! WHAT DECIDES, in the two tiers AWS's own endpoints are told apart in:
//!
//! 1. the ENDPOINT the request addresses, where its host names one
//!    (`service_common::bedrock::endpoint_named_by_host`) — AWS's own discriminator, so a
//!    client pointed at one of the two endpoint hosts reaches that endpoint's service
//!    whatever ARN it sends, including an ARN that endpoint itself refuses;
//! 2. otherwise the TARGET named in the request's own body: `resourceARN`. Each of the two
//!    models admits only its OWN resources there — this model's `TaggableResourcesArn`
//!    admits a custom model, a guardrail, an inference profile and the rest of this plane's
//!    resources beside a bare resource NAME, while the other admits a blueprint, a
//!    data-automation project, a blueprint-optimization invocation and a data-automation
//!    library — so the ARN names which of the two planes holds the resource the call is
//!    about, and the planes' sets do not overlap. An ARN of a Bedrock Data Automation
//!    resource is therefore served out of THAT model: by its own `TaggableResourceArn`
//!    constraint, its own handler, its own refusal wording and its own store, exactly as it
//!    is under its own endpoint.
//!
//! A value NEITHER model admits — one no `TaggableResourcesArn` of either plane can resolve
//! — goes to the Data Automation plane too, because that is the plane whose refusal of such
//! a value the corpus records: it quotes that model's own taggable-resource expression and
//! states its clauses in that model's own order. The same tie-break the family rule takes
//! for the `/tags/{resourceArn}` routes the two agent planes share, where the plane whose
//! recorded refusal of an unadmitted ARN exists is the declared owner. Everything else stays
//! this service's, as it was.
//!
//! WHY NOT EARLIER. `Service::can_handle` is handed the request's parts WITHOUT its body,
//! so the ARN is not knowable where the claim is made; `Service::override_operation` is the
//! first seam handed the whole request, which is why the decision is taken here. This is
//! the same shape the Elastic Load Balancing front door takes for the two API versions
//! that share its endpoint
//! (`services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/service/api_version.rs`).
//!
//! The Bedrock Data Automation service is built over the SAME shared engine, so a
//! blueprint tagged through this front door is the blueprint its own `GetBlueprint`
//! reports: one store, reached through that model's own handlers.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice as bda;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use std::sync::Arc;

/// The operations this front door answers for: the three tagging operations both models
/// bind on identical routes (`smithy_query(query="digest")` on each), named by the routing
/// key the models name them by — which is the same key in both, because both models
/// declare these operations under these names.
const TAGGING_OPERATIONS: &[&str] = &["TagResource", "UntagResource", "ListTagsForResource"];

/// The Bedrock Data Automation half of this service's tagging paths: that model's own
/// emulated service, served for a request whose `resourceARN` names one of ITS resources.
///
/// Held as a field on this service and handed back from `Service::override_operation`,
/// which is the one seam that sees the request body before the model's routing table
/// resolves it — and the ARN it decides on lives in that body.
pub struct DataAutomationTagging<Eng: Send + Sync + 'static> {
    data_automation: bda::EmulatedService<Eng>,
}

impl DataAutomationTagging<::engine::InMemoryEngine> {
    /// Build the Bedrock Data Automation service this front door serves, from the shared
    /// engine.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            data_automation: bda::EmulatedService::new(engine),
        }
    }

    /// Whether the request under the routing key `key` is a tagging call this front door
    /// serves out of the Bedrock Data Automation model.
    ///
    /// The operation has to be one of the three tagging operations, and then the two tiers
    /// the module header states decide: the ENDPOINT the request addresses where its host
    /// names one of the two SHARERS of this segment, and otherwise the `resourceARN` the body
    /// carries — which belongs to that plane when its own taggable-resource alternation
    /// admits it (`bda::state::tagging::addresses_a_resource_of_this_service`, read off THAT
    /// model rather than from a list restated here) AND when neither alternation does
    /// ([`addresses_a_resource_of_this_plane`]). A request whose body carries no readable
    /// `resourceARN` is NOT claimed: it is a malformed request to this service's own
    /// operation, which answers the absent member itself.
    pub fn serves(&self, key: &str, req: &RtRequest) -> bool {
        if !TAGGING_OPERATIONS.contains(&key) {
            return false;
        }
        match endpoint_addressed(req) {
            // One of the two sharers' own endpoints: that sharer serves the call whatever
            // ARN it carries.
            Some(::service_common::bedrock::DATA_AUTOMATION) => true,
            Some(::service_common::bedrock::CONTROL_PLANE) => false,
            // No endpoint of either sharer — the emulator's own, or another member's, which
            // names no sharer of THIS segment — so the target in the body decides.
            _ => target_resource_arn(req).is_some_and(|arn| {
                bda::state::tagging::addresses_a_resource_of_this_service(&arn)
                    || !addresses_a_resource_of_this_plane(&arn)
            }),
        }
    }

    /// The Bedrock Data Automation operation the request names, or `None` when that model
    /// declares none for it.
    ///
    /// The framework's own lookup, in the order and with the data the router uses
    /// (`MultiServiceRouter::dispatch` STEP 2): that service's own `override_operation` seam
    /// first — which is where its authorization gate stands — then its wire protocol reads
    /// the routing key off the request and its model-derived routing table must hold an
    /// operation under it. So nothing about which operation serves the request is restated
    /// here.
    fn data_automation_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        if let Some(op) = self.data_automation.override_operation(req) {
            return Some(op);
        }
        let definition = self.data_automation.definition();
        let key = definition.protocol().routing_key(req).ok()?;
        definition.routing_table().get(key)
    }
}

impl ErasedOperation for DataAutomationTagging<::engine::InMemoryEngine> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            match self.data_automation_operation(req) {
                // The Bedrock Data Automation service — not the one that claimed the
                // request — is handed back as the SERVING service, which is what the
                // framework's centralized sequence reads the wire protocol, the modelled
                // input constraints and the refusal wording off. So the answer is that
                // model's own, down to its `TaggableResourceArn` and its date-time
                // timestamps, exactly as it is under that model's own routing key.
                Some(op) => op.run(&self.data_automation, req, ctx).await,
                // Unreachable in practice: this front door is only reached under a key both
                // models declare. Answer that service's own no-such-operation response
                // rather than inventing one.
                None => self.data_automation.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` defers to the modelled operation the request's routing key names, so the
        // request is verified under exactly the auth the model declares for it and this
        // front door can neither weaken nor widen it. Both models declare the service's
        // `aws.auth#sigv4` for these three operations and no `@auth` override on any of
        // them.
        None
    }
}

/// The ARN the request's body names as the target of a tagging call.
///
/// The body member every one of the three carries its target in is read through the Bedrock
/// Data Automation crate's own reader ([`bda::service::tagging_target`]), which is also what
/// that service's authorization gate reads it with — so the two cannot disagree about which
/// member names a tagging call's target or how it is read. It is read BEFORE either model's
/// input schema is applied, because it decides WHICH model's schema the request is then
/// validated against.
fn target_resource_arn(req: &RtRequest) -> Option<String> {
    bda::service::tagging_target::resource_arn_in_body(req)
}

/// The member of the Bedrock family whose own ENDPOINT this request addresses, or `None`
/// when its host names none — a loopback or IP endpoint, which is what a client pointed at
/// the emulator sends.
///
/// The family's own reading of a host (`service_common::bedrock::endpoint_named_by_host`),
/// so the endpoint tier of this front door and the one the family's claim rule takes for the
/// `/tags` routes cannot read one host two ways.
fn endpoint_addressed(req: &RtRequest) -> Option<&'static str> {
    ::service_common::bedrock::endpoint_named_by_host(req.headers().get("host")?)
}

/// The `resource-type` fields THIS model's `TaggableResourcesArn` enumerates
/// (`smithy_query(query="shape",shape="TaggableResourcesArn")`): the resources this plane's
/// own tagging surface addresses.
///
/// Reference data about that shape, listed here because the alternation is what tells a
/// value this plane can resolve from one it cannot — the same question the Data Automation
/// crate answers for its own alternation
/// (`bda::state::tagging::addresses_a_resource_of_this_service`), and the two sets are
/// disjoint. The IDENTIFIER forms that expression states for each type are not re-judged
/// here, exactly as the other plane's reading judges none: which PLANE holds the resource is
/// what the type says, and whether the value satisfies the whole expression is the serving
/// model's own constraint to answer.
const TAGGABLE_RESOURCE_TYPES: &[&str] = &[
    "fine-tuning-job",
    "model-customization-job",
    "custom-model",
    "guardrail",
    "automated-reasoning-policy",
    "inference-profile",
    "application-inference-profile",
    "project",
    "provisioned-model",
    "model-invocation-job",
    "model-evaluation-job",
    "evaluation-job",
    "model-import-job",
    "imported-model",
    "async-invoke",
    "provisioned-model-v2",
    "provisioned-model-reservation",
    "prompt-router",
    "custom-model-deployment",
];

/// Whether `resource_arn` addresses a resource of THIS plane: an ARN of the Bedrock
/// namespace whose resource type is one this model's `TaggableResourcesArn` enumerates
/// ([`TAGGABLE_RESOURCE_TYPES`]), or a bare resource NAME, which that same expression admits
/// beside an ARN.
fn addresses_a_resource_of_this_plane(resource_arn: &str) -> bool {
    let Some(parsed) =
        ::service_common::arn::parse_of(resource_arn, ::service_common::bedrock::ARN_NAMESPACE)
    else {
        return names_a_bare_resource(resource_arn);
    };
    let resource_type = parsed
        .resource
        .split_once('/')
        .map_or(parsed.resource, |(resource_type, _id)| resource_type);
    TAGGABLE_RESOURCE_TYPES.contains(&resource_type)
}

/// Whether `value` is a bare resource NAME as this model's `TaggableResourcesArn` spells one
/// (`^[a-zA-Z0-9][a-zA-Z0-9\-]*$`, the first alternative of that expression): the form a
/// custom model is addressed by its name in.
fn names_a_bare_resource(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// A `POST` to `path` carrying `body`, as a client sends a tagging call.
    fn request(path: &str, body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.set_uri(path).expect("the test URI is valid");
        req.set_method("POST").expect("POST is a valid method");
        req
    }

    /// [`request`] addressed to the endpoint host `host`, as a client pointed at one of the
    /// two real endpoints sends it.
    fn request_to(path: &str, body: &str, host: &str) -> RtRequest {
        let mut req = request(path, body);
        req.headers_mut().insert("host", host.to_string());
        req
    }

    /// RULE: the request names one of the three tagging operations, and then the
    /// `resourceARN` its body carries decides — a resource of the Bedrock Data Automation
    /// model, or a value NEITHER plane's taggable-resource alternation admits, is served
    /// there; a resource of this plane's own, and a body naming no target at all, are not.
    ///
    /// The rows span a blueprint and a project ARN (both that model's), this control plane's
    /// own guardrail ARN and a bare resource name (both this plane's, the second through the
    /// bare-name alternative of its own expression), an ARN of a type neither plane
    /// addresses, a value that is no ARN at all, a body naming no target, and an operation
    /// outside the three.
    #[test]
    fn a_tagging_call_is_placed_by_the_resource_its_body_names() {
        let blueprint = "arn:aws:bedrock:us-west-2:000000000000:blueprint/83f78afe19be";
        let project =
            "arn:aws:bedrock:us-west-2:000000000000:data-automation-project/37ccb70b0000";
        let guardrail = "arn:aws:bedrock:us-west-2:000000000000:guardrail/abcdefabcdef";
        // (case, the routing key, the body, whether the front door serves it)
        let rows: [(&str, &str, String, bool); 9] = [
            (
                "TagResource naming a blueprint",
                "TagResource",
                format!("{{\"resourceARN\":\"{blueprint}\",\"tags\":[]}}"),
                true,
            ),
            (
                "UntagResource naming a project",
                "UntagResource",
                format!("{{\"resourceARN\":\"{project}\",\"tagKeys\":[]}}"),
                true,
            ),
            (
                "ListTagsForResource naming a blueprint",
                "ListTagsForResource",
                format!("{{\"resourceARN\":\"{blueprint}\"}}"),
                true,
            ),
            (
                "TagResource naming this plane's own guardrail",
                "TagResource",
                format!("{{\"resourceARN\":\"{guardrail}\",\"tags\":[]}}"),
                false,
            ),
            (
                "TagResource naming a bare resource name",
                "TagResource",
                "{\"resourceARN\":\"my-custom-model\",\"tags\":[]}".to_string(),
                false,
            ),
            (
                "ListTagsForResource naming an ARN of a type neither plane addresses",
                "ListTagsForResource",
                "{\"resourceARN\":\"arn:aws:sqs:us-west-2:000000000000:queue/orders\"}"
                    .to_string(),
                true,
            ),
            (
                "ListTagsForResource naming a value that is no ARN at all",
                "ListTagsForResource",
                "{\"resourceARN\":\"arn:aws:bedrock:\"}".to_string(),
                true,
            ),
            (
                "TagResource naming no target at all",
                "TagResource",
                "{\"tags\":[]}".to_string(),
                false,
            ),
            (
                "another operation entirely, with that model's ARN in its body",
                "CreateGuardrail",
                format!("{{\"resourceARN\":\"{blueprint}\"}}"),
                false,
            ),
        ];

        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let front_door = DataAutomationTagging::new(engine);
        for (case, key, body, expected) in rows {
            let actual = front_door.serves(key, &request("/tagResource", &body));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: the ENDPOINT the request addresses comes first — a client pointed at one of the
    /// two endpoint hosts reaches that endpoint's service whatever ARN it sends, including
    /// an ARN that endpoint itself refuses.
    ///
    /// The rows span both hosts against both planes' ARNs, a host naming neither (the
    /// emulator's own endpoint, where the body decides) and a host naming a third member of
    /// the family.
    #[test]
    fn the_endpoint_the_request_addresses_places_it_first() {
        let blueprint = "arn:aws:bedrock:us-west-2:000000000000:blueprint/83f78afe19be";
        let guardrail = "arn:aws:bedrock:us-west-2:000000000000:guardrail/abcdefabcdef";
        // (case, the host, the resourceARN, whether the front door serves it)
        let rows: [(&str, &str, &str, bool); 6] = [
            (
                "the data automation endpoint, naming its own resource",
                "bedrock-data-automation.us-east-1.amazonaws.com",
                blueprint,
                true,
            ),
            (
                "the data automation endpoint, naming this plane's resource",
                "bedrock-data-automation.us-east-1.amazonaws.com",
                guardrail,
                true,
            ),
            (
                "this plane's endpoint, naming its own resource",
                "bedrock.us-east-1.amazonaws.com",
                guardrail,
                false,
            ),
            (
                "this plane's endpoint, naming the other model's resource",
                "bedrock.us-east-1.amazonaws.com",
                blueprint,
                false,
            ),
            (
                "the emulator's own endpoint: the body decides",
                "localhost:9297",
                blueprint,
                true,
            ),
            (
                "another member's endpoint names neither sharer",
                "bedrock-runtime.us-east-1.amazonaws.com",
                blueprint,
                true,
            ),
        ];

        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let front_door = DataAutomationTagging::new(engine);
        for (case, host, arn, expected) in rows {
            let body = format!("{{\"resourceARN\":\"{arn}\"}}");
            let actual = front_door.serves(
                "ListTagsForResource",
                &request_to("/listTagsForResource", &body, host),
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }
}
