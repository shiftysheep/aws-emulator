// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how `RegisterConnectionType` refuses a request that states a member the
//! registration does not act on.
//!
//! The rule under test: such a request is refused with HTTP 400 and the operation's own
//! `InvalidInputException` (`smithy_query(query="operation",operation="RegisterConnectionType")`
//! binds it, errorKind client, httpError 400), carrying the service's bracketed LIST form —
//! `[<member path> is not supported.]` — whose one variable part is the DOTTED PATH of the
//! unsupported member, spelled with the names the model gives those members, and nothing is
//! registered under the name the request asked for.
//!
//! The member this surface does not act on is a `ResponseConfiguration` on
//! `RestConfiguration$ValidationEndpointConfiguration`: that endpoint "validates connection
//! credentials and tests connectivity during connection creation"
//! (`smithy_query(query="shape",shape="RestConfiguration")`), so it answers no data for the
//! connector to parse.
//!
//! The rows differ along what the rule generalises over: which members the offending response
//! configuration carries (the `@required` `ResultPath` alone, and `ResultPath` with an
//! `ErrorPath`), what the REST configuration carries BESIDE the validation endpoint (nothing, a
//! global source configuration, entity configurations), and the name the registration asked for.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness.

use serde_json::{json, Value};

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The dotted path of the member this surface does not act on, as the model names those members
/// (`RegisterConnectionTypeRequest$RestConfiguration`,
/// `RestConfiguration$ValidationEndpointConfiguration`,
/// `SourceConfiguration$ResponseConfiguration`).
const UNSUPPORTED_MEMBER: &str = "RestConfiguration.ValidationEndpointConfiguration.ResponseConfiguration";

/// The whole `Message` such a refusal carries: the bracketed list form, stating the path of the
/// member and that it is not supported. Written out here rather than read from the crate's own
/// constructor so this suite pins the form.
fn expected_message(member_path: &str) -> String {
    format!("[{member_path} is not supported.]")
}

/// A registration body under `connection_type`, whose REST configuration is `rest_configuration`
/// and whose other sections are the smallest well-formed ones.
fn registration(connection_type: &str, rest_configuration: Value) -> Value {
    json!({
        "ConnectionType": connection_type,
        "IntegrationType": "REST",
        "ConnectionProperties": {
            "Url": {
                "Name": "Instance URL",
                "Required": true,
                "PropertyType": "USER_INPUT",
            },
        },
        "ConnectorAuthenticationConfiguration": {
            "AuthenticationTypes": ["BASIC"],
            "BasicAuthenticationProperties": {
                "Username": { "Name": "Username", "Required": true, "PropertyType": "USER_INPUT" },
                "Password": { "Name": "Password", "Required": true, "PropertyType": "SECRET" },
            },
        },
        "RestConfiguration": rest_configuration,
    })
}

/// The entity section a row may carry beside the validation endpoint.
fn entity_configurations() -> Value {
    json!({
        "Orders": {
            "SourceConfiguration": {
                "RequestMethod": "GET",
                "RequestPath": "/v1/orders",
                "ResponseConfiguration": { "ResultPath": "$.data" },
            },
            "Schema": {
                "id": { "Name": "id", "FieldDataType": "STRING", "IsQueryable": true },
            },
        },
    })
}

/// A registration whose validation endpoint carries a response configuration is refused naming
/// that member's path, and registers nothing.
///
/// The rows differ along what that response configuration carries and what the REST
/// configuration carries beside the validation endpoint, so the refusal is shown to be about the
/// one member rather than about the shape of the rest of the request.
#[tokio::test]
async fn a_response_configuration_on_the_validation_endpoint_is_refused_naming_the_member() {
    let router = emulator();

    // (case, the name the registration asks for, the REST configuration it states)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the required ResultPath alone, nothing else in the configuration",
            "REST-VALIDATION-BARE",
            json!({
                "ValidationEndpointConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v3/status",
                    "ResponseConfiguration": { "ResultPath": "$.state" },
                },
            }),
        ),
        (
            "ResultPath and ErrorPath, beside a global source configuration",
            "REST-VALIDATION-GLOBAL",
            json!({
                "GlobalSourceConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v1",
                    "ResponseConfiguration": { "ResultPath": "$.records", "ErrorPath": "$.errors" },
                },
                "ValidationEndpointConfiguration": {
                    "RequestMethod": "POST",
                    "RequestPath": "/v1/ping",
                    "ResponseConfiguration": { "ResultPath": "$.ok", "ErrorPath": "$.error" },
                },
            }),
        ),
        (
            "beside entity configurations that carry their own response configuration",
            "REST-VALIDATION-ENTITIES",
            json!({
                "GlobalSourceConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v1",
                    "ResponseConfiguration": { "ResultPath": "$.records" },
                },
                "ValidationEndpointConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v1/ping",
                    "ResponseConfiguration": { "ResultPath": "$.ok" },
                },
                "EntityConfigurations": entity_configurations(),
            }),
        ),
    ];

    let expected = expected_message(UNSUPPORTED_MEMBER);
    for (case, connection_type, rest_configuration) in rows {
        let (status, refused) = call(
            &router,
            "RegisterConnectionType",
            &registration(connection_type, rest_configuration),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the registration must be refused, got {status} with {refused}"
        );
        assert!(
            error_code(&refused).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {:?} in {refused}",
            error_code(&refused)
        );
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected Message {expected:?}, got {:?}",
            error_message(&refused)
        );

        // Nothing was registered: the name the refused registration asked for reads as a type of
        // the custom namespace this account holds no registration under.
        let (read_status, described) = call(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": connection_type }),
        )
        .await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: a refused registration must store nothing, got {read_status} with \
             {described}"
        );
    }
}

/// The SAME configuration with the validation endpoint's response configuration dropped is
/// registered, so the refusal above is about that member and not about the endpoint or the rest
/// of the configuration.
#[tokio::test]
async fn the_same_configuration_without_that_member_is_registered() {
    let router = emulator();
    let connection_type = "REST-VALIDATION-ACCEPTED";

    let registered = ok(
        &router,
        "RegisterConnectionType",
        &registration(
            connection_type,
            json!({
                "GlobalSourceConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v1",
                    "ResponseConfiguration": { "ResultPath": "$.records" },
                },
                "ValidationEndpointConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v3/status",
                },
                "EntityConfigurations": entity_configurations(),
            }),
        ),
    )
    .await;
    assert!(
        registered["ConnectionTypeArn"]
            .as_str()
            .is_some_and(|arn| arn.ends_with(connection_type)),
        "the registration must answer the ARN of the stored record, got {registered}"
    );

    let read = ok(
        &router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await;
    assert_eq!(
        read["RestConfiguration"]["ValidationEndpointConfiguration"]["RequestPath"].as_str(),
        Some("/v3/status"),
        "the stored type must report the validation endpoint it was registered with, got {read}"
    );
    assert!(
        read["RestConfiguration"]["ValidationEndpointConfiguration"]
            .get("ResponseConfiguration")
            .is_none(),
        "the registration stated no response configuration on that endpoint, so the read must \
         report none, got {read}"
    );
}
