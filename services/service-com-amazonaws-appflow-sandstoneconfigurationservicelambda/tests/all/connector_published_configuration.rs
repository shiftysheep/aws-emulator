// SPDX-License-Identifier: CC0-1.0

//! What a custom connector PUBLISHES about itself, end to end: the registration asks the
//! connector's own Lambda for its configuration, keeps what it answers, and every read of the
//! connector reports it.
//!
//! **The rule under test.** The members of a connector's record that describe the CONNECTOR —
//! its name, its owner, its version, the connection modes it supports, the data transfer types
//! it moves, the API versions it publishes — are stated by no register call: a custom connector
//! IS the Lambda function the caller deployed it as, and those members are what that function
//! answers when AppFlow asks it, while registering the connector, for the connector's own
//! `ConnectorConfiguration`. AppFlow retains that answer on the registration, so
//! `DescribeConnector` reports it in the configuration it projects and every `ListConnectors`
//! entry for the connector carries it. A connector that answers the ask with a FAILURE instead
//! of a configuration publishes nothing to register it with, so the registration is refused with
//! what that connector answered and the label resolves to nothing.
//!
//! The rows differ along what the rule generalises over: which members the connector publishes
//! (all of them, its name and version alone, none at all), the form of the values it publishes
//! (one mode or two, one data transfer type or two, each version string form), and how a
//! connector that cannot serve the ask reports that (the served flag, the error details, a
//! handler that raises).
//!
//! Both services are mounted on the ONE shared engine the router mounts them on, so the
//! registration asks the very function a client created: the AppFlow calls go in as the
//! `restJson1` requests a client sends, and the function is created — with code that RUNS, in a
//! real deployment archive — with the `CreateFunction` request a client sends.

use std::io::Write as _;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_connector_lambda::{emulator, lambda_request};
use crate::flow_lifecycle::{call, Answer, ACCOUNT, REGION};

/// The HTTP bindings of the operations under test (`smithy_query(query="operation",
/// operation="RegisterConnector,DescribeConnector,ListConnectors,UpdateConnectorRegistration")`).
const REGISTER_CONNECTOR: &str = "/register-connector";
const DESCRIBE_CONNECTOR: &str = "/describe-connector";
const LIST_CONNECTORS: &str = "/list-connectors";
const UPDATE_CONNECTOR_REGISTRATION: &str = "/update-connector-registration";

/// The `connectorType` a connector the account registered itself is of
/// (`smithy_query(query="shape", shape="ConnectorType")`: `CustomConnector`), which is the value
/// a LISTING of the account's registrations states and the value every input names it by.
const CUSTOM_CONNECTOR: &str = "CustomConnector";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// The class a connector that answered a failure is reported under, and its status
/// (`smithy_query(query="shape", shape="ConnectorServerException")`: @httpError 400), beside the
/// error code that classifies the whole class for a client branching on it.
const CONNECTOR_SERVER_EXCEPTION: &str = "ConnectorServerException";
const CONNECTOR_FAILURE_STATUS: u16 = 400;
const CONNECTOR_ERROR_CODE: &str = "ConnectorError";

/// The class and status an absent registration is reported under
/// (`smithy_query(query="shape", shape="ResourceNotFoundException")`: @httpError 404).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

/// An execution role ARN inside Lambda's own `RoleArn` pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/connector-exec";

/// The runtime the connector's function runs on, and the handler inside the archive this suite
/// writes.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The environment variable the probe connector reads the configuration it publishes out of, so
/// ONE handler serves every row: what the connector answers is the row's own document.
const PUBLISHED_VARIABLE: &str = "PUBLISHED";

/// The connector implementation: it answers AppFlow's configuration ask with the document it was
/// deployed with.
const PUBLISHING_CONNECTOR: &str = "import json, os\n\
                                    \x20\n\
                                    def lambda_handler(event, context):\n\
                                    \x20   return json.loads(os.environ['PUBLISHED'])\n";

/// A connector implementation that RAISES rather than answering at all.
const RAISING_CONNECTOR: &str = "def lambda_handler(event, context):\n\
                                 \x20   raise RuntimeError('the connector could not start')\n";

