// SPDX-License-Identifier: CC0-1.0

//! The API-LEVEL `x-amazon-apigateway-*` extensions of an imported OpenAPI document reach
//! the API the import provisions.
//!
//! The rule under test, one level above the recorded case:
//!
//! > The imported document is the source of truth for an API provisioned from it, so every
//! > API-LEVEL `x-amazon-apigateway-*` extension the document declares — the API key source,
//! > the compression threshold, the endpoint configuration and the resource policy — is a
//! > setting of the created API, and a setting the document declares nothing for keeps the
//! > value the API would have had anyway. A declared value the member cannot stand for at
//! > all is reported as a warning of the import rather than stored, while a value the member
//! > CAN stand for but which lies outside its own published range refuses the whole
//! > definition with that member's own sentence and creates nothing.
//!
//! Every case drives the real wire path — `POST /restapis?mode=import` and
//! `PUT /restapis/{restApiId}` through the multi-service router — so what is asserted is what
//! a client sees, and every created API is read BACK through `GetRestApi`: the rule is about
//! the stored API, not only about the import's own body. The emulator, the import call and
//! the policy decoding are this crate's existing harness.
//!
//! The rows differ along what the rule generalises over: which extensions a document
//! declares, both values of the API key source, the compression size at each published bound
//! and past it, the two spellings a resource policy's resources are written in, the two
//! dialects (OpenAPI 3 and Swagger 2.0) and the two forms a definition is written in (JSON
//! and YAML).

use serde_json::{json, Value};

use crate::execute_api_data_plane::{policy_document_of, stored_policy_document};
use crate::rest_api_create_from_import::{import, import_created};
use crate::rest_api_lifecycle::{assert_failure, page_items, string_member, Answer, Gateway};

/// The Region the shared control-plane harness scopes its requests to, and so the Region of
/// the method ARNs a stored resource policy names.
const REGION: &str = "us-east-1";

/// The defaults a `RestApi` created with none of these settings carries: `apiKeySource`
/// "HEADER to read the API key from the X-API-Key header of a request", and
/// `disableExecuteApiEndpoint` "@default false".
const DEFAULT_API_KEY_SOURCE: &str = "HEADER";

/// The window `minimumCompressionSize` publishes: "non-negative between 0 and 10485760 (10M)
/// bytes, inclusive".
const MIN_COMPRESSION_SIZE: i64 = 0;
const MAX_COMPRESSION_SIZE: i64 = 10_485_760;

/// The sentence a `minimumCompressionSize` outside that window is refused with: fixed text
/// naming the member's own published bounds, quoting the rejected size back nowhere — the
/// same sentence the operations that take the member as a request member answer with.
const INVALID_COMPRESSION_SIZE: &str =
    "Invalid minimum compression size, must be between 0 and 10485760";

/// `arn:aws:execute-api:{region}:{account}:{api-id}`, which the `execute-api:/…` shorthand's
/// own leading `/` follows in a stored document.
fn arn_prefix(api: &str) -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{account}:{api}",
        account = ::engine::emulator_account_id()
    )
}

/// A resource policy denying the invoke to every principal, with `resource` as its one
/// `Resource` element — the class of document the extension carries.
fn deny_invoke(resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": "execute-api:Invoke",
            "Resource": resource,
        }],
    })
}

/// An OpenAPI 3 definition declaring `extensions` at the DOCUMENT ROOT, written out by hand
/// rather than through `serde_json::Map`: the document's own key order is what the import
/// walks.
fn json_definition(extensions: &[(&str, Value)]) -> String {
    titled_json_definition("api-level", extensions)
}

/// The same document under `title`, so a document whose import is REFUSED can be looked for
/// in the account by the name the API would have been created under.
fn titled_json_definition(title: &str, extensions: &[(&str, Value)]) -> String {
    let mut members: Vec<String> = vec![
        "\"openapi\": \"3.0.1\"".to_string(),
        format!("\"info\": {{\"title\": \"{title}\", \"version\": \"2026-01-01\"}}"),
    ];
    for (key, value) in extensions {
        members.push(format!("\"{key}\": {value}"));
    }
    members.push("\"paths\": {\"/pets\": {\"get\": {}}}".to_string());
    format!("{{{}}}", members.join(", "))
}

/// The same document in the Swagger 2.0 dialect, which declares its version under `swagger`.
fn swagger_definition(extensions: &[(&str, Value)]) -> String {
    titled_swagger_definition("api-level", extensions)
}

