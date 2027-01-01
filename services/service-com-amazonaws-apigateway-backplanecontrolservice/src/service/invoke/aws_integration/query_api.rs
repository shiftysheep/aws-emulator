// SPDX-License-Identifier: CC0-1.0

//! The `AWS` integration whose `uri` names an AWS QUERY api: how a method request becomes one
//! action of such an api, made in process.
//!
//! `Integration$uri` gives the form the action is named in —
//! `arn:aws:apigateway:{region}:{subdomain.service|service}:path|action/{service_api}` — and an
//! AWS QUERY api (`awsQuery`) takes its action in an `Action` field and that action's inputs in
//! the other fields of an `application/x-www-form-urlencoded` body. So the `action` form names
//! the operation and the integration request carries its fields, read from the three places an
//! `AWS` integration puts them through the one reading of that wire form this module holds
//! ([`super::query_form`]).
//!
//! ONE RULE over the wire facts each such api's own model publishes ([`QueryApi`]), rather than
//! a reading per service: an api is served by stating its facts and nothing else, exactly as a
//! JSON-RPC api is ([`super::json_rpc`]). What those facts are — the subdomain that names it,
//! the api version its requests state, the XML namespace its documents carry, the namespace its
//! IAM actions are published under and whether its endpoint is partition-global — is all a call
//! needs.
//!
//! WHICH call a `uri` names is this module's own:
//!
//! * the ACTION is the `action` form's own name, else the `Action` field the integration
//!   request carries;
//! * the `path` form addresses the service's own REST path, and a query api publishes NONE —
//!   every action of it is reached at the root — so that form names the root and nothing under
//!   it, and a `uri` naming a path under it is a configuration this stage cannot serve.
//!
//! The call is then made as that api's own wire form carries it: the fields this request named,
//! written back out as a form body beside the `Action` and the api `Version`, posted to the
//! service's root THROUGH THE EMULATOR this service runs within, over the in-process transport
//! `OperationContext::callback` hands a handler ([`super::answered_in_process`]). Nothing is
//! invented and no connection is opened, and the fields travel exactly as the integration
//! request spelled them. What the method response carries is what the api answered in process —
//! its status, its media type and its bytes, refusals included — for the integration response to
//! map, so neither the document of a success nor the envelope of a refusal is written here.
//!
//! Which ACTIONS are performed is therefore not a list this module keeps: an action the `uri` or
//! the integration request names is the call that is made, and an action the api does not
//! publish is refused BY IT, in its own words.
//!
//! Who the call is made as — the role `Integration$credentials` names — and what a role that may
//! not make it earns is the one rule the parent module states for every `AWS` integration; this
//! module names only the action it is authorized as ([`Call::iam_action`]), the resource it is
//! authorized on ([`Call::resource_arn`]) and the refusal ([`access_denied`]).
//!
//! WHICH SERIALIZATION the answer comes back in is the one the call asked for
//! ([`super::query_form::asked_serialization`]), the reading the sibling query-api readers take
//! ([`super::sns`], [`super::sqs`]): such an api answers its documents as its own XML or, for a
//! call that asks for `application/json`, as the same envelope in JSON — so a refusal this
//! module words itself is stated in the serialization the call asked for too.

use std::collections::BTreeMap;

use ::smithy_server_runtime::OperationContext;

use crate::ops::types::GetIntegrationOutput;

use super::super::{MethodRequest, UnservedIntegration};
use super::query_form;
use super::{
    named_service, query_error_answer, query_json_error_answer, substituted, unanswered, Answered,
    ACCESS_DENIED_CODE, ACCESS_DENIED_STATUS, ACTION_FORM_PREFIX, APIGATEWAY_VENDOR,
    PATH_FORM_PREFIX, QUERY_JSON_CONTENT_TYPE, QUERY_XML_CONTENT_TYPE, SENDER_FAULT,
};

