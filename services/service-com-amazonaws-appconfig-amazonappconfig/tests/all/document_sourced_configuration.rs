// SPDX-License-Identifier: CC0-1.0

//! A configuration profile whose configuration lives in a Systems Manager DOCUMENT.
//!
//! RULE: `LocationUri` is "a URI to locate the configuration … for an Amazon Web Services
//! Systems Manager document, specify either the document name in the format
//! `ssm-document://<document name>` or the Amazon Resource Name (ARN)"
//! (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="LocationUri")`),
//! and a deployment of a profile that is not on the hosted store names a version OF THAT SOURCE
//! — "for all other configurations, you must specify the version number"
//! (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`).
//! So every reader of such a profile's configuration — this service's own `GetConfiguration`,
//! the AppConfig data plane's poll, and the control plane's own reader of a candidate version,
//! `ValidateConfiguration` — answers with the content of the DOCUMENT VERSION that number
//! names, described by the media type of the format that version is written in and reported
//! under that version's own number; a version the document does not hold is no configuration
//! to retrieve at all, which is what a read of it reports.
//!
//! The document is a record of Systems Manager's own store, so it is written and versioned
//! through that service's own wire, with Systems Manager itself asked what it holds; AppConfig
//! and its data plane are mounted beside it on one engine, the way the assembled emulator
//! mounts them.
//!
//! The rows differ along what the rule generalises over: the spelling the location names the
//! document by (its name and its ARN), the FORMAT the document version is written in (`JSON`
//! and `YAML`, which describe their bytes differently) and the bytes of each version.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile_from, deployment_in_state,
    instant_deployment_strategy, json_call, send, Answer, RETRIEVAL_ROLE,
    TERMINAL_DEPLOYMENT_STATES,
};

/// The Region every call below is signed for, which is where the document lives too: a source
/// is resolved through the endpoint the reading request was signed for.
const REGION: &str = "us-east-1";

/// The media type AppConfig's own JSON requests travel with.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The media type Systems Manager's `awsJson1_1` wire carries.
const SSM_CONTENT_TYPE: &str = "application/x-amz-json-1.1";

/// The document type whose content is an AppConfig configuration, and the one whose content is
/// the schema Systems Manager validates it against: a configuration document cannot be created
/// without naming the document that validates it.
const CONFIGURATION: &str = "ApplicationConfiguration";
const CONFIGURATION_SCHEMA: &str = "ApplicationConfigurationSchema";

/// The JSON Schema the configuration documents below are validated against BY SYSTEMS MANAGER:
/// it admits any object, so what AppConfig's own validators make of a version is this suite's
/// subject rather than what Systems Manager made of it.
const DOCUMENT_SCHEMA: &str =
    r#"{"$schema":"http://json-schema.org/draft-04/schema#","type":"object"}"#;

/// One row: the document a profile points at, how the location names it, the format its
/// versions are written in and the media type that format's bytes are described by, and the two
/// versions of the document the row writes.
struct Row {
    case: &'static str,
    /// The name Systems Manager holds the document under.
    document_name: &'static str,
    /// Whether the location names it by its ARN rather than by the `ssm-document://` form.
    by_arn: bool,
    /// A `DocumentFormat` value (`smithy_query(query="shape",shape="DocumentFormat")` of the
    /// Systems Manager model).
    format: &'static str,
    /// The media type the bytes of a version in that format are described by.
    content_type: &'static str,
    /// The content of version 1, the one in service when the deployment is started.
    first: &'static str,
    /// The content of version 2, appended while version 1 is in service.
    second: &'static str,
    /// The JSON Schema the profile's own validator carries for this row: the schema is applied
    /// to the version's bytes as the document those bytes ARE — a `JSON` version is the object
    /// it parses to, and a version in another format is handed to the schema as the string its
    /// text is — so each row's schema admits its version 1 and rejects its version 2.
    validator_schema: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a JSON document named by its document name",
        document_name: "AppConfigSourceJson",
        by_arn: false,
        format: "JSON",
        content_type: "application/json",
        first: r#"{"limit":5,"mode":"canary"}"#,
        second: r#"{"limit":9,"mode":"wide"}"#,
        validator_schema: r#"{"$schema":"http://json-schema.org/draft-07/schema#","type":"object","properties":{"mode":{"enum":["canary"]}}}"#,
    },
    Row {
        case: "a YAML document named by its ARN",
        document_name: "AppConfigSourceYaml",
        by_arn: true,
        format: "YAML",
        content_type: "application/x-yaml",
        first: "limit: 5\nmode: canary\n",
        second: "limit: 9\nmode: wide\n",
        validator_schema: r#"{"$schema":"http://json-schema.org/draft-07/schema#","type":"string","pattern":"mode: canary"}"#,
    },
];

