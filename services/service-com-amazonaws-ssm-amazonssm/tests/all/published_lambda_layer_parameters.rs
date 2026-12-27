// SPDX-License-Identifier: CC0-1.0

//! The AWS-published parameters that carry the ARN of a LAMBDA LAYER AWS publishes, end to end
//! over both front doors.
//!
//! RULE under test: a name of AWS's published `/aws/service` hierarchy is readable by any
//! caller without having written anything, so a name AWS publishes a layer version's ARN under
//! is ANSWERED — HTTP 200 with the requested name echoed verbatim, `Type` `String` and a
//! `Value` that is the layer-version ARN of the Region the read was signed for
//! (`arn:aws:lambda:<region>:<12-digit account>:layer:<layer name>:<version>`) — and the
//! version that ARN names is one AWS Lambda itself serves, so the by-ARN read resolves it and
//! reports the architecture its build declares. Only the names AWS publishes under that
//! hierarchy are served: another leaf of the very same namespace is the ordinary miss, refused
//! `ParameterNotFound` by the single read and reported among `InvalidParameters` by the batch
//! read.
//!
//! What grounds it: the layer ARN of an AWS-published Lambda layer is resolved by NAME instead
//! of pinned, which is what makes a template Region-portable — the AWS Parameters and Secrets
//! Lambda Extension is advertised under
//! `/aws/service/aws-parameters-and-secrets-lambda-extension/<architecture>/latest` (AWS
//! Secrets Manager User Guide, "Use AWS Secrets Manager secrets in AWS Lambda functions") and
//! the AWS Cloud Extensions runtime layer under
//! `/aws/service/aws-cloudextensions/lambda-layer-<architecture>`. `GetParameter`'s modelled
//! errors are `InternalServerError`, `InvalidKeyId`, `ParameterNotFound` and
//! `ParameterVersionNotFound` (`smithy_query(query="operation", operation="GetParameter")`),
//! of which `ParameterNotFound` is the refusal for a name that does not exist — so it is never
//! the answer for a name AWS publishes. The ARN form is `LayerVersionArn`'s own pattern
//! (`smithy_query(query="operation", operation="GetLayerVersionByArn")` in the Lambda model).
//!
//! The rows differ along what the rule generalises over: WHICH publisher advertises the layer,
//! WHICH name form that publisher uses (an architecture level with a newest-version leaf, a
//! single leaf naming what is published and its architecture), WHICH architecture the name
//! addresses, which spelling of an architecture the level carries, and WHICH Region the read is
//! signed for.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for Parameter Store, and a
//! `restJson1` `GET /2018-10-31/layers?find=LayerVersion` for the AWS Lambda read. Nothing
//! reaches into a state struct.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::parameter_store::{call_in_region, error_code, error_message, REGION};

/// The `ParameterType` a published parameter carries, from the modelled enum
/// (`smithy_query(query="shape", shape="ParameterType")`).
const PUBLISHED_TYPE: &str = "String";

/// The hierarchy the AWS Parameters and Secrets Lambda Extension's layer ARN is published
/// under, as the guide section in this module's header spells it.
const EXTENSION_NAMESPACE: &str = "/aws/service/aws-parameters-and-secrets-lambda-extension";

/// The hierarchy the AWS Cloud Extensions runtime layer's ARN is published under.
const CLOUD_EXTENSIONS_NAMESPACE: &str = "/aws/service/aws-cloudextensions";

/// The Regions the reads below are signed for: commercial Region codes spanning the
/// geographies an endpoint is addressed by. A published layer is published into every Region,
/// so the ARN a read answers is a version of the Region that read reached.
const REGIONS: &[&str] = &[REGION, "us-east-1", "eu-central-1", "ap-southeast-2"];

/// One published name to read.
struct Published {
    /// What it is, for a case label.
    case: &'static str,
    /// The hierarchy the name lies in — its publisher's own.
    namespace: &'static str,
    /// The name as a client asks for it.
    name: &'static str,
    /// The `Architecture` the addressed build declares, as the Lambda model's own enum spells
    /// it (`smithy_query(query="shape", shape="Architecture")`: `x86_64`, `arm64`).
    architecture: &'static str,
}