/// The wire facts of ONE AWS QUERY api an `AWS` integration can address, each read from that
/// service's own model. Nothing else about a service is needed to place a call against it,
/// which is what lets one rule serve them all.
#[derive(Debug)]
pub(super) struct QueryApi {
    /// The service field of the integration ARN that names this api, which is also the name
    /// its calls are signed with (a model's `sigv4Name`).
    pub(super) subdomain: &'static str,
    /// What the service is called in the sentence an integration that reached no answer
    /// carries.
    pub(super) service_name: &'static str,
    /// The version of the api a query request names itself against, which every `awsQuery`
    /// request carries: the service's own model version.
    pub(super) api_version: &'static str,
    /// The XML namespace the api answers its documents under (a model's `xmlNamespace`).
    pub(super) xml_namespace: &'static str,
    /// The namespace the api's IAM actions are published under (a model's `arnNamespace`),
    /// which an identity-based policy names them by.
    pub(super) action_namespace: &'static str,
    /// Whether the api's endpoint is PARTITION-GLOBAL — one host for the whole partition,
    /// carrying no Region label — which is what an api whose resources are global publishes.
    pub(super) global_endpoint: bool,
}

impl QueryApi {
    /// The host one call of this api is made at: the partition-global endpoint for an api that
    /// publishes one, and the Regional endpoint of `region` otherwise.
    fn host(&self, region: &str) -> String {
        match self.global_endpoint {
            true => format!("{}.amazonaws.com", self.subdomain),
            false => format!("{}.{region}.amazonaws.com", self.subdomain),
        }
    }
}

/// Every AWS QUERY api this data plane places an `AWS` integration's call against. The service
/// field of the integration ARN picks one of them, so serving another such api is one more
/// entry here and nothing else.
const SERVED: &[&QueryApi] = &[&super::identity_management::API];

/// The media type a query api's request body carries.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// The media-type header as the execution log states it: a header name is case-insensitive on
/// the wire, and the log reports the spelling the header is published under.
const CONTENT_TYPE_HEADER_NAME: &str = "Content-Type";

/// The header an integration request ASKS to be answered in one serialization or another; see
/// [`super::query_form::asked_serialization`].
const ACCEPT_HEADER_NAME: &str = "Accept";

/// The field that names the action, which is how a query api carries one.
const ACTION_PARAMETER: &str = "Action";

/// The field that names the api version.
const VERSION_PARAMETER: &str = "Version";

/// The resource an access request names for a call this plane does not resolve a single
/// resource of: such an api addresses its resource through the action's OWN input member, which
/// differs per action, so the ARN asked about is the account-wide wildcard and the call reports
/// that it names no resource of its own ([`Call::names_its_resource`]).
const ANY_RESOURCE: &str = "*";

/// One call of a query api an `AWS` integration addresses: the api, the action, the fields the
/// action's inputs travel in and the serialization the answer is asked for in.
#[derive(Debug)]
pub(super) struct Call {
    /// The api the call is placed against.
    api: &'static QueryApi,
    /// The Region the integration ARN names, or the api's own when it names none.
    region: String,
    /// The action the call names, by the operation's own name.
    action: String,
    /// The fields of the integration request, by name: every parameter of the query form this
    /// call carries, whichever of the three places it came from.
    parameters: BTreeMap<String, String>,
    /// The serialization the api is asked to answer in; see
    /// [`super::query_form::asked_serialization`].
    accept: Option<String>,
}

impl Call {
    /// The Region of the service endpoint the call is made at.
    pub(super) fn region(&self) -> &str {
        &self.region
    }

    /// The IAM action a call of it is authorized by: `{namespace}:{Action}`, the action the
    /// request names under the namespace that service publishes its actions in.
    pub(super) fn iam_action(&self) -> String {
        format!("{}:{}", self.api.action_namespace, self.action)
    }

    /// The ARN of the resource the call addresses, which is what an identity-based policy
    /// grants that action on.
    ///
    /// A query api names its resource in the action's own input member — a role name, a user
    /// name, a policy ARN — so WHICH member that is is a fact of the action rather than of the
    /// protocol: the access request is therefore over every resource of the account
    /// ([`ANY_RESOURCE`]), and the call reports that it names no resource of its own, which is
    /// what makes the parent's decision turn on whether the role's policies allow the ACTION at
    /// all rather than on an ARN this plane guessed ([`super::authorization`]).
    pub(super) fn resource_arn(&self) -> String {
        ANY_RESOURCE.to_string()
    }

    /// Whether the call's own request NAMES the resource it addresses, which it does not; see
    /// [`Self::resource_arn`].
    pub(super) fn names_its_resource(&self) -> bool {
        false
    }