/// How long this suite waits for a created function to leave the provisioning window AWS Lambda
/// refuses invocations in. Generous: the subject is THAT the connector is asked once its
/// function is invocable, never how quickly this host gets there.
const ACTIVE_BUDGET: Duration = Duration::from_secs(60);

/// How often it re-reads the function's state while it waits.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `State` a function AWS Lambda takes invocations on reports.
const STATE_ACTIVE: &str = "Active";

/// A .zip deployment package holding `source` as `lambda_function.py`, written in memory the way
/// a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Deploy the connector's function and answer the ARN Lambda minted for it, once Lambda takes
/// invocations on it.
///
/// `published` is the document the connector answers AppFlow's configuration ask with, carried
/// in the function's own environment; `source` is the implementation that answers it.
async fn deploy_connector(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    source: &str,
    published: &Value,
) -> String {
    let (status, created) = lambda_request(
        router,
        "POST",
        "/2015-03-31/functions",
        &json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Environment": { "Variables": { PUBLISHED_VARIABLE: published.to_string() } },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(source)),
            },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected Lambda to create {name}, got {status} {created:?}"
    );
    let arn = created
        .get("FunctionArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        arn,
        format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}"),
        "case {case:?}: expected the function ARN Lambda mints, got {arn:?}"
    );

    // "During this time, you can't invoke or modify the function": the registration's ask is an
    // invocation, so the case waits for the CONDITION — the function reporting itself invocable
    // — rather than for any span of time.
    let deadline = Instant::now() + ACTIVE_BUDGET;
    loop {
        let (status, configuration) = lambda_request(
            router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            &json!({}),
        )
        .await;
        let state = configuration
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if status == 200 && state == STATE_ACTIVE {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} to become {STATE_ACTIVE}, it reports {status} \
             {configuration:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One `RegisterConnector` naming `lambda_arn` under `label`.
async fn register(router: &MultiServiceRouter, label: &str, lambda_arn: &str) -> Answer {
    call(
        router,
        REGISTER_CONNECTOR,
        &json!({
            "connectorLabel": label,
            "connectorProvisioningType": LAMBDA,
            "connectorProvisioningConfig": { "lambda": { "lambdaArn": lambda_arn } },
            "description": "a connector a case registered",
        }),
    )
    .await
}

/// One `DescribeConnector` of the custom connector registered under `label`.
async fn describe(router: &MultiServiceRouter, label: &str) -> Answer {
    call(
        router,
        DESCRIBE_CONNECTOR,
        &json!({ "connectorType": CUSTOM_CONNECTOR, "connectorLabel": label }),
    )
    .await
}

/// The `ListConnectors` entry for `label`, out of every page of the listing.
async fn listed(router: &MultiServiceRouter, label: &str) -> Option<Value> {
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(token) = next_token.as_deref() {
            request["nextToken"] = json!(token);
        }
        let page = call(router, LIST_CONNECTORS, &request).await;
        assert!(page.is_ok(), "ListConnectors must answer, got {page:?}");
        let entries = page
            .get("connectors")
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(entry) = entries.into_iter().find(|entry| {
            entry.get("connectorLabel").and_then(Value::as_str) == Some(label)
        }) {
            return Some(entry);
        }
        next_token = page
            .get("nextToken")
            .as_str()
            .map(std::string::ToString::to_string);
        next_token.as_ref()?;
    }
}

/// A member of a reported document, as the string it carries or `None` when it is absent.
fn member<'a>(reported: &'a Value, member: &str) -> Option<&'a str> {
    reported.get(member).and_then(Value::as_str)
}

/// A list member of a reported document, as the strings it carries.
fn list(reported: &Value, member: &str) -> Option<Vec<String>> {
    reported.get(member).and_then(Value::as_array).map(|values| {
        values
            .iter()
            .filter_map(Value::as_str)
            .map(std::string::ToString::to_string)
            .collect()
    })
}

/// One connector, the configuration it publishes about itself, and what every read of the
/// registered connector must then report.
struct Row {
    case: &'static str,
    label: &'static str,
    function: &'static str,
    /// The document the connector's own function answers the configuration ask with.
    published: fn() -> Value,
    name: Option<&'static str>,
    owner: Option<&'static str>,
    version: Option<&'static str>,
    modes: Option<&'static [&'static str]>,
    data_transfer_types: Option<&'static [&'static str]>,
    api_versions: Option<&'static [&'static str]>,
}

