// SPDX-License-Identifier: CC0-1.0

//! The request this service answers BEFORE its routing table can name an operation: one
//! whose method and path address an operation of this API but which omits a parameter that
//! operation requires in the QUERY STRING.
//!
//! RULE: a request whose method and path are the ones an operation of this service binds IS
//! that operation's request. A parameter that operation requires in the query string and
//! the request does not carry is a statement about the REQUEST, so it is refused with HTTP
//! 400 — under `BadRequestException`, the 400 the tagging operations model — naming every
//! absent parameter by the name the request would carry it under, and never with a report
//! that the operation is not implemented.
//!
//! WHY it has to be answered here: every `@required` `@httpQuery` member is part of the
//! ROUTE the framework matches, so a candidate route whose required query binding the
//! request does not carry is not selected at all (`route_lookup`,
//! `vendor/smithy-schema-server/src/rest_xml.rs`, which this model's `restJson1` protocol
//! routes through). That rule exists to tell several operations apart on ONE method + URI
//! template by the shape of the request; it picks BETWEEN operations and cannot un-name the
//! only operation a route has. With no route selected the request falls to the
//! unknown-operation tail, which for a REST envelope is HTTP 501 `NotImplemented` — the
//! claim that nobody has written the operation yet ([`crate::scaffolded`]), which is not
//! what a bad request earns and which an SDK does not retry. That tail is the framework's,
//! so the seam this service has for such a request is
//! [`smithy_server_runtime::Service::override_routing_error`], which is where this module is
//! asked.
//!
//! NOTHING about a route is written down here, and neither is which of its parameters are
//! required. Which requests an operation addresses is read off that operation's own
//! generated input schema — which carries its `@http` method and URI pattern — by the shared
//! reader every service with such a route uses
//! ([`::service_common::addresses_modeled_http_route`]), and the parameter names come off that
//! same schema's query-bound members. So this layer cannot disagree with the table about which
//! requests that table already resolves, nor with the model about what a route publishes.
//!
//! Every row of [`ROUTES_WITH_REQUIRED_QUERY`] is a route whose query-bound members the model
//! declares `@required`, so the ones a request does not carry are exactly the ones the lookup
//! withheld its route for; `tests::the_parameters_of_the_route_come_off_the_model` reads those
//! names off the schema rather than restating them.
//!
//! The same reader is carried by `connect` and `licensemanagerlinuxsubscriptions` for the
//! same class of route; it is written out here rather than shared because the sentence, the
//! error code and the envelope are each service's own.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{Refused, Service};

/// The operations of this service whose model binds a `@required` member to the QUERY
/// STRING, as their generated input schemas.
///
/// `UntagResource` alone: its `TagKeys` is the only member of this model carrying both
/// `smithy.api#required` and `smithy.api#httpQuery`
/// (`smithy_query(query="digest")` lists every operation, and `query="operation"` each
/// one's members). Every other operation requires only members bound to the path or carried
/// in the body, so its route matches without this layer — and every query-bound member of a
/// route listed here is one the model declares `@required`, so an absent one is always what
/// the route was withheld for.
///
/// A row holds the schema, so the method, the URI pattern and the parameter names stay the
/// model's and an entry cannot fall out of step with it.
const ROUTES_WITH_REQUIRED_QUERY: &[&Schema] = &[crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA];

/// The error code this refusal carries: `BadRequestException` (HTTP 400), the refusal the
/// tagging operations of this service model for a request they will not act on
/// (`smithy_query(query="operation",operation="UntagResource")`).
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// The fixed lead-in of the sentence this refusal states, and what closes it: the
/// parameters it names sit between them, separated by [`MISSING_PARAMETERS_SEPARATOR`].
///
/// Fixed text with one variable part — the list of parameters the request had to carry and
/// did not, each named as the model binds it — so nothing a caller SENT is reflected back.
const MISSING_PARAMETERS_PREFIX: &str = "Missing required request parameters: [";
/// See [`MISSING_PARAMETERS_PREFIX`].
const MISSING_PARAMETERS_SUFFIX: &str = "]";
/// See [`MISSING_PARAMETERS_PREFIX`].
const MISSING_PARAMETERS_SEPARATOR: &str = ", ";

/// The sentence this service states for `parameters`.
fn missing_parameters_message(parameters: &[&str]) -> String {
    format!(
        "{MISSING_PARAMETERS_PREFIX}{}{MISSING_PARAMETERS_SUFFIX}",
        parameters.join(MISSING_PARAMETERS_SEPARATOR)
    )
}

/// The candidate operation this request addresses, as its input schema.
fn addressed(req: &RtRequest) -> Option<&'static Schema> {
    ROUTES_WITH_REQUIRED_QUERY
        .iter()
        .find(|schema| ::service_common::addresses_modeled_http_route(req, schema))
        .copied()
}

