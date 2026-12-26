// SPDX-License-Identifier: CC0-1.0

//! The token a `ConnectorConfiguration` states a connector's own `connectorType` under.
//!
//! **The rule under test.** A `ConnectorConfiguration` states the connector's own type under the
//! token AppFlow emits that connector's family as: the upper-case `CUSTOMCONNECTOR` for a
//! connector an account REGISTERED, and the `ConnectorType` the model declares for every
//! connector AppFlow vends. So a client that reads the type out of a read of one connector and
//! names it in the next call is reading the spelling AppFlow's own inputs name that family by
//! ("The connector type, such as CUSTOMCONNECTOR, Saleforce, Marketo. Please choose
//! CUSTOMCONNECTOR for Lambda based custom connectors", `smithy_query(query="doc",
//! shape="DescribeConnectorRequest", member="connectorType")`).
//!
//! That is scoped to the CONFIGURATION's member: the `ConnectorDetail` a LISTING of the
//! account's registrations reports (`ListConnectors`, `DescribeConnectors`) states the same
//! connector's type as the model declares it, and so does a published LIST of connector types
//! (`supportedDestinationConnectors`) — so both boundaries are asserted here beside the rule,
//! because one function serving all three would spell one of them wrong.
//!
//! The rows differ along what the rule generalises over: the FAMILY the connector belongs to
//! (registered against vended), the registration the account holds (its label and the function
//! it is deployed as), and the reading path the type is reported through. The vended rows
//! include `LookoutMetrics`, the one connector AppFlow publishes in a list of connector types
//! under a token of its own — its own type in a configuration is still the value the model
//! declares.
//!
//! Everything goes over the `restJson1` wire this service publishes, through the harness
//! `flow_lifecycle` builds, so what is asserted is what a client observes.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::{
    configuration_connector_type, destination_connector_types, CONNECTOR_TYPE_CUSTOM,
    CONNECTOR_TYPE_CUSTOM_TOKEN, VENDED_CONNECTORS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::flow_lifecycle::{appflow, call, Answer};

/// The HTTP bindings of the operations under test (`smithy_query(query="operation",
/// operation="RegisterConnector,DescribeConnector,DescribeConnectors,ListConnectors")`: POST,
/// each on its own URI).
const REGISTER_CONNECTOR: &str = "/register-connector";
const DESCRIBE_CONNECTOR: &str = "/describe-connector";
const DESCRIBE_CONNECTORS: &str = "/describe-connectors";
const LIST_CONNECTORS: &str = "/list-connectors";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// One registration a row makes: the label it is held under and the Lambda the connector is
/// deployed as, which differ per row so no two rows name one registration.
struct Registration {
    case: &'static str,
    label: &'static str,
    lambda_arn: &'static str,
}

/// The registrations this suite makes — the same family, told apart by the label that
/// identifies each one and the function each is deployed as.
const REGISTRATIONS: [Registration; 3] = [
    Registration {
        case: "a connector registered under a plain label",
        label: "AcmeCrm",
        lambda_arn: "arn:aws:lambda:us-east-1:000000000000:function:acme-crm-connector",
    },
    Registration {
        case: "a connector whose label carries the characters a label admits",
        label: "beta.warehouse-2",
        lambda_arn: "arn:aws:lambda:us-east-1:000000000000:function:beta-warehouse",
    },
    Registration {
        case: "a connector deployed as a function in another Region",
        label: "GammaLedger",
        lambda_arn: "arn:aws:lambda:eu-west-1:000000000000:function:gamma-ledger",
    },
];

/// The connectors AppFlow VENDS this suite reads back, spanning the catalog: two whose type is
/// their published token, one AppFlow publishes in a LIST under a token of its own
/// (`LookoutMetrics`), and one that is no destination at all (`Amplitude`).
const VENDED: [&str; 4] = ["S3", "Salesforce", "LookoutMetrics", "Amplitude"];

/// The `connectorType` a reported document states, or `None` when it states none.
fn reported_type(reported: &Value) -> Option<&str> {
    reported.get("connectorType").and_then(Value::as_str)
}

/// Register the connector `registration` names.
async fn register(router: &MultiServiceRouter, registration: &Registration) -> Answer {
    call(
        router,
        REGISTER_CONNECTOR,
        &json!({
            "connectorLabel": registration.label,
            "connectorProvisioningType": LAMBDA,
            "connectorProvisioningConfig": {
                "lambda": { "lambdaArn": registration.lambda_arn },
            },
            "description": "a connector this suite registered",
        }),
    )
    .await
}

