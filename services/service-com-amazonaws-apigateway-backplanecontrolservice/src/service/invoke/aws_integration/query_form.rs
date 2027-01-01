// SPDX-License-Identifier: CC0-1.0

//! The QUERY wire form an integration request names a call in, read ONCE for every service
//! of that protocol this module calls.
//!
//! A QUERY api names its action in an `Action` field and that action's inputs in the other
//! fields of an `application/x-www-form-urlencoded` body, which is why an integration to one
//! carries a request template that renders that form. An `AWS` integration puts those fields
//! in three places, and this module is the one reading of all three:
//!
//! * the `action/{Action}&{name}={value}` form of the `uri`, whose `&{name}={value}` tail
//!   fixes parameters in the configuration itself;
//! * the query string the integration MAPS onto the integration request
//!   (`integration.request.querystring.{name}`);
//! * the integration request's own BODY — the request template this call selects, RENDERED
//!   (`Integration$requestTemplates`) — read as the wire form it is written in: the fields of
//!   an `application/x-www-form-urlencoded` body by the maintained reader for that media
//!   type, and the members of a JSON object body, which is the form an AWS JSON protocol
//!   carries the same inputs in;
//! * what that same request template STATED about the integration request's query string
//!   (`$context.requestOverride.querystring.{name}`), which is final over every mapping of the
//!   same name.
//!
//! A later source overrides an earlier one, so a value the integration request carries stands
//! over one the `uri` fixes.
//!
//! WHICH call those fields name is each service's own reading of them ([`super::sqs`],
//! [`super::sns`]), because the field that names the resource is that api's; the fields
//! themselves are one rule, stated here.
//!
//! WHICH SERIALIZATION such a call is answered in is one rule too, and it is stated here
//! beside them ([`asked_serialization`]): an `AWS` integration's call asks the api for the
//! serialization THE CALL ITSELF states — whatever the integration request carries on
//! `Accept`, else the method request's own `Accept` where it names a media type in
//! particular, else the media type the method
//! request's own payload is declared under — and an api that serves its documents in more
//! than one serialization answers the one that ask names.

use std::collections::BTreeMap;

use crate::ops::types::GetIntegrationOutput;
use crate::service::mapping_template::{Overrides, TemplateInputs};

use super::super::{MethodRequest, UnservedIntegration, INTEGRATION_REQUEST_QUERY_PREFIX};
use super::{mapped_header, mapped_value, unanswered};

/// The header an integration request states the serializations the api may answer it in.
///
/// A QUERY api publishes its documents in that form's own XML and — where it also serves
/// them as JSON, which an api that MIGRATED off the query protocol does — answers the
/// serialization the request ASKED for. So which serialization a stage forwards is decided
/// by this header.
const ACCEPT_HEADER_NAME: &str = "Accept";

/// The serialization the api is asked to answer this call in: the ask THE CALL ITSELF states,
/// which a non-proxy integration carries onto the integration request.
///
/// Three sources, a later one standing in only where the earlier states nothing:
///
/// * the value the integration request carries on `Accept` — whatever the integration's
///   `requestParameters` map onto `integration.request.header.Accept` and whatever its request
///   template states onto it, resolved against this call: a configuration that
///   names the serialization it wants decides it, whatever the caller asked for;
/// * the method request's OWN `Accept`, where it names a media type in particular: the ask a
///   client states travels to the api that answers it, so a caller with no XML parser is
///   answered the serialization it can read. A value that names only a wildcard range
///   (`*/*`, `text/*`) asks for no serialization in particular, which is how this tree reads
///   one everywhere ([`::service_common::negotiated_json_document`]);
/// * the media type the method request's own PAYLOAD is declared under, which is the ask a
///   call that states none carries — the same `Content-Type` this plane selects the
///   integration request template by, and `application/json` for a call that declares none
///   at all ([`MethodRequest::media_type`]). So a stage posted a JSON document asks the api
///   for JSON and one posted another media type is answered that api's own serialization.
///
/// The reading of what an integration request carries on a header is the plane's one
/// ([`super::mapped_header`]); what is stated here is only WHICH header that is and what a
/// call whose configuration maps none asks for.
pub(super) fn asked_serialization(
    integration: &GetIntegrationOutput,
    call: &MethodRequest,
    overridden: &Overrides,
) -> Option<String> {
    Some(
        mapped_header(integration, &call.inputs, overridden, ACCEPT_HEADER_NAME)
            .or_else(|| stated_ask(call))
            .unwrap_or_else(|| call.media_type().to_string()),
    )
}

