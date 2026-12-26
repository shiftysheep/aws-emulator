// SPDX-License-Identifier: CC0-1.0

//! What a custom connector PUBLISHES about itself, and how a registration learns it.
//!
//! # The rule this module implements
//!
//! A custom connector IS the Lambda function the caller deployed it as — "before you can
//! register the connector, you must deploy the associated AWS lambda function in your account"
//! (`smithy_query(query="doc", shape="RegisterConnector")`) — and the members of a connector's
//! record that describe the CONNECTOR rather than the registration are not stated by the
//! register call at all: its name, its owner, its version, the connection modes it supports,
//! the data transfer types it moves, the API versions it publishes, the credentials it takes
//! and the runtime settings it needs are what the connector's own function answers when
//! AppFlow asks it for the connector's configuration while registering it. AppFlow RETAINS
//! that answer on the registration, so every later read of the connector reports it: the
//! listings from the stored detail (`ListConnectors`, `DescribeConnectors`) and
//! `DescribeConnector` from the configuration projected from the registration
//! ([`super::registered_connector_configuration`]).
//!
//! The ask is one invocation of the connector's own function, made the way this service makes
//! every call into the emulator — the AWS SDK over the in-process callback, at the endpoint of
//! the function's own Region ([`super::lambda_client`]) — and the answer is read by THIS
//! service's own codec for the very shape the connector answers with, the modelled
//! `ConnectorConfiguration`: no member of it is read by hand here, and a member the connector
//! states that the shape does not declare is skipped rather than guessed at.
//!
//! Three answers are possible, and each is a different outcome for the registration
//! ([`ConnectorPublication`]):
//!
//! * the connector PUBLISHED its configuration, which is recorded onto the registration
//!   ([`ConnectorPublication::record_onto`]);
//! * the connector answered that it could NOT serve the ask — it reported a failure instead of
//!   a configuration, or its handler raised — so there is nothing to register the connector
//!   with, and the caller is told what the connector answered, as the connector-endpoint
//!   failure it is;
//! * nothing answered at all — no Lambda is mounted beside this service, or the function's
//!   package is not one that can be run — so nothing is known about the connector and nothing
//!   is recorded, and the registration is still made from what the request stated. A refusal
//!   has to be grounded in what the connector ANSWERED rather than in what this emulator
//!   failed to ask, which is the same stance [`super::lambda_function_is_absent`] takes.

use ::aws_smithy_schema_server::DeserializableStruct;

use crate::ops::types::{
    AuthenticationConfig, ConnectorConfiguration, ConnectorRuntimeSetting, ConnectorDetail,
};

/// The member of the request that names WHICH ask of the connector contract AppFlow is making,
/// and the ask that reads the connector's own configuration — the one a registration makes.
const REQUEST_TYPE_MEMBER: &str = "type";
/// See [`REQUEST_TYPE_MEMBER`].
const CONFIGURATION_REQUEST_TYPE: &str = "describeConnectorConfiguration";

/// The member that names the language the connector words what it publishes in, and the value
/// a call that asks for no particular one carries.
const LOCALE_MEMBER: &str = "locale";
/// See [`LOCALE_MEMBER`].
const DEFAULT_LOCALE: &str = "en-US";

/// The member of the connector's answer that states WHETHER it served the ask.
const SERVED_MEMBER: &str = "isSuccess";

/// The member of the connector's answer that carries what went wrong when it did not serve the
/// ask, and the two members of that one AppFlow quotes.
const ERROR_DETAILS_MEMBER: &str = "errorDetails";
/// See [`ERROR_DETAILS_MEMBER`].
const ERROR_MESSAGE_MEMBER: &str = "errorMessage";
/// See [`ERROR_DETAILS_MEMBER`].
const ERROR_CODE_MEMBER: &str = "errorCode";
/// The member a raised handler's error document names the class of the exception in, beside
/// the message every runtime's document carries ([`ERROR_MESSAGE_MEMBER`]).
const ERROR_TYPE_MEMBER: &str = "errorType";

/// What is quoted for a failure the connector reported with nothing said about it: the answer
/// carried neither a message nor a code, so what AppFlow can state is that the connector
/// refused the ask.
const NO_REPORTED_DETAIL: &str = "the connector did not serve the configuration request";