/// AppConfig, Systems Manager and AppConfig's own DATA plane on ONE engine, the way the
/// assembled emulator mounts them: the document a profile points at is a record of this
/// emulator's own Systems Manager, and what a running application receives is read where that
/// application reads it.
fn router_with_documents() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::appconfig_workflow::router_on(&engine);
    router.register_service(
        service_com_amazonaws_ssm_amazonssm::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_appconfigdata_appconfigdata::EmulatedService::new(engine),
    );
    router
}

/// One Systems Manager `awsJson1_1` RPC (service shape `AmazonSSM`). The router picks the
/// service by the credential scope, so this call carries `ssm`'s rather than AppConfig's.
async fn ssm(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    let host = format!("ssm.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.clone())
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .header("content-type", SSM_CONTENT_TYPE)
        .header("x-amz-target", format!("AmazonSSM.{operation}"))
        .body(bytes::Bytes::from(body.to_string().into_bytes()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// The schema document a configuration document names, created once per row.
async fn given_schema_document(router: &MultiServiceRouter, case: &str, name: &str) {
    let answered = ssm(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "Content": DOCUMENT_SCHEMA,
            "DocumentType": CONFIGURATION_SCHEMA,
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: CreateDocument({name:?}) must succeed, got {} / {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
}

/// Create the row's configuration document, answering the version number the create minted.
async fn create_document(router: &MultiServiceRouter, case: &str, row: &Row, schema: &str) -> String {
    let answered = ssm(
        router,
        "CreateDocument",
        &json!({
            "Name": row.document_name,
            "Content": row.first,
            "DocumentType": CONFIGURATION,
            "DocumentFormat": row.format,
            "Requires": [{ "Name": schema }],
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: CreateDocument({:?}) must succeed, got {} / {}",
        row.document_name,
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    document_version(case, "CreateDocument", &answered)
}

/// Append one version to the row's document, answering the version number it minted.
async fn update_document(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
    content: &str,
) -> String {
    let answered = ssm(
        router,
        "UpdateDocument",
        &json!({
            "Name": row.document_name,
            "Content": content,
            "DocumentFormat": row.format,
            "DocumentVersion": "$LATEST",
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: UpdateDocument({:?}) must succeed, got {} / {}",
        row.document_name,
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    document_version(case, "UpdateDocument", &answered)
}

/// The `DocumentVersion` a write answered.
fn document_version(case: &str, operation: &str, answered: &Answer) -> String {
    answered.json()["DocumentDescription"]["DocumentVersion"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: {operation} answered no DocumentVersion: {}",
                String::from_utf8_lossy(&answered.body)
            )
        })
}

/// What Systems Manager itself holds for one version of the row's document: the source of truth
/// every assertion below is grounded in, so nothing here can pass against a document whose
/// version was never written.
async fn content_at_the_source(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
    version: &str,
) -> String {
    let answered = ssm(
        router,
        "GetDocument",
        &json!({
            "Name": row.document_name,
            "DocumentVersion": version,
            // "Returns the document in the specified format": a read that names no format is
            // answered the document rendered as JSON, so the format the version was written in
            // is the one asked for here.
            "DocumentFormat": row.format,
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: GetDocument({:?}, {version:?}) must succeed, got {} / {}",
        row.document_name,
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    answered.string("Content").unwrap_or_else(|| {
        panic!(
            "case {case:?}: GetDocument({:?}, {version:?}) answered no Content: {}",
            row.document_name,
            String::from_utf8_lossy(&answered.body)
        )
    })
}

/// The `LocationUri` the row's profile points at.
fn location_uri(row: &Row) -> String {
    if row.by_arn {
        format!(
            "arn:aws:ssm:{REGION}:{}:document/{}",
            crate::appconfig_workflow::account(),
            row.document_name
        )
    } else {
        format!("ssm-document://{}", row.document_name)
    }
}

/// `GetConfiguration` of the deployed configuration.
async fn get_configuration(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    profile: &str,
) -> Answer {
    send(
        router,
        "GET",
        &format!(
            "/applications/{application}/environments/{environment}/configurations/{profile}\
             ?client_id=test-client"
        ),
        JSON_CONTENT_TYPE,
        Vec::new(),
        &[],
    )
    .await
}

/// RULE (above), at the reader of a deployed configuration: what a document-backed profile
/// serves is the content of the document version the deployment named, described by the media
/// type of that version's format and reported under that version's number — and a LATER version
/// of the same document leaves the deployed one in service, because a deployment names one
/// version and an update appends another.
#[tokio::test]
async fn a_deployed_document_version_is_served_as_the_configuration() {
    let router = router_with_documents();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let schema = format!("AppConfigSourceSchema{index}");
        given_schema_document(&router, case, &schema).await;
        let first = create_document(&router, case, row, &schema).await;
        assert_eq!(
            content_at_the_source(&router, case, row, &first).await,
            row.first,
            "case {case:?}: the source must hold the content that was written"
        );

        let application = create_application(&router, &format!("document-source-app-{index}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let strategy =
            instant_deployment_strategy(&router, &format!("instant-document-{index}")).await;
        let profile = create_profile_from(
            &router,
            &application,
            case,
            &json!({
                "Name": format!("document-source-profile-{index}"),
                "LocationUri": location_uri(row),
                "RetrievalRoleArn": RETRIEVAL_ROLE,
                "Type": "AWS.Freeform",
            }),
        )
        .await
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: the profile answered no Id"));

        let started = json_call(
            &router,
            "POST",
            &format!("/applications/{application}/environments/{environment}/deployments"),
            &json!({
                "DeploymentStrategyId": strategy,
                "ConfigurationProfileId": profile,
                "ConfigurationVersion": first,
            }),
        )
        .await;
        assert_eq!(
            started.status,
            201,
            "case {case:?}: StartDeployment({first:?}) must be accepted, got {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let settled = deployment_in_state(
            &router,
            case,
            &application,
            &environment,
            1,
            TERMINAL_DEPLOYMENT_STATES,
        )
        .await;
        assert_eq!(
            settled["State"],
            json!("COMPLETE"),
            "case {case:?}: the deployment must complete, got {settled}"
        );

        // A later version of the same document: the deployment named the first one, so this
        // must not change what is served.
        let second = update_document(&router, case, row, row.second).await;
        assert_ne!(
            second, first,
            "case {case:?}: the update must mint a version of its own"
        );

        let read = get_configuration(&router, &application, &environment, &profile).await;
        assert_eq!(
            (
                read.status,
                String::from_utf8_lossy(&read.body).to_string(),
                read.header("Configuration-Version"),
                read.header("Content-Type"),
            ),
            (
                200,
                row.first.to_string(),
                Some(first.clone()),
                Some(row.content_type.to_string()),
            ),
            "case {case:?}: GetConfiguration must serve the deployed document version's content \
             under its own number and media type, got {} / {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}

/// RULE (the same resolution, at the control plane's own reader of a candidate version): the
/// content `ValidateConfiguration` judges is the content the named DOCUMENT VERSION has at the
/// source, so a version the profile's validators admit answers the modelled empty 204, one they
/// reject is refused `BadRequestException`, and a version the document does not hold is reported
/// as a configuration version that could not be retrieved from the location.
#[tokio::test]
async fn a_document_sourced_candidate_is_judged_at_the_named_version() {
    let router = router_with_documents();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let schema = format!("JudgedSourceSchema{index}");
        given_schema_document(&router, case, &schema).await;
        let admitted = create_document(&router, case, row, &schema).await;
        let rejected = update_document(&router, case, row, row.second).await;

        let application = create_application(&router, &format!("document-judged-app-{index}")).await;
        let profile = create_profile_from(
            &router,
            &application,
            case,
            &json!({
                "Name": format!("document-judged-profile-{index}"),
                "LocationUri": location_uri(row),
                "RetrievalRoleArn": RETRIEVAL_ROLE,
                "Type": "AWS.Freeform",
                "Validators": [{ "Type": "JSON_SCHEMA", "Content": row.validator_schema }],
            }),
        )
        .await
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: the profile answered no Id"));

        let judged = crate::validate_configuration_verdict::validate_configuration(
            &router,
            &application,
            &profile,
            &admitted,
        )
        .await;
        assert_eq!(
            judged.status,
            204,
            "case {case:?}: ValidateConfiguration of version {admitted:?} must answer the modelled \
             204, got {} / {}",
            judged.status,
            String::from_utf8_lossy(&judged.body)
        );

        let judged = crate::validate_configuration_verdict::validate_configuration(
            &router,
            &application,
            &profile,
            &rejected,
        )
        .await;
        assert_eq!(
            (judged.status, judged.error_code().ends_with("BadRequestException")),
            (400, true),
            "case {case:?}: ValidateConfiguration of version {rejected:?} must be refused 400 \
             BadRequestException, got {} / {}",
            judged.status,
            String::from_utf8_lossy(&judged.body)
        );

        // A version the document does not hold: there is no configuration at the source to
        // judge, which is reported as the version that could not be retrieved from the
        // location rather than as a verdict of the validators.
        let never_minted = "99";
        let judged = crate::validate_configuration_verdict::validate_configuration(
            &router,
            &application,
            &profile,
            never_minted,
        )
        .await;
        let message = judged.string("Message").unwrap_or_default();
        assert_eq!(
            (
                judged.status,
                judged.error_code().ends_with("ResourceNotFoundException"),
                message.starts_with(&format!(
                    "Configuration version '{never_minted}' of configuration profile '{profile}' \
                     could not be retrieved from {}",
                    location_uri(row)
                )),
            ),
            (404, true, true),
            "case {case:?}: ValidateConfiguration of a version the document does not hold must \
             report what it could not retrieve, got {} / {message:?}",
            judged.status
        );
    }
}