/// The published names the suites below read.
///
/// SOURCE: the two hierarchies named in this module's header, over both architectures each
/// publisher advertises a build for and both spellings of the 64-bit x86 architecture level the
/// extension's hierarchy carries.
const PUBLISHED: &[Published] = &[
    Published {
        case: "the Cloud Extensions runtime layer for 64-bit x86",
        namespace: CLOUD_EXTENSIONS_NAMESPACE,
        name: "/aws/service/aws-cloudextensions/lambda-layer-x86_64",
        architecture: "x86_64",
    },
    Published {
        case: "the Cloud Extensions runtime layer for 64-bit Arm",
        namespace: CLOUD_EXTENSIONS_NAMESPACE,
        name: "/aws/service/aws-cloudextensions/lambda-layer-arm64",
        architecture: "arm64",
    },
    Published {
        case: "the parameters and secrets extension, 64-bit x86 under the short spelling",
        namespace: EXTENSION_NAMESPACE,
        name: "/aws/service/aws-parameters-and-secrets-lambda-extension/x86/latest",
        architecture: "x86_64",
    },
    Published {
        case: "the parameters and secrets extension, 64-bit x86 under the enum's spelling",
        namespace: EXTENSION_NAMESPACE,
        name: "/aws/service/aws-parameters-and-secrets-lambda-extension/x86_64/latest",
        architecture: "x86_64",
    },
    Published {
        case: "the parameters and secrets extension, 64-bit Arm",
        namespace: EXTENSION_NAMESPACE,
        name: "/aws/service/aws-parameters-and-secrets-lambda-extension/arm64/latest",
        architecture: "arm64",
    },
];

/// Names of those very namespaces that no publisher publishes anything under: an architecture
/// no build is published for, a level above a published name, and a newest-version leaf spelled
/// otherwise — so the miss is the NAME missing rather than the namespace being closed.
const UNPUBLISHED: &[(&str, &str)] = &[
    (
        "an architecture the Cloud Extensions runtime has no build for",
        "/aws/service/aws-cloudextensions/lambda-layer-sparc64",
    ),
    (
        "the Cloud Extensions leaf without its architecture",
        "/aws/service/aws-cloudextensions/lambda-layer",
    ),
    (
        "an architecture the extension has no build for",
        "/aws/service/aws-parameters-and-secrets-lambda-extension/sparc64/latest",
    ),
    (
        "a version leaf the extension's hierarchy does not publish",
        "/aws/service/aws-parameters-and-secrets-lambda-extension/x86_64/previous",
    ),
];

/// A router with Parameter Store AND AWS Lambda mounted on ONE shared engine.
///
/// Lambda is there because the names these suites read advertise ITS layer versions: the ARN a
/// read of the `/aws` hierarchy answers is the ARN of a version that service serves, and the
/// suites below check both sides of that through each service's own front door.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what these tests are about; the router still reads the SigV4
    // credential scope, which is where each call's Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    router
}

/// `GetParameter` for `name`, signed for `region`: `(status, body)`.
async fn read(router: &MultiServiceRouter, region: &str, name: &str) -> (u16, Value) {
    call_in_region(router, region, "GetParameter", &json!({ "Name": name })).await
}

/// The `Parameter` a served read of `name` reports, asserting it was served.
async fn read_published(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
) -> Value {
    let (status, body) = read(router, region, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetParameter for {name} in {region}, got \
         {status} with {body}"
    );
    body["Parameter"].clone()
}