/// How AppFlow joins the code the connector classified its failure under to the message it
/// worded for it, inside the detail it quotes ([`reported_detail`]).
///
/// FIXED text, down to the comma that opens it and the space after the colon; the code itself
/// is the connector's own, and the clause is closed by a period.
const ERROR_CODE_CLAUSE: &str = ", ErrorCode: ";

/// What the connector's provisioning Lambda answered when AppFlow asked it, while registering
/// the connector, for the connector's own configuration.
#[derive(Debug, Clone)]
pub enum ConnectorPublication {
    /// The connector published its configuration. Boxed because the modelled shape is far
    /// larger than the other two answers, which would otherwise size every value of this type.
    Published(Box<ConnectorConfiguration>),
    /// The connector answered that it could not serve the ask, carrying the message AppFlow
    /// words for what it answered ([`connector_configuration_failed`]).
    Failed(String),
    /// Nothing answered: the ask never reached a connector that could run, so nothing is known
    /// about the connector.
    NotAnswered,
}

impl ConnectorPublication {
    /// Record onto a registration's detail and contract what the connector published about
    /// ITSELF, leaving everything the REGISTER call stated as it is.
    ///
    /// Only the members that describe the connector are taken: its name, owner and version,
    /// the connection modes it supports and the data transfer types it moves, which the
    /// detail every listing reports holds, plus the API versions it publishes, the
    /// credentials it takes and the runtime settings it needs, which only the configuration a
    /// read projects reports ([`PublishedConnectorContract`]). The description, the
    /// provisioning type and the provisioning configuration are the REGISTRATION's own — "a
    /// description about the connector that's being registered" — and the label, the instant
    /// and the principal are what AppFlow recorded of the call, so none of them is overwritten
    /// by what the connector answers. `applicationType` is reported by no member of the shape
    /// the connector answers with, so a registration learns none.
    ///
    /// Anything but [`ConnectorPublication::Published`] records nothing: a connector that
    /// published nothing leaves these members unset rather than filled with values nothing
    /// published.
    pub fn record_onto(
        &self,
        detail: &mut ConnectorDetail,
        contract: &mut PublishedConnectorContract,
    ) {
        let Self::Published(published) = self else {
            return;
        };
        detail.connector_name = published.connector_name.clone();
        detail.connector_owner = published.connector_owner.clone();
        detail.connector_version = published.connector_version.clone();
        detail.connector_modes = published.connector_modes.clone();
        detail.supported_data_transfer_types = published.supported_data_transfer_types.clone();
        *contract = PublishedConnectorContract {
            supported_api_versions: published.supported_api_versions.clone(),
            authentication_config: published.authentication_config.clone(),
            connector_runtime_settings: published.connector_runtime_settings.clone(),
        };
    }
}

/// What a connector publishes that only the CONFIGURATION a read projects reports, so the
/// modelled `ConnectorDetail` the listings report has no member for it.
///
/// Held beside the detail on the registration ([`super::ConnectorRegistration`]) rather than
/// recomputed, because none of it is derivable from anything the account holds: it is what the
/// connector itself answered.
#[derive(Debug, Clone, Default)]
pub struct PublishedConnectorContract {
    /// "A list of API versions that are supported by the connector"
    /// (`smithy_query(query="doc", shape="ConnectorConfiguration",
    /// member="supportedApiVersions")`), which is also what decides whether a caller has to
    /// pin one ([`super::registered_connector_configuration`]).
    pub supported_api_versions: Option<Vec<String>>,
    /// "The authentication config required for the connector" — what a connector profile of
    /// this connector has to present.
    pub authentication_config: Option<AuthenticationConfig>,
    /// "The required connector runtime settings" — what a connector profile of this connector
    /// has to state beside its credentials.
    pub connector_runtime_settings: Option<Vec<ConnectorRuntimeSetting>>,
}

/// The sentence AppFlow words when the connector's own function answered the configuration ask
/// with a failure rather than with a configuration.
///
/// The same envelope the answer Lambda gives for a function that is not there is wrapped in
/// ([`super::connector_lambda_not_found`]): the connector-communication opening every failure
/// the CONNECTOR answered opens with ([`super::connector_communication_failure`]), then the
/// connector the ask was put to — named with the label the request registered it under, down
/// to the two spaces AppFlow leaves before it — and then what that connector answered. The
/// detail is quoted from the answer itself and never from the request.
#[must_use]
pub fn connector_configuration_failed(connector_label: &str, detail: &str) -> String {
    super::connector_communication_failure(&format!(
        "The request failed because the service  {connector_label} returned the following \
         error: Details: {detail}"
    ))
}