/// The ask the METHOD REQUEST itself states, or `None` where it states none in particular:
/// its own `Accept`, read as HTTP compares a field name ([`super::named_header`]), when that
/// value names at least one media type rather than only a wildcard range.
fn stated_ask(call: &MethodRequest) -> Option<String> {
    super::named_header(&call.inputs.header, ACCEPT_HEADER_NAME)
        .filter(|accepted| names_a_media_type(accepted))
}

/// Whether an `Accept` value names a media type IN PARTICULAR: a list of media ranges with
/// parameters, one entry of which is a type rather than a wildcard. A value naming only
/// wildcards — `*/*`, which is what an SDK and a command-line client send — accepts anything
/// and so asks for nothing in particular.
fn names_a_media_type(accepted: &str) -> bool {
    accepted.split(',').any(|range| {
        let media = range.split(';').next().unwrap_or(range).trim();
        !media.is_empty() && !media.contains('*')
    })
}

/// The most bytes of an integration request this module reads as the service's wire form.
///
/// The body is the rendered request template, which the renderer already bounds; this is the
/// second half of the same guard, so a body that arrived some other way (a passed-through
/// payload) is bounded too. A body past it is REFUSED rather than read as a prefix: half a
/// form is a different request from the one the caller sent.
const MAX_FORM_BYTES: usize = 1024 * 1024;

/// Every field the integration request carries, by name, over the three places an `AWS`
/// integration puts one — in the order a later source overrides an earlier — and what the
/// request template STATED about that request beside them ([`CarriedRequest`]).
///
/// `fixed` is the `&{name}={value}` tail of the `uri`'s own `action` form, empty for a `uri`
/// that fixes none; it is a query string, so it is read by the same maintained reader the
/// integration request's own fields are.
pub(super) fn carried_parameters(
    integration: &GetIntegrationOutput,
    call: &MethodRequest,
    fixed: &str,
) -> Result<CarriedRequest, UnservedIntegration> {
    let mut parameters = BTreeMap::new();
    for (field, value) in form_fields(fixed.as_bytes()) {
        parameters.insert(field, value);
    }
    for (field, value) in mapped_query_parameters(integration, &call.inputs) {
        parameters.insert(field, value);
    }
    let rendered = request_body(integration, call)?;
    for (field, value) in request_fields(&rendered.body) {
        parameters.insert(field, value);
    }
    // The LAST source: a query-string parameter the request template states is final over
    // every place the records put one, exactly as an overridden header is
    // ([`super::mapped_request_headers`]).
    for (field, value) in &rendered.stated.request.querystring {
        parameters.insert(field.clone(), value.clone());
    }
    Ok(CarriedRequest {
        parameters,
        stated: rendered.stated.request,
    })
}

/// The INTEGRATION REQUEST of one call to a query api, as this module reads it: the fields it
/// names the call with, and what its request template stated about the request itself — which
/// decides the serialization the api is asked to answer in ([`asked_serialization`]) as much as
/// the fields do the call.
pub(super) struct CarriedRequest {
    /// Every field the integration request carries, by name.
    pub(super) parameters: BTreeMap<String, String>,
    /// What the request template stated about the integration request.
    pub(super) stated: Overrides,
}

/// The query-string fields the integration MAPS onto the integration request, each resolved
/// against this call off the same inputs a mapping template of it is rendered from.
///
/// A mapping whose source this request carries nothing for carries nothing, which is what an
/// absent method request parameter means for every other mapping of this data plane.
fn mapped_query_parameters(
    integration: &GetIntegrationOutput,
    inputs: &TemplateInputs,
) -> Vec<(String, String)> {
    integration
        .request_parameters
        .iter()
        .flatten()
        .filter_map(|(key, source)| {
            let name = key.strip_prefix(INTEGRATION_REQUEST_QUERY_PREFIX)?;
            Some((name.to_string(), mapped_value(source, inputs)?))
        })
        .collect()
}

/// The body the integration request carries, bounded again by what this module reads one AS:
/// the service's own wire form, which it parses to learn the call — and what the template that
/// rendered it stated about the request, which travels with it.
///
/// The rendering itself is the parent module's ([`super::integration_request`]), because
/// it is the rule `Integration$requestTemplates` and `Integration$passthroughBehavior` state
/// for every service this data plane calls.
fn request_body(
    integration: &GetIntegrationOutput,
    call: &MethodRequest,
) -> Result<super::RenderedRequest, UnservedIntegration> {
    let rendered = super::integration_request(integration, call)?;
    if rendered.body.len() > MAX_FORM_BYTES {
        return Err(unanswered(&format!(
            "the integration request of {bytes} bytes is larger than the {MAX_FORM_BYTES} \
             bytes this emulator reads one as the service's wire form, so the call it names \
             cannot be read",
            bytes = rendered.body.len()
        )));
    }
    Ok(rendered)
}