/// The `@httpQuery` names of `schema`'s query-bound members, in the order the model
/// declares them.
fn query_parameters(schema: &Schema) -> Vec<&str> {
    schema
        .members()
        .iter()
        .filter_map(|member| member.http_query().map(|query| query.value()))
        .collect()
}

/// Whether `req` carries `parameter` in its query string, by name: the framework's route
/// lookup reads a required binding by name alone, so a parameter present with no value at
/// all is carried.
fn carries(req: &RtRequest, parameter: &str) -> bool {
    let Some(query) = req.uri().split('?').nth(1) else {
        return false;
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .any(|pair| pair.split('=').next() == Some(parameter))
}

/// Every query parameter the route `schema` publishes that `req` does not carry — the ones
/// the framework's own lookup is withholding this request's route for, since every
/// query-bound member of such a route is `@required` ([`ROUTES_WITH_REQUIRED_QUERY`]). In
/// the order the model declares the members they are bound to, and empty for a request that
/// carries all of them.
fn absent_required_parameters<'schema>(
    schema: &'schema Schema,
    req: &RtRequest,
) -> Vec<&'schema str> {
    query_parameters(schema)
        .into_iter()
        .filter(|parameter| !carries(req, parameter))
        .collect()
}

/// The refusal a request that omits a required query parameter earns, or `None` when it
/// omits none — which leaves it to the answer a request naming no operation earns.
///
/// The status and the envelope stay with the framework's refusal channel, which owns them:
/// a refused request is a 400 rendered in the envelope of the protocol `req` is served in,
/// and the exception it names reaches the body's `code` member through
/// [`super::error_code`], exactly as every other failure of this service does. The violation
/// list is empty because nothing of the request was refused by the boundary — the route was
/// withheld before it ran — and the sentence names the parameters either way.
pub fn refusal_response(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let schema = addressed(req)?;
    let absent = absent_required_parameters(schema, req);
    if absent.is_empty() {
        return None;
    }
    Some(super::error_code::with_error_code(
        svc.definition().refusal_response(
            ProtocolError::Invalid(Vec::new()),
            Some(Refused {
                code: BAD_REQUEST_EXCEPTION.to_string(),
                message: missing_parameters_message(&absent),
            }),
            req,
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request to `method` `uri` carrying no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(::aws_smithy_types::body::SdkBody::empty());
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// RULE: a route is read off the model, so exactly the method and the path shape an
    /// `@http` trait binds are addressed — the label it carries, whatever the query string,
    /// and no other method, depth or path.
    #[test]
    fn only_the_modelled_method_and_path_of_the_route_are_addressed() {
        let arn = "arn%3Aaws%3Ainternetmonitor%3Aus-east-1%3A000000000000%3Amonitor%2Fprobe";
        // (case, method, uri, whether the route this layer covers is addressed)
        for (case, method, uri, expected) in [
            ("the route with no query string", "DELETE", format!("/tags/{arn}"), true),
            (
                "the route with its parameter",
                "DELETE",
                format!("/tags/{arn}?tagKeys=Env"),
                true,
            ),
            (
                "an absolute-form request target, which is the form an AWS SDK sends",
                "DELETE",
                format!("https://localhost:9297/tags/{arn}"),
                true,
            ),
            ("the same path read rather than deleted", "GET", format!("/tags/{arn}"), false),
            ("the same path tagged", "POST", format!("/tags/{arn}"), false),
            ("the collection itself", "DELETE", "/tags".to_string(), false),
            ("one segment deeper", "DELETE", format!("/tags/{arn}/keys"), false),
            (
                "another route of this model",
                "DELETE",
                "/v20210603/Monitors/probe".to_string(),
                false,
            ),
        ] {
            let addressed = addressed(&request(method, &uri)).is_some();
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected addressed={expected}, got {addressed}"
            );
        }
    }

    /// RULE: the sentence states the absent parameters by the names the model binds them
    /// to, between its fixed frame.
    #[test]
    fn the_sentence_names_every_absent_parameter() {
        for (case, parameters, expected) in [
            ("one parameter", vec!["tagKeys"], "Missing required request parameters: [tagKeys]"),
            (
                "two parameters",
                vec!["tagKeys", "scope"],
                "Missing required request parameters: [tagKeys, scope]",
            ),
        ] {
            let actual = missing_parameters_message(&parameters);
            assert_eq!(actual, expected, "case {case:?}: got {actual:?}");
        }
    }

    /// RULE: the parameter names come off the model, so the route this layer covers names
    /// exactly the query-bound members its input schema declares.
    #[test]
    fn the_parameters_of_the_route_come_off_the_model() {
        let actual = query_parameters(crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA);
        assert_eq!(
            actual,
            vec!["tagKeys"],
            "expected the modelled query binding of UntagResource, got {actual:?}"
        );
    }
}