/// Ask the connector deployed at `lambda_arn` for the configuration it publishes about itself.
pub async fn published_connector_configuration(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    connector_label: &str,
    lambda_arn: &str,
) -> ConnectorPublication {
    let request = ::serde_json::json!({
        REQUEST_TYPE_MEMBER: CONFIGURATION_REQUEST_TYPE,
        LOCALE_MEMBER: DEFAULT_LOCALE,
    });
    // `FunctionName` takes the full ARN, which is what the registration carries.
    let answer = super::lambda_client(ctx, lambda_arn)
        .invoke()
        .function_name(lambda_arn)
        .payload(::aws_sdk_lambda::primitives::Blob::new(
            request.to_string().into_bytes(),
        ))
        .send()
        .await;
    let answered = match answer {
        Ok(answered) => answered,
        Err(error) => {
            ::tracing::warn!(
                %lambda_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the connector's own Lambda could not be asked for its configuration"
            );
            return ConnectorPublication::NotAnswered;
        }
    };
    let payload = answered
        .payload()
        .map(|payload| payload.as_ref().to_vec())
        .unwrap_or_default();
    // A run whose handler RAISED produced no configuration at all: what the connector answered
    // is the error document that run left, which is what the caller is told.
    if answered.function_error().is_some() {
        return ConnectorPublication::Failed(connector_configuration_failed(
            connector_label,
            &reported_detail(&payload),
        ));
    }
    read_publication(connector_label, &payload)
}

/// What the connector answered, read out of the payload its run returned.
fn read_publication(connector_label: &str, payload: &[u8]) -> ConnectorPublication {
    let Ok(reported) = ::serde_json::from_slice::<::serde_json::Value>(payload) else {
        ::tracing::warn!("the connector answered the configuration ask with no JSON document");
        return ConnectorPublication::NotAnswered;
    };
    let Some(reported) = reported.as_object() else {
        ::tracing::warn!("the connector answered the configuration ask with no configuration");
        return ConnectorPublication::NotAnswered;
    };

    // The connector states WHETHER it served the ask beside what it published, so an answer
    // that says it did not — or that carries what went wrong instead of saying either way — is
    // a failure however much else it carries.
    let served = reported.get(SERVED_MEMBER).and_then(::serde_json::Value::as_bool);
    let reported_a_failure = reported
        .get(ERROR_DETAILS_MEMBER)
        .is_some_and(|details| !details.is_null());
    if served == Some(false) || (served != Some(true) && reported_a_failure) {
        return ConnectorPublication::Failed(connector_configuration_failed(
            connector_label,
            &reported_detail(payload),
        ));
    }

    // What the connector published is the modelled shape it publishes it as, so it is read by
    // this service's own codec for that shape rather than member by member here.
    match ConnectorConfiguration::deserialize(
        &mut ::aws_smithy_schema_server::json::JsonShapeDeserializer::new(payload),
    ) {
        Ok(published) => ConnectorPublication::Published(Box::new(published)),
        Err(error) => {
            ::tracing::warn!(
                %error,
                "the configuration the connector published could not be read as one"
            );
            ConnectorPublication::NotAnswered
        }
    }
}