/// The fields an integration request body names, read as the service's own wire form
/// carries them: the fields of an `application/x-www-form-urlencoded` body, which is the
/// QUERY form, and the top-level members of a JSON object, which is the form an AWS JSON
/// protocol carries the same inputs in. A body that is neither names no field.
fn request_fields(body: &[u8]) -> Vec<(String, String)> {
    if let Ok(::serde_json::Value::Object(members)) =
        ::serde_json::from_slice::<::serde_json::Value>(body)
    {
        return members
            .into_iter()
            .filter_map(|(field, value)| match value {
                ::serde_json::Value::String(text) => Some((field, text)),
                ::serde_json::Value::Number(number) => Some((field, number.to_string())),
                ::serde_json::Value::Bool(flag) => Some((field, flag.to_string())),
                // A member that is itself a document names no single field of the query
                // form, so it is left to the field the form spells it as.
                _ => None,
            })
            .collect();
    }
    form_fields(body)
}

/// The fields of an `application/x-www-form-urlencoded` body, decoded by the maintained
/// reader for that media type rather than by a split written here — so a field whose value
/// carries a `&`, a `=` or a percent escape is read as the one value it is.
fn form_fields(body: &[u8]) -> Vec<(String, String)> {
    ::form_urlencoded::parse(body)
        .map(|(field, value)| (field.into_owned(), value.into_owned()))
        .collect()
}

/// The same fields written back OUT as that wire form carries them, which is the body an
/// integration request to a query api is made with: every field this call named, encoded by
/// the same maintained coder that read them.
pub(super) fn form_body(parameters: &BTreeMap<String, String>) -> Vec<u8> {
    let mut written = ::form_urlencoded::Serializer::new(String::new());
    for (field, value) in parameters {
        written.append_pair(field, value);
    }
    written.finish().into_bytes()
}

#[cfg(test)]
mod tests {
    //! The serialization a call of a query api is asked for, which is the one decision of
    //! this module that needs neither a backend nor a role.

    use super::*;

    /// An `AWS` integration mapping `parameters` onto the integration request.
    fn integration(parameters: &[(&str, &str)]) -> GetIntegrationOutput {
        GetIntegrationOutput {
            r#type: Some("AWS".to_string()),
            http_method: Some("POST".to_string()),
            uri: Some("arn:aws:apigateway:us-east-1:sqs:path/000000000000/orders".to_string()),
            request_parameters: Some(
                parameters
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
            ),
            ..GetIntegrationOutput::default()
        }
    }

    /// One method request declaring `content_type`, accepting `accepted` and carrying the
    /// `x-accept` header a mapping row reads its ask off.
    ///
    /// The `Accept` goes in the header map too, because that is where a request off the wire
    /// carries every header line it sent ([`crate::service::invoke`]'s reading of a request)
    /// and where a simulated invocation puts the headers its caller described.
    fn calling(content_type: Option<&str>, accepted: Option<&str>) -> MethodRequest {
        let mut header: BTreeMap<String, String> =
            [("x-accept".to_string(), "text/xml".to_string())]
                .into_iter()
                .collect();
        if let Some(accepted) = accepted {
            header.insert("accept".to_string(), accepted.to_string());
        }
        MethodRequest::simulated(
            content_type,
            accepted,
            TemplateInputs {
                payload: Some(b"the order".to_vec()),
                header,
                ..TemplateInputs::default()
            },
            crate::service::invoke::lambda_proxy::ProxyInputs::default(),
        )
    }

    /// The method request every CONFIGURATION row below is resolved against: a JSON document
    /// posted by a caller that asks for no serialization in particular.
    fn call() -> MethodRequest {
        calling(Some("application/json"), None)
    }