/// [`titled_json_definition`] in the Swagger 2.0 dialect.
fn titled_swagger_definition(title: &str, extensions: &[(&str, Value)]) -> String {
    titled_json_definition(title, extensions)
        .replacen("\"openapi\": \"3.0.1\"", "\"swagger\": \"2.0\"", 1)
}

/// The same document written in YAML — the other form `body` documents ("only OpenAPI
/// definition JSON/YAML files are supported"). A YAML mapping admits JSON flow style for its
/// values, so each extension is written as the one-line flow mapping it is.
fn yaml_definition(extensions: &[(&str, Value)]) -> String {
    titled_yaml_definition("api-level", extensions)
}

/// [`titled_json_definition`] written in YAML.
fn titled_yaml_definition(title: &str, extensions: &[(&str, Value)]) -> String {
    let mut text = format!("openapi: 3.0.1\ninfo:\n  title: {title}\n  version: '2026-01-01'\n");
    for (key, value) in extensions {
        text.push_str(&format!("{key}: {value}\n"));
    }
    text.push_str("paths:\n  \"/pets\":\n    get: {}\n");
    text
}

/// One row of the settings table: the case's name, the API-level extensions the document
/// declares, and the settings the created API must report for them.
type SettingsCase<'a> = (&'a str, Vec<(&'a str, Value)>, Settings);

/// One row of the warning table: the case's name, the API-level extensions the document
/// declares, and the member the warning has to name.
type WarningCase<'a> = (&'a str, Vec<(&'a str, Value)>, &'a str);

/// What the created API must report for the settings this suite is about.
#[derive(Debug, PartialEq, Eq)]
struct Settings {
    api_key_source: Option<String>,
    disable_execute_api_endpoint: Option<bool>,
    minimum_compression_size: Option<i64>,
    vpc_endpoint_ids: Option<Vec<String>>,
}

impl Settings {
    /// The four members as a `RestApi` body reports them.
    fn of(body: &Value) -> Self {
        Self {
            api_key_source: body["apiKeySource"].as_str().map(str::to_owned),
            disable_execute_api_endpoint: body["disableExecuteApiEndpoint"].as_bool(),
            minimum_compression_size: body["minimumCompressionSize"].as_i64(),
            vpc_endpoint_ids: body["endpointConfiguration"]["vpcEndpointIds"]
                .as_array()
                .map(|ids| {
                    ids.iter()
                        .filter_map(|id| id.as_str().map(str::to_owned))
                        .collect()
                }),
        }
    }

    /// The settings an API created with none of these extensions carries.
    fn defaults() -> Self {
        Self {
            api_key_source: Some(DEFAULT_API_KEY_SOURCE.to_string()),
            disable_execute_api_endpoint: Some(false),
            minimum_compression_size: None,
            vpc_endpoint_ids: None,
        }
    }

    /// The same settings with `apiKeySource` as `source`.
    fn with_key_source(mut self, source: &str) -> Self {
        self.api_key_source = Some(source.to_string());
        self
    }

    /// The same settings with the execute-api endpoint disabled (or not) as the document says.
    fn with_execute_api_disabled(mut self, disabled: bool) -> Self {
        self.disable_execute_api_endpoint = Some(disabled);
        self
    }

    /// The same settings with `minimumCompressionSize` as `size`.
    fn with_compression_size(mut self, size: i64) -> Self {
        self.minimum_compression_size = Some(size);
        self
    }

    /// The same settings with the endpoint's `vpcEndpointIds` as `ids`.
    fn with_vpc_endpoint_ids(mut self, ids: &[&str]) -> Self {
        self.vpc_endpoint_ids = Some(ids.iter().map(|id| (*id).to_string()).collect());
        self
    }
}

/// Read `api` back through `GetRestApi`, asserting the modelled 200.
async fn read_api(gateway: &Gateway, api: &str, case: &str) -> Value {
    let read = gateway.call("GET", &format!("/restapis/{api}"), None).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetRestApi expected 200, got {} with {:?}",
        read.status, read.body
    );
    read.body
}

/// Assert that `body` carries `document` as its stringified `policy`, normalized against
/// `api`'s own ARN prefix.
fn assert_policy(body: &Value, api: &str, document: &Value, case: &str) {
    let reported = string_member(body, "policy", case);
    let decoded = policy_document_of(&reported, case);
    let expected = stored_policy_document(document, &arn_prefix(api));
    assert_eq!(
        decoded, expected,
        "case {case:?}: expected the imported resource policy {expected:?}, got {decoded:?}"
    );
}