    /// The INTEGRATION REQUEST this call carries, which is what the stage's execution log
    /// reports as the integration request after transformations
    /// ([`super::super::stage_logs`]): the fields it named written out as the
    /// `application/x-www-form-urlencoded` body this api's requests carry them in.
    pub(super) fn sent(&self) -> Vec<u8> {
        query_form::form_body(&self.parameters)
    }

    /// The headers that request carries that THIS PLANE sets: the media type a query api's
    /// requests travel under, and the serialization the call asks to be answered in where the
    /// configuration maps one. The credential it is signed with is not among them — a log
    /// carries no credential.
    pub(super) fn sent_headers(&self) -> Vec<(String, String)> {
        let mut headers = vec![(
            CONTENT_TYPE_HEADER_NAME.to_string(),
            FORM_CONTENT_TYPE.to_string(),
        )];
        if let Some(accept) = &self.accept {
            headers.push((ACCEPT_HEADER_NAME.to_string(), accept.clone()));
        }
        headers
    }

    /// Whether the integration asked the api for the JSON serialization of its envelope, which
    /// is the one reading of that ask ([`::service_common::negotiated_json_document`]).
    fn asked_for_json(&self) -> bool {
        self.accept
            .as_deref()
            .is_some_and(::service_common::negotiated_json_document::value_asks_for_json)
    }

    /// The media type an answer of this call is reported under when the api declared none: the
    /// serialization it answers such a request in.
    fn answered_serialization(&self) -> &'static str {
        match self.asked_for_json() {
            true => QUERY_JSON_CONTENT_TYPE,
            false => QUERY_XML_CONTENT_TYPE,
        }
    }
}

/// What the api answers a call the integration's role may not make: HTTP 403 with the
/// `AccessDenied` code, in the `ErrorResponse` envelope a query api answers a failure in,
/// carrying the sentence IAM words an unauthorized call with — the principal the call would
/// have been made as, the action it asked for and the clause closing an implicit deny, through
/// the tree's one formatter for that sentence
/// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]).
///
/// `principal` is the identity the call would have been made as: a session of the role the
/// integration names ([`super::acting_principal`]).
pub(super) fn access_denied(call: &Call, principal: &str) -> Answered {
    let action = call.iam_action();
    let message = ::service_common::iam_authorization::not_authorized_by_identity_policy(
        principal,
        &action,
        &call.resource_arn(),
        &::service_common::iam_authorization::no_identity_policy_allows(&action),
    );
    // The envelope itself is this plane's one writer PER SERIALIZATION of that protocol; what
    // this module adds is the namespace the api answers its XML documents under and the class.
    if call.asked_for_json() {
        return query_json_error_answer(ACCESS_DENIED_STATUS, ACCESS_DENIED_CODE, &message);
    }
    query_error_answer(
        ACCESS_DENIED_STATUS,
        Some(call.api.xml_namespace),
        SENDER_FAULT,
        ACCESS_DENIED_CODE,
        &message,
    )
}

/// What `integration`'s `uri` addresses when it names an action of one of the query apis
/// [`SERVED`] holds:
///
/// * `None` when the `uri` names none of them, which leaves it to another reader;
/// * `Some(Err(…))` when it DOES name one and this call cannot be placed against it, which is a
///   configuration this stage cannot serve;
/// * `Some(Ok(call))` for the call to make.
pub(super) fn addressed(
    integration: &GetIntegrationOutput,
    default_region: &str,
    call: &MethodRequest,
) -> Option<Result<Call, UnservedIntegration>> {
    let uri = integration.uri.as_deref()?;
    let arn = ::service_common::arn::parse(uri)?;
    if arn.vendor != APIGATEWAY_VENDOR {
        return None;
    }
    let service = named_service(arn.account);
    let api = SERVED
        .iter()
        .find(|api| service.eq_ignore_ascii_case(api.subdomain))?;
    Some(resolved(api, integration, &arn, default_region, call))
}