/// What a connector may publish, and what the registration then reports.
///
/// The published documents are the connector's own answers, so the member names are the ones the
/// shape the connector answers with declares (`smithy_query(query="shape",
/// shape="ConnectorConfiguration")`).
const ROWS: &[Row] = &[
    Row {
        case: "a connector that publishes its whole identity and capability",
        label: "AcmeCrm",
        function: "acme-crm-connector",
        published: || {
            json!({
                "isSuccess": true,
                "connectorName": "Acme CRM",
                "connectorOwner": "Acme Inc",
                "connectorVersion": "1.2.3",
                "connectorModes": ["SOURCE", "DESTINATION"],
                "supportedDataTransferTypes": ["RECORD", "FILE"],
                "supportedApiVersions": ["v1", "v2"],
            })
        },
        name: Some("Acme CRM"),
        owner: Some("Acme Inc"),
        version: Some("1.2.3"),
        modes: Some(&["SOURCE", "DESTINATION"]),
        data_transfer_types: Some(&["RECORD", "FILE"]),
        api_versions: Some(&["v1", "v2"]),
    },
    Row {
        case: "a connector that publishes only its name and version",
        label: "Minimal.Connector",
        function: "minimal-connector",
        published: || json!({ "connectorName": "Minimal", "connectorVersion": "2024-05-01" }),
        name: Some("Minimal"),
        owner: None,
        version: Some("2024-05-01"),
        modes: None,
        data_transfer_types: None,
        api_versions: None,
    },
    Row {
        case: "a connector that can only be written to",
        label: "SinkOnly",
        function: "sink-only-connector",
        published: || {
            json!({
                "isSuccess": true,
                "connectorName": "Sink Only",
                "connectorOwner": "Acme Inc",
                "connectorVersion": "v2.0.1-beta",
                "connectorModes": ["DESTINATION"],
                "supportedDataTransferTypes": ["FILE"],
                // A member the shape the connector answers with does not declare is skipped
                // rather than guessed at.
                "connectorRuntimeSetting": [],
            })
        },
        name: Some("Sink Only"),
        owner: Some("Acme Inc"),
        version: Some("v2.0.1-beta"),
        modes: Some(&["DESTINATION"]),
        data_transfer_types: Some(&["FILE"]),
        api_versions: None,
    },
    Row {
        case: "a connector that serves the ask and publishes nothing about itself",
        label: "SaysNothing",
        function: "says-nothing-connector",
        published: || json!({ "isSuccess": true }),
        name: None,
        owner: None,
        version: None,
        modes: None,
        data_transfer_types: None,
        api_versions: None,
    },
];