#[tokio::test]
async fn an_imported_documents_api_level_extensions_are_the_created_apis_settings() {
    let gateway = Gateway::new();

    // Rows differ along WHICH extensions the document declares and along the values each
    // carries: both API key sources, each published compression bound, the endpoint
    // configuration either way, the endpoint ids it may also carry, and a document declaring
    // none of them at all.
    let rows: Vec<SettingsCase> = vec![
        (
            "every API-level extension at once",
            vec![
                ("x-amazon-apigateway-api-key-source", json!("AUTHORIZER")),
                ("x-amazon-apigateway-minimum-compression-size", json!(2048)),
                (
                    "x-amazon-apigateway-endpoint-configuration",
                    json!({ "disableExecuteApiEndpoint": true }),
                ),
            ],
            Settings::defaults()
                .with_key_source("AUTHORIZER")
                .with_compression_size(2048)
                .with_execute_api_disabled(true),
        ),
        (
            "the other API key source",
            vec![("x-amazon-apigateway-api-key-source", json!("HEADER"))],
            Settings::defaults().with_key_source("HEADER"),
        ),
        (
            "an endpoint configuration that disables nothing",
            vec![(
                "x-amazon-apigateway-endpoint-configuration",
                json!({ "disableExecuteApiEndpoint": false }),
            )],
            Settings::defaults().with_execute_api_disabled(false),
        ),
        (
            "the smallest published compression size",
            vec![(
                "x-amazon-apigateway-minimum-compression-size",
                json!(MIN_COMPRESSION_SIZE),
            )],
            Settings::defaults().with_compression_size(MIN_COMPRESSION_SIZE),
        ),
        (
            "the largest published compression size",
            vec![(
                "x-amazon-apigateway-minimum-compression-size",
                json!(MAX_COMPRESSION_SIZE),
            )],
            Settings::defaults().with_compression_size(MAX_COMPRESSION_SIZE),
        ),
        (
            "no API-level extension at all",
            Vec::new(),
            Settings::defaults(),
        ),
    ];

    for (case, extensions, expected) in &rows {
        // The same extensions in each dialect and each form a definition is written in, so
        // what is carried over is the DOCUMENT's own declaration rather than one spelling of
        // it.
        for (form, body) in [
            ("openapi 3 JSON", json_definition(extensions)),
            ("swagger 2.0 JSON", swagger_definition(extensions)),
            ("openapi 3 YAML", yaml_definition(extensions)),
        ] {
            let case = format!("{case} ({form})");
            let created = import_created(&gateway, &case, &body).await;
            let reported = Settings::of(&created);
            assert_eq!(
                &reported, expected,
                "case {case:?}: expected ImportRestApi to report {expected:?}, got {reported:?}"
            );
            // The import carried nothing it could not apply, so it reports no warning.
            assert_eq!(
                created["warnings"],
                Value::Null,
                "case {case:?}: expected no import warning, got {:?}",
                created["warnings"]
            );

            // Round trip: the STORED API is what a later read serves, which is what makes the
            // imported configuration the API's rather than this one answer's.
            let api = string_member(&created, "id", &case);
            let read = read_api(&gateway, &api, &case).await;
            let served = Settings::of(&read);
            assert_eq!(
                &served, expected,
                "case {case:?}: expected GetRestApi to report {expected:?}, got {served:?}"
            );
        }
    }

    // The VPC ENDPOINT IDS the same extension carries are the created API's too — asserted
    // apart from the rows above because `vpcEndpointIds` "is only supported for `PRIVATE`
    // endpoint type" (`EndpointConfiguration$vpcEndpointIds`): an import that declares one for
    // an API of any other endpoint type is refused, and the endpoint type an import creates an
    // API at is the one its own `parameters` name rather than anything the document declares.
    // The endpoint id resolves against no Amazon EC2 mounted beside this service, which is a
    // hop that could not be made at all and refuses nothing
    // (`crate::private_api_vpc_endpoint_ids` drives the resolved half, with EC2 mounted).
    let endpoint_ids = &["vpce-0123456789abcdef0"];
    let declared = vec![(
        "x-amazon-apigateway-endpoint-configuration",
        json!({ "vpcEndpointIds": endpoint_ids }),
    )];
    let expected = Settings::defaults().with_vpc_endpoint_ids(endpoint_ids);
    for (form, body) in [
        ("openapi 3 JSON", json_definition(&declared)),
        ("swagger 2.0 JSON", swagger_definition(&declared)),
        ("openapi 3 YAML", yaml_definition(&declared)),
    ] {
        let case = format!("the endpoint ids the same extension carries ({form})");
        let answer = crate::rest_api_create_from_import::import(
            &gateway,
            &body,
            false,
            &[("endpointConfigurationTypes", "PRIVATE")],
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case:?}: expected 201 from ImportRestApi, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = Settings::of(&answer.body);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected ImportRestApi to report {expected:?}, got {reported:?}"
        );
        let api = string_member(&answer.body, "id", &case);
        let read = read_api(&gateway, &api, &case).await;
        let served = Settings::of(&read);
        assert_eq!(
            served, expected,
            "case {case:?}: expected GetRestApi to report {expected:?}, got {served:?}"
        );
    }
}