/// The call the integration ARN `arn` and the integration request together name.
fn resolved(
    api: &'static QueryApi,
    integration: &GetIntegrationOutput,
    arn: &::service_common::arn::Arn<'_>,
    default_region: &str,
    call: &MethodRequest,
) -> Result<Call, UnservedIntegration> {
    let region = match arn.region.is_empty() {
        true => default_region,
        false => arn.region,
    };
    let resource =
        substituted(arn.resource, integration, &call.inputs).map_err(|reason| unanswered(&reason))?;
    let service_name = api.service_name;
    // The PATH form names the service's own REST path, and a query api publishes none: every
    // action of it is reached at the root, so the form addresses that root and nothing under
    // it.
    let named_root = match resource.strip_prefix(PATH_FORM_PREFIX) {
        Some(path) => {
            if !path.trim_matches('/').is_empty() {
                return Err(unanswered(&format!(
                    "the integration's uri addresses the {service_name} path form at {path:?}, \
                     and that api publishes no resource path: every action of it is reached at \
                     the service's root"
                )));
            }
            true
        }
        None => false,
    };
    let (named_action, fixed) = match resource.strip_prefix(ACTION_FORM_PREFIX) {
        Some(named) => match named.split_once('&') {
            Some((name, pairs)) => (Some(name.to_string()), pairs),
            None => (Some(named.to_string()), ""),
        },
        None => (None, ""),
    };
    if !named_root && named_action.is_none() {
        return Err(unanswered(&format!(
            "the integration's uri addresses neither the path nor the action form of a \
             {service_name} call"
        )));
    }
    // The places an `AWS` integration carries the fields of a query api's request, in the
    // order a later one overrides an earlier ([`query_form`]).
    let query_form::CarriedRequest { parameters, stated } =
        query_form::carried_parameters(integration, call, fixed)?;

    let action = named_action
        .or_else(|| parameters.get(ACTION_PARAMETER).cloned())
        .ok_or_else(|| {
            unanswered(&format!(
                "the integration's uri names no {service_name} action and its integration \
                 request carries no Action field, so it names no call"
            ))
        })?;
    // The action travels in the request as the api's own wire form names one, so a value that
    // is no action name at all places no call rather than being sent as a field.
    if action.is_empty() || !action.chars().all(char::is_alphanumeric) {
        return Err(unanswered(&format!(
            "the integration request names {action:?}, which is no {service_name} action"
        )));
    }
    Ok(Call {
        api,
        region: region.to_string(),
        action,
        parameters,
        accept: query_form::asked_serialization(integration, call, &stated),
    })
}

/// Make the call `query` addresses against its api, in process, and report what it answered.
///
/// The request is the one that api takes: the fields this call named written back out as the
/// `application/x-www-form-urlencoded` body a query request carries, beside the `Action` it
/// names and the api `Version` every such request states, posted to the service's root. A field
/// the integration request already carries for either of those stands, because the
/// configuration names the call and this adds only what it left unstated.
///
/// `Err` only where there is no answer FROM THE SERVICE to report at all; every answer the
/// service DID give, refusals included, is reported as [`Answered`] and mapped.
pub(super) async fn answered(
    ctx: &OperationContext<'_>,
    query: &Call,
) -> Result<Answered, UnservedIntegration> {
    let mut fields = query.parameters.clone();
    fields.insert(ACTION_PARAMETER.to_string(), query.action.clone());
    fields
        .entry(VERSION_PARAMETER.to_string())
        .or_insert_with(|| query.api.api_version.to_string());
    let host = query.api.host(&query.region);
    let built = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header(::http::header::HOST, &host)
        .header(::http::header::CONTENT_TYPE, FORM_CONTENT_TYPE);
    let built = match &query.accept {
        Some(accept) => built.header(::http::header::ACCEPT, accept),
        None => built,
    };
    let built = built.body(query_form::form_body(&fields));
    let service_name = query.api.service_name;
    let request = built.map_err(|error| {
        ::tracing::warn!(%error, service_name, "the integration's query api call does not render \
                                               an HTTP request");
        unanswered(&format!(
            "the integration's uri does not render a request to {service_name}, so no call was \
             made"
        ))
    })?;
    super::answered_in_process(
        ctx,
        request,
        query.api.subdomain,
        &query.region,
        service_name,
        Some(query.answered_serialization()),
    )
    .await
}

#[cfg(test)]
mod tests {
    //! What an integration `uri` addresses over a query api, which needs neither a backend nor
    //! a role to decide.

    use super::*;

    /// An integration of the `AWS` type with `uri` and one request template rendering the form
    /// `fields`.
    fn integration(uri: &str, fields: &str) -> GetIntegrationOutput {
        GetIntegrationOutput {
            r#type: Some(super::super::AWS_SERVICE_INTEGRATION_TYPE.to_string()),
            http_method: Some("POST".to_string()),
            uri: Some(uri.to_string()),
            request_templates: Some(
                [("application/json".to_string(), fields.to_string())]
                    .into_iter()
                    .collect(),
            ),
            ..GetIntegrationOutput::default()
        }
    }