/// What the connector published is what every read of the registered connector reports: the
/// configuration `DescribeConnector` projects and the entry `ListConnectors` carries.
#[tokio::test]
async fn a_registered_connector_reports_what_its_lambda_published() {
    let router = emulator();
    for row in ROWS {
        let lambda_arn = deploy_connector(
            row.case,
            &router,
            row.function,
            PUBLISHING_CONNECTOR,
            &(row.published)(),
        )
        .await;
        let registered = register(&router, row.label, &lambda_arn).await;
        assert!(
            registered.is_ok(),
            "case {:?}: expected the registration to be accepted, got {registered:?}",
            row.case
        );

        // The round trip: the connector reads back through the implemented read.
        let read = describe(&router, row.label).await;
        assert!(
            read.is_ok(),
            "case {:?}: expected the connector to be described, got {read:?}",
            row.case
        );
        let reported = read.get("connectorConfiguration").clone();
        assert_eq!(
            (
                member(&reported, "connectorName"),
                member(&reported, "connectorOwner"),
                member(&reported, "connectorVersion"),
            ),
            (row.name, row.owner, row.version),
            "case {:?}: expected what the connector published, got {reported:?}",
            row.case
        );
        assert_eq!(
            (
                list(&reported, "connectorModes"),
                list(&reported, "supportedDataTransferTypes"),
                list(&reported, "supportedApiVersions"),
            ),
            (
                row.modes.map(strings),
                row.data_transfer_types.map(strings),
                row.api_versions.map(strings),
            ),
            "case {:?}: expected the lists the connector published, got {reported:?}",
            row.case
        );
        // What the REGISTER stated is the registration's own, whatever the connector publishes.
        assert_eq!(
            (
                member(&reported, "connectorLabel"),
                member(&reported, "connectorDescription"),
                member(&reported, "connectorProvisioningType"),
            ),
            (
                Some(row.label),
                Some("a connector a case registered"),
                Some(LAMBDA)
            ),
            "case {:?}: expected the registration's own members, got {reported:?}",
            row.case
        );

        // And the listing carries the same identity, because it reports the registration the
        // read projects its configuration from.
        let entry = listed(&router, row.label)
            .await
            .unwrap_or_else(|| panic!("case {:?}: the listing must carry the connector", row.case));
        assert_eq!(
            (
                member(&entry, "connectorName"),
                member(&entry, "connectorVersion"),
                member(&entry, "connectorOwner"),
                member(&entry, "connectorType"),
            ),
            (row.name, row.version, row.owner, Some(CUSTOM_CONNECTOR)),
            "case {:?}: expected the listed entry to carry what the connector published, got \
             {entry:?}",
            row.case
        );
        assert_eq!(
            (
                list(&entry, "connectorModes"),
                list(&entry, "supportedDataTransferTypes"),
            ),
            (row.modes.map(strings), row.data_transfer_types.map(strings)),
            "case {:?}: expected the listed lists, got {entry:?}",
            row.case
        );
    }
}

/// `&[&str]` as the strings a reported list is read back as.
fn strings(values: &[&str]) -> Vec<String> {
    values
        .iter()
        .map(|value| (*value).to_string())
        .collect()
}

/// The ask the registration makes is the connector contract's CONFIGURATION ask: the connector
/// answers out of the request it was handed, so what the registration keeps is evidence of what
/// AppFlow asked for.
#[tokio::test]
async fn the_connector_is_asked_for_its_own_configuration() {
    let router = emulator();
    // The connector publishes what it was ASKED, rather than a fixed document: its name is the
    // ask's own type and its version the locale the ask stated.
    let echoing = "def lambda_handler(event, context):\n\
                   \x20   return {'isSuccess': True,\n\
                   \x20           'connectorName': 'asked ' + str(event.get('type')),\n\
                   \x20           'connectorVersion': str(event.get('locale'))}\n";
    let lambda_arn = deploy_connector(
        "a connector that reports the ask",
        &router,
        "echoing-connector",
        echoing,
        &json!({}),
    )
    .await;
    let registered = register(&router, "EchoingConnector", &lambda_arn).await;
    assert!(
        registered.is_ok(),
        "expected the registration to be accepted, got {registered:?}"
    );
    let read = describe(&router, "EchoingConnector").await;
    let reported = read.get("connectorConfiguration").clone();
    assert_eq!(
        (
            member(&reported, "connectorName"),
            member(&reported, "connectorVersion"),
        ),
        (
            Some("asked describeConnectorConfiguration"),
            Some("en-US")
        ),
        "expected the connector to have been asked for its configuration, got {reported:?}"
    );
}