#[tokio::test]
async fn the_imported_resource_policy_is_the_created_apis_policy() {
    let gateway = Gateway::new();

    // Rows differ along the form the document's resources are written in — the shorthand
    // wildcard API Gateway's own examples use, the shorthand naming one method, a value in
    // neither form — and along the spelling the extension carries the document in: the policy
    // document itself, and that document as a string member.
    let documents: Vec<(&str, Value)> = vec![
        ("the shorthand's wildcard", deny_invoke("execute-api:/*")),
        (
            "the shorthand naming one method",
            deny_invoke("execute-api:/test/GET/pets"),
        ),
        ("a value in neither form", deny_invoke("*")),
    ];

    for (case, document) in &documents {
        for (spelling, declared) in [
            ("the document itself", document.clone()),
            (
                "the document as a string member",
                Value::String(document.to_string()),
            ),
        ] {
            let case = format!("{case} ({spelling})");
            let body = json_definition(&[("x-amazon-apigateway-policy", declared)]);
            let created = import_created(&gateway, &case, &body).await;
            let api = string_member(&created, "id", &case);
            assert_policy(&created, &api, document, &case);

            // Round trip: the policy is attached to the API, so a later read reports it.
            let read = read_api(&gateway, &api, &case).await;
            assert_policy(&read, &api, document, &case);
        }
    }

    // A document declaring no policy attaches none, rather than some other API's.
    let case = "no policy extension";
    let created = import_created(&gateway, case, &json_definition(&[])).await;
    assert!(
        created.get("policy").is_none_or(Value::is_null),
        "case {case:?}: expected no policy member, got {:?}",
        created["policy"]
    );
    let api = string_member(&created, "id", case);
    let read = read_api(&gateway, &api, case).await;
    assert!(
        read.get("policy").is_none_or(Value::is_null),
        "case {case:?}: expected GetRestApi to report no policy member, got {:?}",
        read["policy"]
    );
}