/// The `ConnectorDetail` of `label` out of every page of a listing served at `uri`.
async fn listed(router: &MultiServiceRouter, uri: &str, body: &Value, label: &str) -> Value {
    let mut next_token: Option<String> = None;
    loop {
        let mut request = body.clone();
        if let Some(token) = next_token.as_deref() {
            request["nextToken"] = json!(token);
        }
        let page = call(router, uri, &request).await;
        assert!(
            page.is_ok(),
            "case {uri:?}: the listing must answer, got {page:?}"
        );
        let entries = page
            .get("connectors")
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(entry) = entries
            .into_iter()
            .find(|entry| entry.get("connectorLabel").and_then(Value::as_str) == Some(label))
        {
            return entry;
        }
        next_token = page.get("nextToken").as_str().map(ToString::to_string);
        assert!(
            next_token.is_some(),
            "case {uri:?}: expected the listing to carry {label:?}"
        );
    }
}

/// The configuration a READ of a registered connector projects states AppFlow's token for the
/// custom-connector family, where the detail a LISTING of the same registration reports states
/// the value the model declares.
#[tokio::test]
async fn a_registered_connectors_configuration_states_appflows_token_for_its_family() {
    let router = appflow();
    for registration in &REGISTRATIONS {
        let case = registration.case;
        let registered = register(&router, registration).await;
        assert!(
            registered.is_ok(),
            "case {case:?}: expected the registration to be accepted, got {registered:?}"
        );

        // The configuration `DescribeConnector` projects from the registration.
        let read = call(
            &router,
            DESCRIBE_CONNECTOR,
            &json!({
                "connectorType": CONNECTOR_TYPE_CUSTOM,
                "connectorLabel": registration.label,
            }),
        )
        .await;
        assert!(
            read.is_ok(),
            "case {case:?}: expected the registration to be described, got {read:?}"
        );
        let configuration = read.get("connectorConfiguration").clone();
        assert_eq!(
            reported_type(&configuration),
            Some(CONNECTOR_TYPE_CUSTOM_TOKEN),
            "case {case:?}: expected the token a configuration states, got {configuration:?}"
        );

        // ...and the boundary: the detail each listing of the account's registrations carries
        // states the same connector's type as the model declares it.
        for (path, body) in [
            (LIST_CONNECTORS, json!({})),
            (
                DESCRIBE_CONNECTORS,
                json!({ "connectorTypes": [CONNECTOR_TYPE_CUSTOM] }),
            ),
        ] {
            let detail = listed(&router, path, &body, registration.label).await;
            assert_eq!(
                reported_type(&detail),
                Some(CONNECTOR_TYPE_CUSTOM),
                "case {case:?} through {path}: expected the modelled type in the detail, got \
                 {detail:?}"
            );
        }
    }
}

/// A connector AppFlow VENDS states its own type as the model declares it — including the one
/// AppFlow publishes in a list of connector types under a token of its own.
#[tokio::test]
async fn a_vended_connectors_configuration_states_the_type_the_model_declares() {
    let router = appflow();
    for case in VENDED {
        let read = call(
            &router,
            DESCRIBE_CONNECTOR,
            &json!({ "connectorType": case }),
        )
        .await;
        assert!(
            read.is_ok(),
            "case {case:?}: expected the connector to be described, got {read:?}"
        );
        let configuration = read.get("connectorConfiguration").clone();
        assert_eq!(
            reported_type(&configuration),
            Some(case),
            "case {case:?}: expected the modelled type, got {configuration:?}"
        );
    }

    // The whole vended catalog, so the rule is asserted for every connector AppFlow vends and
    // not only for the four read back above: none of them is of the registered family, so each
    // configuration states its own type.
    for connector in &VENDED_CONNECTORS {
        let case = connector.connector_type;
        assert_eq!(
            configuration_connector_type(case),
            case,
            "case {case:?}: expected a vended connector's configuration to state its own type, \
             got {:?}",
            configuration_connector_type(case)
        );
    }
    assert_eq!(
        configuration_connector_type(CONNECTOR_TYPE_CUSTOM),
        CONNECTOR_TYPE_CUSTOM_TOKEN,
        "case {CONNECTOR_TYPE_CUSTOM:?}: expected the registered family's own token, got {:?}",
        configuration_connector_type(CONNECTOR_TYPE_CUSTOM)
    );

    // And the other boundary: a published LIST of connector types names the custom-connector
    // family by the value the model declares, never by the token a configuration states.
    let published = destination_connector_types();
    assert!(
        published.contains(&CONNECTOR_TYPE_CUSTOM.to_string())
            && !published.contains(&CONNECTOR_TYPE_CUSTOM_TOKEN.to_string()),
        "case {:?}: expected the published destinations to name the family by its modelled \
         type, got {published:?}",
        "supportedDestinationConnectors"
    );
}
