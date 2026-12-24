// SPDX-License-Identifier: CC0-1.0

//! The WIRE RESPONSE this data plane sends, and the reading of the request target it is sent
//! for: how a gateway refusal becomes an HTTP response under the customizations the
//! deployment captured ([`refusal_response`]), how a status, media type and body become one
//! ([`response_with`]), and the readers of a request's own host, path and query string.
//!
//! One concern, in one place: the parent module decides WHAT a request is answered with, and
//! this is where that answer is put on the wire, so two outcomes cannot be framed two ways.

use super::*;

/// The gateway responses the DEPLOYMENT this request resolves to captured, or `None` where
/// it resolves no deployment at all.
///
/// A refusal taken at the EDGE — before the serving above has resolved the stage and its
/// release — is still shaped by what the stage SERVES, so the api, the stage its path names
/// and the deployment that stage points at are resolved here, by the same readings the
/// serving uses ([`resolve`], [`split_stage`]). A request whose path names no stage of the
/// api, or a stage with no deployment, carries no snapshot and so earns the uncustomized
/// refusal.
///
/// The map is CLONED because the caller renders the refusal with the store lock released;
/// it holds a developer's customizations alone, so it is empty for almost every api.
pub(super) fn deployed_gateway_responses(
    store: &crate::state::ComAmazonawsApigatewayBackplanecontrolserviceState,
    addressed: &Addressed<'_>,
) -> Option<GatewayResponses> {
    let resolved = resolve(store, addressed)?;
    let (stage_name, _) = split_stage(resolved.invoke_path)?;
    let stage = resolved.api.stages.get(stage_name)?;
    let release = canary_release::released(stage, canary_release::traffic_draw());
    resolved
        .api
        .deployments
        .get(&release.deployment_id)
        .map(|deployment| deployment.gateway_responses.clone())
}

/// One gateway-response refusal of a call this plane has not resolved to a deployed method,
/// rendered as the API serves it on the wire.
///
/// Such a refusal is taken before the request names a method at all — the edge's own size
/// refusal, an endpoint serving no api of this account, a web ACL's block — so there is no
/// `$context` for the customization of the response to be rendered against
/// ([`refusal_response_of_call`] is what a refusal of a RESOLVED call takes).
///
/// `deployed` are the gateway responses the DEPLOYMENT this request resolved to captured,
/// and `None` where it resolved none — a stage this api has no deployment for, a path that
/// names no stage: there is then no snapshot for a customization to be read out of, so the
/// refusal is the uncustomized one ([`refusal_rendering`]).
pub(crate) fn refusal_response(
    deployed: Option<&GatewayResponses>,
    refusal: GatewayRefusal,
) -> RtResponse {
    refusal_response_of_call(deployed, None, refusal)
}

/// One gateway-response refusal, rendered as the API serves it on the wire.
///
/// The response NAMES the error shape it is the wire form of, in the header an SDK reads a
/// restJson1 error code out of, for every refusal whose exception class is known
/// ([`GatewayRefusal::error_type`]) — the endpoint's own classes, not only the ones this
/// service's control-plane model declares.
///
/// `call` is what every template of the call is rendered against, for the customization of
/// the response type the deployment captured ([`refusal_rendering`]).
pub(super) fn refusal_response_of_call(
    deployed: Option<&GatewayResponses>,
    call: Option<&TemplateInputs>,
    refusal: GatewayRefusal,
) -> RtResponse {
    let content_type = refusal.content_type();
    let rendered = refusal_rendering(deployed, refusal, call);
    let mut response = response_with(rendered.status, content_type, rendered.body);
    for (name, value) in rendered.headers {
        if let Err(refused) = response
            .headers_mut()
            .try_insert(name.to_ascii_lowercase(), value)
        {
            tracing::warn!(
                header = %name,
                error = %refused,
                "the gateway response's mapped header cannot be sent on the wire and is \
                 skipped"
            );
        }
    }
    response
}

/// One gateway-response refusal, rendered as the API serves it AND RECORDED as the gateway
/// response it was answered through.
///
/// Every refusal of a request this plane is serving goes through here rather than through
/// [`refusal_response_of_call`] directly, because the stage's own access log names the
/// gateway response the request was answered through — `$context.error.responseType` — and
/// nothing a reader of the answer holds names it: one status is shared by several response
/// types and one exception class by more. So the type is recorded where it is known, which is
/// where the refusal is rendered ([`stage_logs::Recorded::refused_through`]).
///
/// `deployed` and `call` are what [`refusal_response_of_call`] takes: the customizations the
/// deployment captured, and the call every template of the refusal is rendered against.
pub(super) fn recorded_refusal(
    recorded: &mut stage_logs::Recorded,
    deployed: Option<&GatewayResponses>,
    call: Option<&TemplateInputs>,
    refusal: GatewayRefusal,
) -> RtResponse {
    PreparedRefusal::of_call(deployed, call, refusal).answered(recorded)
}