#[tokio::test]
async fn an_api_level_extension_outside_its_members_catalog_is_reported_as_a_warning() {
    let gateway = Gateway::new();

    // Rows differ along HOW the declared value misses what the member accepts: a word outside
    // the API key source's two values, that catalog in another case, a size that is no integer
    // at all, a flag that spells neither boolean, and a list entry that is no value at all. The
    // third column is the member the warning has to name. A compression size that IS an integer
    // but lies outside the member's published window is not this class: it refuses the whole
    // import, which
    // `an_imported_compression_size_outside_its_published_window_refuses_the_whole_import`
    // pins.
    let rows: Vec<WarningCase> = vec![
        (
            "a word outside the API key source catalog",
            vec![("x-amazon-apigateway-api-key-source", json!("COOKIE"))],
            "x-amazon-apigateway-api-key-source",
        ),
        (
            "a catalog value in another case",
            vec![("x-amazon-apigateway-api-key-source", json!("authorizer"))],
            "x-amazon-apigateway-api-key-source",
        ),
        (
            "a compression size that is no integer",
            vec![(
                "x-amazon-apigateway-minimum-compression-size",
                json!("plenty"),
            )],
            "x-amazon-apigateway-minimum-compression-size",
        ),
        (
            "a flag that spells neither boolean",
            vec![(
                "x-amazon-apigateway-endpoint-configuration",
                json!({ "disableExecuteApiEndpoint": "yes" }),
            )],
            "disableExecuteApiEndpoint",
        ),
        (
            "an endpoint id that is no value at all",
            vec![(
                "x-amazon-apigateway-endpoint-configuration",
                json!({ "vpcEndpointIds": [{ "id": "vpce-0123456789abcdef0" }] }),
            )],
            "vpcEndpointIds",
        ),
    ];

    for (case, extensions, named) in &rows {
        let body = json_definition(extensions);
        let created = import_created(&gateway, case, &body).await;

        // The value was not carried over, so the API keeps the value it would have had. The
        // endpoint-id row declares the member itself, so only the entry is missing from it.
        let reported = Settings::of(&created);
        let expected = match *named {
            "vpcEndpointIds" => Settings::defaults().with_vpc_endpoint_ids(&[]),
            _ => Settings::defaults(),
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the API to keep {expected:?}, got {reported:?}"
        );

        // ...and the import REPORTS what it could not carry over rather than dropping it
        // silently: one warning naming the member and the value the document declared.
        let warnings: Vec<String> = created["warnings"]
            .as_array()
            .map(|warnings| {
                warnings
                    .iter()
                    .filter_map(|warning| warning.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            warnings.iter().any(|warning| warning.contains(named)),
            "case {case:?}: expected a warning naming {named:?}, got {warnings:?}"
        );

        // `failOnWarnings` is "a query parameter to indicate whether to rollback the API
        // creation (true) or not (false) when a warning is encountered", so the same document
        // is refused under it.
        let refused = import(&gateway, &body, true, &[]).await;
        assert_failure(&refused, 400, "BadRequestException", case);
    }
}

#[tokio::test]
async fn the_endpoint_configurations_flag_is_read_in_either_spelling_of_a_boolean() {
    // A definition's scalars are read as the text they were written in, and the two dialects a
    // definition may be written in differ in CASE: JSON writes a boolean `true`, and YAML's core
    // schema resolves `true`, `True` and `TRUE` to the same value. So the rows differ along the
    // spelling the document writes the flag in — each of YAML's three for each boolean, and
    // JSON's own — and the flag the API must carry for it.
    let gateway = Gateway::new();
    let rows: &[(&str, &str, bool)] = &[
        ("YAML lower case", "true", true),
        ("YAML title case", "True", true),
        ("YAML upper case", "TRUE", true),
        ("YAML lower case, negated", "false", false),
        ("YAML title case, negated", "False", false),
        ("YAML upper case, negated", "FALSE", false),
    ];
    for (case, spelling, expected) in rows {
        // Written out rather than built from a `Value`, because the SPELLING is what the row is
        // about and a JSON value has only one.
        let body = format!(
            "openapi: 3.0.1\ninfo:\n  title: api-level\n  version: '2026-01-01'\n\
             x-amazon-apigateway-endpoint-configuration:\n  disableExecuteApiEndpoint: \
             {spelling}\npaths:\n  \"/pets\":\n    get: {{}}\n"
        );
        let created = import_created(&gateway, case, &body).await;
        assert_eq!(
            created["disableExecuteApiEndpoint"].as_bool(),
            Some(*expected),
            "case {case:?}: expected disableExecuteApiEndpoint {expected}, got {:?}",
            created["disableExecuteApiEndpoint"]
        );
        assert_eq!(
            created["warnings"],
            Value::Null,
            "case {case:?}: expected a spelling of a boolean to be carried over without a \
             warning, got {:?}",
            created["warnings"]
        );
        // Round trip: the stored API carries the flag the document declared.
        let api = string_member(&created, "id", case);
        let read = read_api(&gateway, &api, case).await;
        assert_eq!(
            read["disableExecuteApiEndpoint"].as_bool(),
            Some(*expected),
            "case {case:?}: expected GetRestApi to report {expected}, got {:?}",
            read["disableExecuteApiEndpoint"]
        );
    }
}

#[tokio::test]
async fn put_rest_api_applies_the_same_api_level_extensions() {
    let gateway = Gateway::new();

    // The API starts on the service's own defaults, set by a create that names none of these
    // settings.
    let created = gateway
        .call("POST", "/restapis", Some(json!({ "name": "put-api-level" })))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateRestApi expected 201, got {} with {:?}",
        created.status, created.body
    );
    let api = string_member(&created.body, "id", "the created API");
    assert_eq!(
        Settings::of(&created.body),
        Settings::defaults(),
        "the created API must start on the service's own defaults, got {:?}",
        Settings::of(&created.body)
    );

    let document = deny_invoke("execute-api:/*");
    let declared = vec![
        ("x-amazon-apigateway-api-key-source", json!("AUTHORIZER")),
        ("x-amazon-apigateway-minimum-compression-size", json!(4096)),
        (
            "x-amazon-apigateway-endpoint-configuration",
            json!({ "disableExecuteApiEndpoint": true }),
        ),
        ("x-amazon-apigateway-policy", document.clone()),
    ];
    let expected = Settings::defaults()
        .with_key_source("AUTHORIZER")
        .with_compression_size(4096)
        .with_execute_api_disabled(true);

    // Both documented modes apply the extensions the document declares, exactly as both apply
    // its `info`.
    for mode in ["merge", "overwrite"] {
        let case = format!("mode={mode}");
        let answer = gateway
            .call_raw(
                "PUT",
                &format!("/restapis/{api}?mode={mode}"),
                &json_definition(&declared),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: PutRestApi expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = Settings::of(&answer.body);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected PutRestApi to report {expected:?}, got {reported:?}"
        );
        assert_policy(&answer.body, &api, &document, &case);

        let read = read_api(&gateway, &api, &case).await;
        let served = Settings::of(&read);
        assert_eq!(
            served, expected,
            "case {case:?}: expected GetRestApi to report {expected:?}, got {served:?}"
        );
        assert_policy(&read, &api, &document, &case);
    }

    // A definition that declares none of them leaves every one of them as the API holds it:
    // the document says nothing about the setting, so it changes nothing about it.
    let case = "a definition declaring no API-level extension";
    let answer = gateway
        .call_raw(
            "PUT",
            &format!("/restapis/{api}?mode=overwrite"),
            &json_definition(&[]),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: PutRestApi expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let reported = Settings::of(&answer.body);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the stored settings {expected:?} to stand, got {reported:?}"
    );
    assert_policy(&answer.body, &api, &document, case);
}

/// The `name` of every API the account holds, read through `GetRestApis` on one page wide
/// enough for every API this suite creates (`limit` publishes the `1..=500` window).
async fn api_names(gateway: &Gateway, case: &str) -> Vec<String> {
    let answer = gateway.call("GET", "/restapis?limit=500", None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetRestApis expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    page_items(&answer.body, case)
        .iter()
        .filter_map(|item| item["name"].as_str().map(str::to_owned))
        .collect()
}

/// Assert `answer` is the modelled `BadRequestException` carrying exactly `message`.
fn assert_refusal(answer: &Answer, message: &str, case: &str) {
    assert_failure(answer, 400, "BadRequestException", case);
    assert_eq!(
        answer.body["message"].as_str(),
        Some(message),
        "case {case:?}: expected the message {message:?}, got {:?}",
        answer.body["message"]
    );
}

#[tokio::test]
async fn an_imported_compression_size_outside_its_published_window_refuses_the_whole_import() {
    let gateway = Gateway::new();

    // Source: the `minimumCompressionSize` member's own documentation — compression is enabled
    // "with non-negative between 0 and 10485760 (10M) bytes, inclusive". The rows differ along
    // WHERE the size the document declares falls against that window: each published bound, a
    // size well inside it, each bound overstepped by one, a size far past the maximum, and a
    // magnitude wider than any integer member carries. The third column is whether the import
    // is served.
    let rows: &[(&str, i64, bool)] = &[
        ("the smallest published size", MIN_COMPRESSION_SIZE, true),
        ("a size well inside the window", 262_144, true),
        ("the largest published size", MAX_COMPRESSION_SIZE, true),
        ("one below the smallest", MIN_COMPRESSION_SIZE - 1, false),
        ("one past the largest", MAX_COMPRESSION_SIZE + 1, false),
        ("far past the largest", i64::from(i32::MAX), false),
        (
            "a magnitude no integer member carries",
            i64::from(i32::MAX) + 1,
            false,
        ),
    ];

    for (index, (row, size, served)) in rows.iter().enumerate() {
        let declared = vec![("x-amazon-apigateway-minimum-compression-size", json!(size))];
        // The same declaration in each dialect and each form a definition is written in, so
        // what decides is the size the DOCUMENT declares rather than one spelling of it.
        for (form_index, form) in ["openapi 3 JSON", "swagger 2.0 JSON", "openapi 3 YAML"]
            .iter()
            .enumerate()
        {
            // A title of its own per case, so the account can be asked whether the document
            // left an API behind under the name it would have been created with.
            let title = format!("compression-{index}-{form_index}");
            let body = match form_index {
                0 => titled_json_definition(&title, &declared),
                1 => titled_swagger_definition(&title, &declared),
                _ => titled_yaml_definition(&title, &declared),
            };
            let case = format!("{row} ({size}, {form})");
            let answer = import(&gateway, &body, false, &[]).await;

            if !*served {
                // The document states a threshold the service does not take, so the whole
                // import is refused with the member's own sentence...
                assert_refusal(&answer, INVALID_COMPRESSION_SIZE, &case);
                // ...and nothing is created: the account holds no API under the refused
                // document's title.
                let names = api_names(&gateway, &case).await;
                assert!(
                    !names.contains(&title),
                    "case {case:?}: expected no API named {title:?} after the refusal, got \
                     {names:?}"
                );
                continue;
            }

            assert_eq!(
                answer.status, 201,
                "case {case:?}: ImportRestApi expected 201, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body["minimumCompressionSize"].as_i64(),
                Some(*size),
                "case {case:?}: expected the created API to carry minimumCompressionSize \
                 {size}, got {:?}",
                answer.body["minimumCompressionSize"]
            );
            assert_eq!(
                answer.body["warnings"],
                Value::Null,
                "case {case:?}: expected a size inside the window to be carried over without a \
                 warning, got {:?}",
                answer.body["warnings"]
            );

            // Round trip: the threshold is the STORED API's, which is what a later read and
            // every deployment of the API go on.
            let api = string_member(&answer.body, "id", &case);
            let read = read_api(&gateway, &api, &case).await;
            assert_eq!(
                read["minimumCompressionSize"].as_i64(),
                Some(*size),
                "case {case:?}: expected GetRestApi to report minimumCompressionSize {size}, \
                 got {:?}",
                read["minimumCompressionSize"]
            );
        }
    }
}

#[tokio::test]
async fn put_rest_api_refuses_a_compression_size_outside_the_same_window() {
    // `PutRestApi` reads the same `body` member through the same definition reader, so a
    // document declaring a threshold the member does not take is refused there too — and the
    // API keeps the threshold it already held, because a refused update changes nothing.
    let gateway = Gateway::new();
    let created = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({ "name": "put-compression", "minimumCompressionSize": 2048 })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "CreateRestApi expected 201, got {} with {:?}",
        created.status, created.body
    );
    let api = string_member(&created.body, "id", "the created API");

    for (row, size) in [
        ("one below the smallest", MIN_COMPRESSION_SIZE - 1),
        ("one past the largest", MAX_COMPRESSION_SIZE + 1),
        ("far past the largest", i64::from(i32::MAX)),
    ] {
        for mode in ["merge", "overwrite"] {
            let case = format!("{row} ({size}, mode={mode})");
            let body = json_definition(&[(
                "x-amazon-apigateway-minimum-compression-size",
                json!(size),
            )]);
            let answer = gateway
                .call_raw("PUT", &format!("/restapis/{api}?mode={mode}"), &body)
                .await;
            assert_refusal(&answer, INVALID_COMPRESSION_SIZE, &case);

            let read = read_api(&gateway, &api, &case).await;
            assert_eq!(
                read["minimumCompressionSize"].as_i64(),
                Some(2048),
                "case {case:?}: expected the stored threshold 2048 to stand, got {:?}",
                read["minimumCompressionSize"]
            );
        }
    }

    // The window's own bounds still reach the API through the same operation.
    for size in [MIN_COMPRESSION_SIZE, MAX_COMPRESSION_SIZE] {
        let case = format!("PutRestApi(minimumCompressionSize={size})");
        let body = json_definition(&[(
            "x-amazon-apigateway-minimum-compression-size",
            json!(size),
        )]);
        let answer = gateway
            .call_raw("PUT", &format!("/restapis/{api}?mode=overwrite"), &body)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: PutRestApi expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let read = read_api(&gateway, &api, &case).await;
        assert_eq!(
            read["minimumCompressionSize"].as_i64(),
            Some(size),
            "case {case:?}: expected GetRestApi to report {size}, got {:?}",
            read["minimumCompressionSize"]
        );
    }
}