/// `GetParameters` for `names`, signed for `region`: `(the reported names, InvalidParameters)`.
async fn batch(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    names: &[String],
) -> (Vec<String>, Vec<String>) {
    let (status, body) =
        call_in_region(router, region, "GetParameters", &json!({ "Names": names })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetParameters for {names:?}, got {status} with \
         {body}"
    );
    let strings = |member: &str, key: Option<&str>| -> Vec<String> {
        body[member]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: GetParameters reports {member}: {body}"))
            .iter()
            .map(|entry| match key {
                Some(key) => entry[key].as_str().unwrap_or_default().to_string(),
                None => entry.as_str().unwrap_or_default().to_string(),
            })
            .collect()
    };
    (
        strings("Parameters", Some("Name")),
        strings("InvalidParameters", None),
    )
}

/// Every parameter a recursive hierarchy read of `path` reports, paging the way a client's
/// paginator walks it.
async fn listing(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    path: &str,
) -> Vec<String> {
    let mut reported: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({ "Path": path, "Recursive": true });
        if let Some(resume) = &token {
            request["NextToken"] = json!(resume);
        }
        let (status, body) =
            call_in_region(router, region, "GetParametersByPath", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetParametersByPath {request}, got {status} \
             with {body}"
        );
        for parameter in body["Parameters"].as_array().cloned().unwrap_or_default() {
            reported.push(parameter["Name"].as_str().unwrap_or_default().to_string());
        }
        match body["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
        assert!(
            reported.len() < 1_000,
            "case {case:?}: GetParametersByPath {path} kept handing out tokens past {} names",
            reported.len()
        );
    }
    reported
}

/// `GetLayerVersionByArn`, whose `Arn` member is bound to the `Arn` query parameter of
/// `GET /2018-10-31/layers?find=LayerVersion`: `(status, body)`.
async fn layer_version_by_arn(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> (u16, Value) {
    let encoded = arn.replace(':', "%3A").replace('/', "%2F");
    let host = format!("lambda.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!(
            "https://{host}/2018-10-31/layers?find=LayerVersion&Arn={encoded}"
        ))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{region}/lambda/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The `(region, account, layer name, version)` a layer-version ARN names, or `None` when
/// `value` is not of that form.
///
/// SOURCE: `LayerVersionArn`'s own pattern, whose account-held form is
/// `arn:<partition>:lambda:<region>:<12-digit account>:layer:<layer name>:<version>` with the
/// layer name spelled `[a-zA-Z0-9-_]+`
/// (`smithy_query(query="operation", operation="GetLayerVersionByArn")` in the Lambda model).
fn layer_version_parts(value: &str) -> Option<(String, String, String, i64)> {
    let parts: Vec<&str> = value.split(':').collect();
    if parts.len() != 8 || parts[0] != "arn" || parts[1] != "aws" || parts[2] != "lambda" {
        return None;
    }
    if parts[5] != "layer" {
        return None;
    }
    let account = parts[4];
    if account.len() != 12 || !account.chars().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let layer = parts[6];
    if layer.is_empty()
        || !layer
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let version = parts[7].parse::<i64>().ok().filter(|version| *version > 0)?;
    Some((
        parts[3].to_string(),
        account.to_string(),
        layer.to_string(),
        version,
    ))
}

/// RULE: every published name resolves, in every Region, as a `String` parameter whose value is
/// a layer-version ARN of the Region the read was signed for — and whose name is the one asked
/// for, so nothing of the request decides anything but which name was read.
#[tokio::test]
async fn every_published_layer_parameter_resolves_to_a_layer_version_arn() {
    let router = emulator();

    for row in PUBLISHED {
        for region in REGIONS {
            let case = format!("{} in {region}", row.case);
            let parameter = read_published(&router, &case, region, row.name).await;
            assert_eq!(
                parameter["Name"].as_str(),
                Some(row.name),
                "case {case:?}: expected the requested name echoed verbatim, got {parameter}"
            );
            assert_eq!(
                parameter["Type"].as_str(),
                Some(PUBLISHED_TYPE),
                "case {case:?}: expected Type {PUBLISHED_TYPE}, got {parameter}"
            );
            let value = parameter["Value"].as_str().unwrap_or_default();
            let parts = layer_version_parts(value).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a layer version ARN as the value, got {value:?}"
                )
            });
            assert_eq!(
                parts.0, *region,
                "case {case:?}: expected the ARN of this Region's version, got {value:?}"
            );
        }
    }
}