/// A connector that cannot serve the ask publishes nothing to register it with: the caller is
/// told what the connector answered, and the label resolves to nothing.
#[tokio::test]
async fn a_connector_that_reports_a_failure_is_not_registered() {
    let router = emulator();
    // (case, the implementation, the document it answers with, what the sentence must quote)
    let rows: [(&str, &str, Value, &str); 4] = [
        (
            "a failure reported with details under the served flag",
            PUBLISHING_CONNECTOR,
            json!({
                "isSuccess": false,
                "errorDetails": {
                    "errorCode": "InvalidCredentials",
                    "errorMessage": "the connector is not configured",
                },
            }),
            "the connector is not configured, ErrorCode: InvalidCredentials.",
        ),
        (
            "a failure reported with details alone",
            PUBLISHING_CONNECTOR,
            json!({ "errorDetails": { "errorMessage": "no configuration was deployed" } }),
            "no configuration was deployed",
        ),
        (
            "a failure reported with the served flag alone",
            PUBLISHING_CONNECTOR,
            json!({ "isSuccess": false }),
            "the connector did not serve the configuration request",
        ),
        (
            "a connector whose handler raises",
            RAISING_CONNECTOR,
            json!({}),
            "the connector could not start",
        ),
    ];

    for (index, (case, source, published, quoted)) in rows.iter().enumerate() {
        let function = format!("refusing-connector-{index}");
        let lambda_arn = deploy_connector(case, &router, &function, source, published).await;
        let label = "RefusedConnector";
        let refused = register(&router, label, &lambda_arn).await;
        assert_eq!(
            (refused.status, refused.error.as_str()),
            (CONNECTOR_FAILURE_STATUS, CONNECTOR_SERVER_EXCEPTION),
            "case {case:?}: expected the connector failure, got {refused:?}"
        );
        assert_eq!(
            refused.string("errorCode"),
            CONNECTOR_ERROR_CODE,
            "case {case:?}: expected the connector error code, got {refused:?}"
        );
        let message = refused.string("message");
        assert!(
            message.starts_with(&format!(
                "Error while communicating to connector: The request failed because the service  \
                 {label} returned the following error: Details: "
            )),
            "case {case:?}: expected AppFlow's connector-failure sentence, got {message:?}"
        );
        assert!(
            message.contains(quoted),
            "case {case:?}: expected the sentence to quote {quoted:?}, got {message:?}"
        );
        // A refused registration is no registration: the label resolves to nothing.
        let read = describe(&router, label).await;
        assert_eq!(
            (read.status, read.error.as_str()),
            (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
            "case {case:?}: expected the label to resolve to nothing, got {read:?}"
        );
    }
}

/// An update re-reads the connector: it "updates the connector with … the latest version of the
/// AWS Lambda function that's assigned to the connector [or] a new AWS Lambda function that you
/// specify", so what the connector publishes NOW is what the registration reports afterwards.
#[tokio::test]
async fn an_update_reports_what_the_connector_publishes_now() {
    let router = emulator();
    let label = "UpdatedConnector";
    let first = deploy_connector(
        "the connector the registration named",
        &router,
        "updated-connector-first",
        PUBLISHING_CONNECTOR,
        &json!({
            "isSuccess": true,
            "connectorName": "Acme CRM",
            "connectorVersion": "1.0.0",
            "connectorModes": ["SOURCE"],
        }),
    )
    .await;
    let registered = register(&router, label, &first).await;
    assert!(
        registered.is_ok(),
        "expected the registration to be accepted, got {registered:?}"
    );

    let second = deploy_connector(
        "the connector the update names",
        &router,
        "updated-connector-second",
        PUBLISHING_CONNECTOR,
        &json!({
            "isSuccess": true,
            "connectorName": "Acme CRM",
            "connectorVersion": "2.0.0",
            "connectorModes": ["SOURCE", "DESTINATION"],
        }),
    )
    .await;
    let updated = call(
        &router,
        UPDATE_CONNECTOR_REGISTRATION,
        &json!({
            "connectorLabel": label,
            "connectorProvisioningConfig": { "lambda": { "lambdaArn": second } },
        }),
    )
    .await;
    assert!(
        updated.is_ok(),
        "expected the update to be accepted, got {updated:?}"
    );

    let read = describe(&router, label).await;
    let reported = read.get("connectorConfiguration").clone();
    assert_eq!(
        (
            member(&reported, "connectorVersion"),
            list(&reported, "connectorModes"),
        ),
        (
            Some("2.0.0"),
            Some(vec!["SOURCE".to_string(), "DESTINATION".to_string()])
        ),
        "expected the update to report what the connector publishes now, got {reported:?}"
    );
    // And the listing reports the same version, because both read the one registration.
    let entry = listed(&router, label)
        .await
        .expect("the listing must carry the connector");
    assert_eq!(
        member(&entry, "connectorVersion"),
        Some("2.0.0"),
        "expected the listed entry to carry the version the connector publishes now, got \
         {entry:?}"
    );
}