/// A refusal RENDERED AHEAD of the decision that may answer the request with it, carrying the
/// gateway response type it was rendered through.
///
/// Some refusals cannot be rendered where they are answered: the `429`s a usage plan's quota
/// and a stage's own throttle earn are rendered under the store lock that read the api's
/// customizations and answered after it is released, and a web ACL's block is rendered where
/// the ACL decided and answered by the serving above. The type travels with the response so
/// that answering it still records which gateway response the request was answered through
/// ([`Self::answered`]), exactly as a refusal rendered in place does
/// ([`recorded_refusal`]).
#[derive(Debug)]
pub(super) struct PreparedRefusal {
    /// The `GatewayResponseType` the refusal was rendered through, or `None` for an answer API
    /// Gateway did not author through a gateway response at all — the custom response and the
    /// interstitial envelope a web ACL in front of the stage serves itself, which no gateway
    /// response of the api shapes.
    response_type: Option<&'static str>,
    /// The response as it goes on the wire.
    response: RtResponse,
}

impl PreparedRefusal {
    /// `refusal` rendered now, for a decision taken later; see [`refusal_response_of_call`]
    /// for what `deployed` and `call` are.
    pub(super) fn of_call(
        deployed: Option<&GatewayResponses>,
        call: Option<&TemplateInputs>,
        refusal: GatewayRefusal,
    ) -> Self {
        Self {
            response_type: Some(refusal.response_type()),
            response: refusal_response_of_call(deployed, call, refusal),
        }
    }

    /// A refusal API Gateway did not author at all, which is served as it was handed over and
    /// names no gateway response type; see [`Self::response_type`].
    pub(super) fn authored_elsewhere(response: RtResponse) -> Self {
        Self {
            response_type: None,
            response,
        }
    }

    /// Answer the request with this refusal, recording the gateway response it was answered
    /// through for the stage's own access log.
    pub(super) fn answered(self, recorded: &mut stage_logs::Recorded) -> RtResponse {
        if let Some(response_type) = self.response_type {
            recorded.refused_through = Some(response_type);
        }
        self.response
    }
}

/// One data-plane response: a status, a content type and a body.
///
/// The data plane is plain HTTPS rather than a modelled operation, so it answers in the
/// envelope API Gateway answers in — a JSON body — instead of this service's restJson1
/// error envelope.
///
/// The content type is a key of a stored `responseTemplates` map, which no operation
/// restricts to a media type, so it is inserted with `try_insert` rather than the panicking
/// `insert`: a value the wire cannot carry is left off the response instead of failing the
/// request.
pub(super) fn response_with(status: u16, content_type: &str, body: Vec<u8>) -> RtResponse {
    let length = body.len();
    let mut response = RtResponse::new(
        StatusCode::try_from(status).unwrap_or(
            StatusCode::try_from(UNPLACEABLE_REFUSAL_STATUS).expect("500 is a valid status"),
        ),
        SdkBody::from(body),
    );
    if let Err(refused) = response
        .headers_mut()
        .try_insert("content-type", content_type.to_string())
    {
        tracing::warn!(
            error = %refused,
            "the integration response's content type cannot be sent on the wire and is \
             left off the response"
        );
    }
    let _ = response
        .headers_mut()
        .try_insert("content-length", length.to_string());
    response
}

/// The host a buffered request ADDRESSED, by the one reading of that question
/// (`service_common::data_plane_addressing::addressed_authority`): the authority of an
/// absolute-form request target when the request carries one, and the `Host` header
/// otherwise.
pub(super) fn request_host(parts: &http::request::Parts) -> Option<&str> {
    ::service_common::data_plane_addressing::addressed_authority_of(
        parts.uri.authority().map(http::uri::Authority::as_str),
        parts.headers.get("host").and_then(|host| host.to_str().ok()),
    )
}

/// The authority of an absolute request URI, or `None` when the URI is origin-form.
pub(super) fn authority_of(uri: &str) -> Option<&str> {
    let (_scheme, rest) = uri.split_once("://")?;
    Some(match rest.find('/') {
        Some(path_start) => &rest[..path_start],
        None => rest,
    })
}

/// The path component of a request URI, with any scheme, authority and query removed.
pub(super) fn path_of(uri: &str) -> &str {
    // The query is dropped FIRST: a query VALUE may carry `://`, which a scheme scan over
    // the whole URI would mistake for the authority.
    let without_query = uri.split('?').next().unwrap_or(uri);
    match without_query.split_once("://") {
        Some((_scheme, authority_and_path)) => match authority_and_path.find('/') {
            Some(path_start) => &authority_and_path[path_start..],
            None => "/",
        },
        None => without_query,
    }
}

/// The query component of a request URI: everything after the first `?`.
pub(super) fn query_of(uri: &str) -> &str {
    match uri.find('?') {
        Some(mark) => &uri[mark + 1..],
        None => "",
    }
}