/// What a failing answer says about itself, as AppFlow quotes it.
///
/// The connector reports a failure as the details of it — the message it worded and the code
/// it classified it under — and a raised handler reports the error document its runtime wrote,
/// whose members are the same message and the class of the exception. Either is read where it
/// is stated: inside the details member for a connector that answered, at the top level for a
/// document a raised run left. An answer that carries neither says nothing about itself, so
/// what is quoted is that the ask was not served ([`NO_REPORTED_DETAIL`]).
///
/// The two are joined the way AppFlow joins them: the message, then the fixed
/// [`ERROR_CODE_CLAUSE`] carrying the code the connector classified the failure under, and the
/// period that closes the clause. An answer that classified its failure under no code at all
/// has no clause to close, so what is quoted is the message alone.
fn reported_detail(payload: &[u8]) -> String {
    let Ok(reported) = ::serde_json::from_slice::<::serde_json::Value>(payload) else {
        return NO_REPORTED_DETAIL.to_string();
    };
    let details = reported.get(ERROR_DETAILS_MEMBER).unwrap_or(&reported);
    let stated = |member: &str| {
        details
            .get(member)
            .and_then(::serde_json::Value::as_str)
            .filter(|stated| !stated.is_empty())
            .map(str::to_string)
    };
    match (
        stated(ERROR_MESSAGE_MEMBER),
        stated(ERROR_CODE_MEMBER).or_else(|| stated(ERROR_TYPE_MEMBER)),
    ) {
        (Some(message), Some(code)) => format!("{message}{ERROR_CODE_CLAUSE}{code}."),
        (Some(message), None) => message,
        (None, Some(code)) => format!("{NO_REPORTED_DETAIL}{ERROR_CODE_CLAUSE}{code}."),
        (None, None) => NO_REPORTED_DETAIL.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connector's answer, read as what it is: a published configuration, a reported failure,
    /// or nothing at all. The rows differ along what the rule generalises over — how the answer
    /// states that it served the ask, which members it publishes, how it states a failure, and
    /// the forms that are no answer at all.
    #[test]
    fn an_answer_is_read_as_what_the_connector_published_or_as_the_failure_it_reports() {
        // (case, the document the connector's run returned, the name it published, whether it
        // reported a failure)
        let rows: [(&str, &str, Option<&str>, bool); 9] = [
            (
                "a configuration published beside the served flag",
                r#"{"isSuccess":true,"connectorName":"Acme CRM","connectorVersion":"1.2.3"}"#,
                Some("Acme CRM"),
                false,
            ),
            (
                "a configuration published with no flag at all",
                r#"{"connectorName":"Acme CRM","connectorOwner":"Acme"}"#,
                Some("Acme CRM"),
                false,
            ),
            (
                "a configuration carrying members the shape does not declare",
                r#"{"isSuccess":true,"connectorName":"Acme CRM","connectorRuntimeSetting":[],
                    "operatorsSupported":["PROJECTION"]}"#,
                Some("Acme CRM"),
                false,
            ),
            (
                "an answer that served the ask and published nothing about the connector",
                r#"{"isSuccess":true}"#,
                None,
                false,
            ),
            (
                "a failure reported under the served flag",
                r#"{"isSuccess":false,"errorDetails":{"errorCode":"ServerError",
                    "errorMessage":"the connector is not configured"}}"#,
                None,
                true,
            ),
            (
                "a failure reported with details and no flag",
                r#"{"errorDetails":{"errorMessage":"the connector is not configured"}}"#,
                None,
                true,
            ),
            (
                "a failure reported with the flag alone",
                r#"{"isSuccess":false}"#,
                None,
                true,
            ),
            (
                "an answer that is no JSON document",
                "not a document",
                None,
                false,
            ),
            ("an answer that is no configuration", "[]", None, false),
        ];
        for (case, payload, published_name, reports_a_failure) in rows {
            let publication = read_publication("AcmeCrm", payload.as_bytes());
            if reports_a_failure {
                let ConnectorPublication::Failed(message) = &publication else {
                    panic!("case {case:?}: expected a reported failure, got {publication:?}");
                };
                assert!(
                    message.starts_with(
                        "Error while communicating to connector: The request failed because the \
                         service  AcmeCrm returned the following error: Details: "
                    ),
                    "case {case:?}: expected AppFlow's connector-failure sentence, got \
                     {message:?}"
                );
                continue;
            }
            match (&publication, published_name) {
                (ConnectorPublication::Published(published), expected) => assert_eq!(
                    published.connector_name.as_deref(),
                    expected,
                    "case {case:?}: expected the published name, got {:?}",
                    published.connector_name
                ),
                (ConnectorPublication::NotAnswered, None) => {}
                (answered, expected) => panic!(
                    "case {case:?}: expected a published name of {expected:?}, got {answered:?}"
                ),
            }
        }
    }

    /// What a failing answer says about itself is quoted from the answer: the message and the
    /// code the connector reported, the error document a raised handler left, and the fixed
    /// account of an answer that says neither.
    #[test]
    fn a_reported_failure_is_quoted_from_what_the_answer_states() {
        let rows: [(&str, &str, &str); 5] = [
            (
                "a message and a code inside the details",
                r#"{"isSuccess":false,"errorDetails":{"errorCode":"InvalidCredentials",
                    "errorMessage":"the credentials are not valid"}}"#,
                "the credentials are not valid, ErrorCode: InvalidCredentials.",
            ),
            (
                "a message alone",
                r#"{"errorDetails":{"errorMessage":"the credentials are not valid"}}"#,
                "the credentials are not valid",
            ),
            (
                "a code alone",
                r#"{"errorDetails":{"errorCode":"InvalidCredentials"}}"#,
                "the connector did not serve the configuration request, ErrorCode: \
                 InvalidCredentials.",
            ),
            (
                "the error document a raised handler left",
                r#"{"errorMessage":"KeyError: 'type'","errorType":"KeyError"}"#,
                "KeyError: 'type', ErrorCode: KeyError.",
            ),
            (
                "an answer that says nothing about the failure",
                r#"{"isSuccess":false}"#,
                "the connector did not serve the configuration request",
            ),
        ];
        for (case, payload, expected) in rows {
            let detail = reported_detail(payload.as_bytes());
            assert_eq!(
                detail, expected,
                "case {case:?}: expected the quoted detail, got {detail:?}"
            );
        }
    }

    /// Only what the CONNECTOR publishes about itself is recorded: the registration's own
    /// members stay exactly as the register call stated them.
    #[test]
    fn a_publication_records_the_connector_and_leaves_the_registration_alone() {
        let published = ConnectorConfiguration {
            connector_name: Some("Acme CRM".to_string()),
            connector_owner: Some("Acme".to_string()),
            connector_version: Some("1.2.3".to_string()),
            connector_modes: Some(vec!["SOURCE".to_string()]),
            supported_data_transfer_types: Some(vec!["RECORD".to_string()]),
            supported_api_versions: Some(vec!["v1".to_string()]),
            // What a register call states about the connector is NOT what the connector
            // publishes, so a connector answering these must not overwrite the registration.
            connector_label: Some("published-label".to_string()),
            connector_description: Some("published description".to_string()),
            ..ConnectorConfiguration::default()
        };
        let mut detail = ConnectorDetail {
            connector_label: Some("AcmeCrm".to_string()),
            connector_description: Some("registered description".to_string()),
            connector_provisioning_type: Some("LAMBDA".to_string()),
            ..ConnectorDetail::default()
        };
        let mut contract = PublishedConnectorContract::default();
        ConnectorPublication::Published(Box::new(published)).record_onto(&mut detail, &mut contract);

        assert_eq!(
            (
                detail.connector_name.as_deref(),
                detail.connector_owner.as_deref(),
                detail.connector_version.as_deref(),
                detail.connector_modes.as_deref(),
                detail.supported_data_transfer_types.as_deref(),
                contract.supported_api_versions.as_deref(),
            ),
            (
                Some("Acme CRM"),
                Some("Acme"),
                Some("1.2.3"),
                Some(["SOURCE".to_string()].as_slice()),
                Some(["RECORD".to_string()].as_slice()),
                Some(["v1".to_string()].as_slice()),
            ),
            "case {:?}: expected what the connector published, got {detail:?} {contract:?}",
            "a published configuration"
        );
        assert_eq!(
            (
                detail.connector_label.as_deref(),
                detail.connector_description.as_deref()
            ),
            (Some("AcmeCrm"), Some("registered description")),
            "case {:?}: expected the registration's own members to stand, got {detail:?}",
            "a published configuration"
        );

        // An answer that published nothing records nothing.
        for (case, publication) in [
            ("a reported failure", ConnectorPublication::Failed(String::new())),
            ("no answer at all", ConnectorPublication::NotAnswered),
        ] {
            let mut detail = ConnectorDetail::default();
            let mut contract = PublishedConnectorContract::default();
            publication.record_onto(&mut detail, &mut contract);
            assert_eq!(
                (detail.connector_name, contract.supported_api_versions),
                (None, None),
                "case {case:?}: expected nothing to be recorded"
            );
        }
    }
}