    /// One method request carrying no values of its own.
    fn call() -> MethodRequest {
        MethodRequest::simulated(
            None,
            None,
            super::super::super::mapping_template::TemplateInputs::default(),
            super::super::super::lambda_proxy::ProxyInputs::default(),
        )
    }

    /// RULE: a `uri` whose service field names a query api [`SERVED`] holds addresses the
    /// action its `action` form names, or the one its integration request's `Action` field
    /// carries — and the call is authorized by that action under the api's own namespace.
    #[test]
    fn the_uri_and_the_request_name_the_action_a_query_api_call_makes() {
        // Rows differ along where the action comes from, which spelling of the service field
        // the `uri` carries, and whether the `uri` fixes fields of its own.
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "the action form naming the action",
                "arn:aws:apigateway:us-west-2:iam:action/GetRole",
                "",
                "iam:GetRole",
            ),
            (
                "the action form fixing a field beside the action",
                "arn:aws:apigateway:us-west-2:iam:action/GetRole&RoleName=reader",
                "",
                "iam:GetRole",
            ),
            (
                "the service field in another case",
                "arn:aws:apigateway:us-west-2:IAM:action/ListRoles",
                "",
                "iam:ListRoles",
            ),
            (
                "the path form, with the request naming the action",
                "arn:aws:apigateway:us-west-2:iam:path//",
                "Action=GetUser",
                "iam:GetUser",
            ),
        ];
        for (case, uri, fields, expected) in rows {
            let read = addressed(&integration(uri, fields), "us-east-1", &call())
                .unwrap_or_else(|| panic!("case {case:?}: the uri names a query api call"));
            let placed = read
                .as_ref()
                .unwrap_or_else(|error| panic!("case {case:?}: unplaced: {error:?}"));
            assert_eq!(
                placed.iam_action(),
                *expected,
                "case {case:?}: expected the call to be authorized by {expected}, got {:?}",
                placed.iam_action()
            );
            // Every such call is made at the api's own endpoint and carries the fields of the
            // query form, which is what the execution log reports.
            assert!(
                placed.sent_headers().iter().any(|(name, value)| name
                    == CONTENT_TYPE_HEADER_NAME
                    && value == FORM_CONTENT_TYPE),
                "case {case:?}: expected the query form's media type, got {:?}",
                placed.sent_headers()
            );
        }
    }

    /// RULE: a `uri` naming no api this module serves is left to another reader, and one that
    /// names a served api but no call it can place is a configuration this stage cannot serve.
    #[test]
    fn a_uri_that_places_no_query_call_is_read_as_such() {
        // Rows differ along WHY: another service's subdomain, another vendor, no ARN at all.
        for (case, uri) in [
            (
                "another service's action",
                "arn:aws:apigateway:us-west-2:dynamodb:action/PutItem",
            ),
            (
                "an ARN of another vendor",
                "arn:aws:iam::123456789012:role/reader",
            ),
            ("a formed URL rather than an ARN", "https://example.test/x"),
        ] {
            let read = addressed(&integration(uri, ""), "us-east-1", &call());
            assert!(
                read.is_none(),
                "case {case:?}: expected the uri to name no query api call, got {read:?}"
            );
        }
        // Rows that DO name one and still place no call.
        for (case, uri, fields) in [
            (
                "a path under the service root, which the api publishes none of",
                "arn:aws:apigateway:us-west-2:iam:path/roles/reader",
                "",
            ),
            (
                "neither form at all",
                "arn:aws:apigateway:us-west-2:iam:roles",
                "",
            ),
            (
                "the path form with no action named anywhere",
                "arn:aws:apigateway:us-west-2:iam:path/",
                "",
            ),
            (
                "an action that is no action name",
                "arn:aws:apigateway:us-west-2:iam:action/Get Role",
                "",
            ),
        ] {
            let read = addressed(&integration(uri, fields), "us-east-1", &call())
                .unwrap_or_else(|| panic!("case {case:?}: the uri names a query api"));
            assert!(
                read.is_err(),
                "case {case:?}: expected a configuration this stage cannot serve, got {read:?}"
            );
        }
    }
}