    /// RULE: the serialization a query api is asked to answer an `AWS` integration's call in
    /// is the value the integration REQUEST carries on `Accept` — whatever the configuration
    /// maps onto `integration.request.header.Accept` and whatever its request template states
    /// onto that header, which is final over a mapping — and, where the request carries none,
    /// the ask the CALL ITSELF states: its own `Accept` where that names a media type in
    /// particular, else the media type its payload is declared under.
    ///
    /// The rows differ along how the CONFIGURATION states the ask — not at all, as a static
    /// value of either serialization, read off a header the call carries, read off one it
    /// does not, as the empty value, and under a key spelled in another case — along whether
    /// another integration request header is the only one mapped, and along what the request
    /// TEMPLATE stated: nothing, an ask of its own, and one over a mapped ask.
    #[test]
    fn a_configuration_that_maps_an_accept_decides_what_the_call_asks_for() {
        const KEY: &str = "integration.request.header.Accept";
        // What the call itself states where the configuration states nothing: this call
        // declares a JSON payload and asks for nothing in particular.
        const STATED: Option<&str> = Some("application/json");
        for (case, mapping, stated, asked) in [
            ("no requestParameters at all", None, None, STATED),
            (
                "another header mapped, and no Accept",
                Some((
                    "integration.request.header.Content-Type",
                    "'application/x-www-form-urlencoded'",
                )),
                None,
                STATED,
            ),
            (
                "a static JSON ask",
                Some((KEY, "'application/json'")),
                None,
                Some("application/json"),
            ),
            ("a static XML ask", Some((KEY, "'text/xml'")), None, Some("text/xml")),
            (
                "an ask read off a header the call carries",
                Some((KEY, "method.request.header.x-accept")),
                None,
                Some("text/xml"),
            ),
            (
                "an ask read off a header the call does not carry",
                Some((KEY, "method.request.header.x-absent")),
                None,
                STATED,
            ),
            ("an ask whose value is empty", Some((KEY, "''")), None, STATED),
            (
                "a key spelled in another case",
                Some(("integration.request.header.accept", "'application/xml'")),
                None,
                Some("application/xml"),
            ),
            (
                "an ask the request template states, with nothing mapped",
                None,
                Some(("Accept", "text/xml")),
                Some("text/xml"),
            ),
            (
                "an ask the request template states over a mapped one, which it replaces",
                Some((KEY, "'application/json'")),
                Some(("accept", "text/xml")),
                Some("text/xml"),
            ),
            (
                "a statement about another header of the integration request",
                None,
                Some(("X-Tenant", "text/xml")),
                STATED,
            ),
        ] {
            let parameters: Vec<(&str, &str)> = mapping.into_iter().collect();
            let overridden = Overrides {
                header: stated
                    .into_iter()
                    .map(|(name, value)| (name.to_string(), value.to_string()))
                    .collect(),
                ..Overrides::default()
            };
            let actual =
                asked_serialization(&integration(&parameters), &call(), &overridden);
            assert_eq!(
                actual.as_deref(),
                asked,
                "case {case:?}: expected the call to ask for {asked:?}, got {actual:?}"
            );
        }
    }

    /// RULE: where the configuration maps no `Accept`, the ask is the one THE CALL states —
    /// its own `Accept` where that names a media type in particular, and otherwise the media
    /// type its own payload is declared under, which is `application/json` for a call that
    /// declares none.
    ///
    /// The rows differ along what the call states: the media type of its payload (a JSON
    /// document, plain text, a form body, none at all), crossed with what it accepts (nothing,
    /// a media type of either serialization, a media type beside a parameter, a wildcard range
    /// — which accepts anything and so asks for nothing in particular — and a list naming one
    /// type after a wildcard).
    #[test]
    fn a_call_whose_configuration_maps_no_accept_asks_for_what_the_call_itself_states() {
        // (case, the payload's media type, what the call accepts, the ask it places)
        for (case, content_type, accepted, asked) in [
            ("a JSON document and no ask", Some("application/json"), None, "application/json"),
            ("plain text and no ask", Some("text/plain"), None, "text/plain"),
            (
                "a form body and no ask",
                Some("application/x-www-form-urlencoded"),
                None,
                "application/x-www-form-urlencoded",
            ),
            ("no media type at all", None, None, "application/json"),
            (
                "plain text, asking for JSON",
                Some("text/plain"),
                Some("application/json"),
                "application/json",
            ),
            (
                "a JSON document, asking for the form's own XML",
                Some("application/json"),
                Some("text/xml"),
                "text/xml",
            ),
            (
                "plain text, asking for JSON beside a parameter",
                Some("text/plain"),
                Some("application/json; q=0.9"),
                "application/json; q=0.9",
            ),
            (
                "a JSON document, accepting anything",
                Some("application/json"),
                Some("*/*"),
                "application/json",
            ),
            ("plain text, accepting anything", Some("text/plain"), Some("*/*"), "text/plain"),
            (
                "plain text, accepting any text",
                Some("text/plain"),
                Some("text/*"),
                "text/plain",
            ),
            (
                "plain text, accepting anything or JSON",
                Some("text/plain"),
                Some("*/*, application/json"),
                "*/*, application/json",
            ),
            (
                "a charset beside the payload's media type",
                Some("text/plain; charset=utf-8"),
                None,
                "text/plain",
            ),
        ] {
            let actual = asked_serialization(
                &integration(&[]),
                &calling(content_type, accepted),
                &Overrides::default(),
            );
            assert_eq!(
                actual.as_deref(),
                Some(asked),
                "case {case:?}: expected the call to ask for {asked:?}, got {actual:?}"
            );
        }
    }
}