/// RULE: the version a published name advertises is one AWS Lambda serves — the by-ARN read
/// resolves exactly that ARN and reports the architecture the addressed build declares — so the
/// name cannot advertise a version no function could mount.
#[tokio::test]
async fn the_advertised_version_is_one_lambda_serves() {
    let router = emulator();

    for row in PUBLISHED {
        for region in REGIONS {
            let case = format!("{} in {region}", row.case);
            let parameter = read_published(&router, &case, region, row.name).await;
            let arn = parameter["Value"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the read reports a value: {parameter}"))
                .to_string();
            let (_, account, layer, version) = layer_version_parts(&arn)
                .unwrap_or_else(|| panic!("case {case:?}: a layer version ARN, got {arn:?}"));

            let (status, served) = layer_version_by_arn(&router, region, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected AWS Lambda to serve {arn}, got {status} with {served}"
            );
            assert_eq!(
                served["LayerVersionArn"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: expected the advertised ARN back, got {served}"
            );
            assert_eq!(
                served["Version"].as_i64(),
                Some(version),
                "case {case:?}: expected version {version}, got {served}"
            );
            assert_eq!(
                served["LayerArn"].as_str(),
                Some(format!("arn:aws:lambda:{region}:{account}:layer:{layer}").as_str()),
                "case {case:?}: expected the unqualified ARN of {layer}, got {served}"
            );
            assert_eq!(
                served["CompatibleArchitectures"],
                json!([row.architecture]),
                "case {case:?}: expected the build to declare {:?}, got {served}",
                row.architecture
            );
        }
    }
}

/// RULE: only what a publisher publishes is served — another leaf of the very same namespace is
/// the ordinary miss: `ParameterNotFound` (and the empty message this service sends for a name
/// it holds no parameter for) from the single read, and the name reported among
/// `InvalidParameters` from the batch read, which refuses nothing.
#[tokio::test]
async fn an_unpublished_leaf_of_a_published_namespace_is_a_miss() {
    let router = emulator();

    for (case, name) in UNPUBLISHED {
        let (status, body) = read(&router, REGION, name).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ParameterNotFound".to_string()),
            "case {case:?}: expected ParameterNotFound for {name}, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            "",
            "case {case:?}: expected no message for {name}, got {body}"
        );
    }

    // And a batch naming an unpublished leaf beside a published one answers the published name
    // and reports only the absent one.
    for row in PUBLISHED {
        for (unpublished_case, unpublished) in UNPUBLISHED {
            let case = format!("{} beside {unpublished_case}", row.case);
            let asked = vec![row.name.to_string(), (*unpublished).to_string()];
            let (served, invalid) = batch(&router, &case, REGION, &asked).await;
            assert_eq!(
                served,
                vec![row.name.to_string()],
                "case {case:?}: expected only the published name to resolve, got {served:?}"
            );
            assert_eq!(
                invalid,
                vec![(*unpublished).to_string()],
                "case {case:?}: expected only the unpublished name reported invalid, got \
                 {invalid:?}"
            );
        }
    }
}

/// RULE, read off the namespaces themselves rather than off the table: a hierarchy read of a
/// publisher's own namespace enumerates exactly the names it publishes there, so the table
/// above is a reading of the catalog and not a second copy of it.
#[tokio::test]
async fn each_namespace_enumerates_exactly_what_it_publishes() {
    let router = emulator();

    for namespace in [CLOUD_EXTENSIONS_NAMESPACE, EXTENSION_NAMESPACE] {
        let case = format!("the {namespace} namespace");
        let mut enumerated = listing(&router, &case, REGION, namespace).await;
        enumerated.sort();
        let mut expected: Vec<String> = PUBLISHED
            .iter()
            .filter(|row| row.namespace == namespace)
            .map(|row| row.name.to_string())
            .collect();
        expected.sort();
        assert_eq!(
            enumerated, expected,
            "case {case:?}: expected the namespace to publish exactly these names"
        );
    }
}
