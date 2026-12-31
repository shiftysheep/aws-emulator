// SPDX-License-Identifier: CC0-1.0

//! The ACM certificates a running configuration recorder discovers, and the verdict the
//! managed RSA check places each one at.
//!
//! Two rules are pinned here:
//!
//! 1. while a configuration recorder is recording and its recording group covers a
//!    resource type Config records, every resource of that type the account holds in the
//!    owning service is recorded as a configuration item read from that service's own API —
//!    so an ACM certificate has a readable configuration history whose document is the
//!    certificate as ACM reports it. The rule is one rule over every observable type; this
//!    suite drives it over `AWS::ACM::Certificate`, which no `PutResourceConfig` call ever
//!    mentions;
//! 2. the managed rule `ACM_CERTIFICATE_RSA_CHECK` places a recorded certificate at
//!    `COMPLIANT` exactly while the RSA key pair it was issued over is at least 2048 bits,
//!    and at `NOT_APPLICABLE` where the certificate's key pair is not an RSA one at all —
//!    reported in the per-rule and the per-resource compliance views alike.
//!
//! Config and ACM are mounted on ONE engine: the recorder reads the certificates it records
//! from ACM's own API, so without ACM mounted there is nothing to discover. Config is driven
//! over the wire the way a client drives it, and ACM through the AWS SDK over the same
//! in-process callback a handler uses.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region every request below is signed for, and the Region the certificates are
/// requested in: a configuration recorder records the resources of its own Region.
const REGION: &str = "us-west-2";

/// The account every emulated resource belongs to.
const ACCOUNT_ID: &str = "000000000000";

/// The resource type Config records an ACM certificate under — the `AWS::ACM::Certificate`
/// entry of `com.amazonaws.configservice#ResourceType`, from `smithy_query(query="shape",
/// shape="ResourceType")`.
const CERTIFICATE_RESOURCE_TYPE: &str = "AWS::ACM::Certificate";

/// The recording strategy a group that ENUMERATES the types it records uses
/// (`RecordingStrategy$useOnly`, from `smithy_query(query="shape",
/// shape="RecordingStrategyType")`).
const INCLUSION_BY_RESOURCE_TYPES: &str = "INCLUSION_BY_RESOURCE_TYPES";

/// The recorder every test writes.
const RECORDER_NAME: &str = "the-recorder";

/// The managed rule under test, the `SourceIdentifier` Config knows it by.
const RSA_CHECK: &str = "ACM_CERTIFICATE_RSA_CHECK";

/// `ComplianceType` values (`smithy_query(query="shape", shape="ComplianceType")`).
const COMPLIANT: &str = "COMPLIANT";
/// See [`COMPLIANT`].
const NOT_APPLICABLE: &str = "NOT_APPLICABLE";

/// How long a poll waits for the observation the clock owes. A pass falls due a fraction
/// of a second after the call that makes it due, so this is many passes' worth of slack and
/// not a span the behaviour depends on: the deadline is here only so a condition that never
/// holds reports what the read did answer instead of hanging, and it is generous enough
/// that a host running the whole suite at once never reaches it.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Config and ACM over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One Config call (`awsJson1_1`), answering the status and the parsed body.
    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/config/\
             aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("config.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One Config call required to answer 200.
    async fn config(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// An ACM client over the in-process callback, addressed at [`REGION`] exactly as the
    /// recorder's own client is.
    fn acm(&self) -> aws_sdk_acm::Client {
        let config = aws_sdk_acm::Config::builder()
            .behavior_version(aws_sdk_acm::config::BehaviorVersion::latest())
            .region(aws_sdk_acm::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://acm.{REGION}.amazonaws.com"))
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_acm::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_acm::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_acm::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_acm::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_acm::Client::from_conf(config)
    }

    /// A recorder recording ACM certificates and nothing else, with the delivery channel a
    /// recorder needs, started.
    async fn recording(&self) {
        self.config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": RECORDER_NAME,
                    "roleARN": format!("arn:aws:iam::{ACCOUNT_ID}:role/config-role"),
                    "recordingGroup": {
                        "allSupported": false,
                        "resourceTypes": [CERTIFICATE_RESOURCE_TYPE],
                        "recordingStrategy": { "useOnly": INCLUSION_BY_RESOURCE_TYPES },
                    },
                }
            }),
        )
        .await;
        self.config(
            "PutDeliveryChannel",
            &json!({ "DeliveryChannel": { "s3BucketName": "config-delivery" } }),
        )
        .await;
        self.config(
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": RECORDER_NAME }),
        )
        .await;
    }

    /// Request ONE certificate through ACM itself, over the key pair `key_algorithm` names,
    /// and answer the ARN ACM minted for it. Config is told nothing about it.
    async fn request_certificate(&self, domain_name: &str, key_algorithm: &str) -> String {
        let requested = self
            .acm()
            .request_certificate()
            .domain_name(domain_name)
            .validation_method(aws_sdk_acm::types::ValidationMethod::Dns)
            .key_algorithm(aws_sdk_acm::types::KeyAlgorithm::from(key_algorithm))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: ACM must request a certificate for {domain_name}, got {error:?}")
            });
        requested
            .certificate_arn
            .unwrap_or_else(|| panic!("setup: ACM must answer an ARN for {domain_name}"))
    }

    /// The certificate `arn` as `DescribeCertificate` reports it, which is what the recorded
    /// configuration item has to agree with.
    async fn described(&self, arn: &str) -> aws_sdk_acm::types::CertificateDetail {
        self.acm()
            .describe_certificate()
            .certificate_arn(arn)
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup: ACM must describe {arn}, got {error:?}"))
            .certificate
            .unwrap_or_else(|| panic!("setup: ACM must report a certificate for {arn}"))
    }
}

/// One certificate the recorder must discover: what the row exercises, the key algorithm it
/// was requested over, the domain it covers, the ARN ACM minted for it and the verdict the
/// RSA check has to place it at.
struct Held {
    case: &'static str,
    key_algorithm: &'static str,
    domain_name: &'static str,
    arn: String,
    verdict: &'static str,
}

/// One certificate per key algorithm this suite spans — the rows differ along the key pair
/// the certificate was issued over, which is what the RSA check reads and what the recorded
/// configuration document carries. Every one is created through ACM's own API and nowhere
/// else; the domains are registrable names, so each request enters validation rather than
/// failing for a name nobody can hold.
///
/// The algorithms are the ones ACM ISSUES a requested certificate under — "algorithms
/// supported for an ACM certificate request include: RSA_2048, EC_prime256v1, EC_secp384r1
/// … Other listed algorithms are for imported certificates only"
/// (`smithy_query(query="doc", shape="com.amazonaws.acm#RequestCertificateRequest",
/// member="KeyAlgorithm")`) — so the rows span one RSA size and both curves rather than a
/// longer RSA key no request can be issued under. The verdict for a longer RSA key is
/// pinned where the check itself is, over the key algorithm alone
/// (`state::recording`'s unit rows).
async fn one_of_each(emulator: &Emulator) -> Vec<Held> {
    let rows: [(&'static str, &'static str, &'static str, &'static str); 3] = [
        (
            "a 2048-bit RSA certificate",
            "RSA_2048",
            "rsa-2048.config-recorded-certificates.com",
            COMPLIANT,
        ),
        (
            "an elliptic-curve certificate on another curve",
            "EC_secp384r1",
            "ec-p384.config-recorded-certificates.com",
            NOT_APPLICABLE,
        ),
        (
            "an elliptic-curve certificate",
            "EC_prime256v1",
            "ec-p256.config-recorded-certificates.com",
            NOT_APPLICABLE,
        ),
    ];
    let mut held = Vec::new();
    for (case, key_algorithm, domain_name, verdict) in rows {
        held.push(Held {
            case,
            key_algorithm,
            domain_name,
            arn: emulator.request_certificate(domain_name, key_algorithm).await,
            verdict,
        });
    }
    held
}

/// The configuration items `GetResourceConfigHistory` reports for the certificate `arn`.
async fn history(emulator: &Emulator, arn: &str) -> Vec<Value> {
    let body = emulator
        .config(
            "GetResourceConfigHistory",
            &json!({ "resourceType": CERTIFICATE_RESOURCE_TYPE, "resourceId": arn }),
        )
        .await;
    body["configurationItems"]
        .as_array()
        .unwrap_or_else(|| panic!("expected configurationItems, got {body}"))
        .clone()
}

/// Read the configuration history of `held` until it reports at least one item, and answer
/// the items.
///
/// What is being waited for is the observation the recorder owes, never a value: the
/// assertion that fails at the deadline names what the read did report.
async fn await_history(emulator: &Emulator, held: &Held) -> Vec<Value> {
    let case = held.case;
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let items = history(emulator, &held.arn).await;
        if !items.is_empty() {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a configuration item for {}, got {items:?}",
            held.arn
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn every_acm_certificate_is_recorded_as_acm_reports_it() {
    let emulator = Emulator::new();
    emulator.recording().await;

    for held in one_of_each(&emulator).await {
        let case = held.case;
        let items = await_history(&emulator, &held).await;

        // Every item is about THAT certificate: the type Config records a certificate
        // under, the id it discovered it under, and the ARN ACM minted for it.
        for item in &items {
            assert_eq!(
                (
                    item["resourceType"].as_str(),
                    item["resourceId"].as_str(),
                    item["arn"].as_str(),
                ),
                (
                    Some(CERTIFICATE_RESOURCE_TYPE),
                    Some(held.arn.as_str()),
                    Some(held.arn.as_str()),
                ),
                "case {case:?}: every configuration item names the certificate it records, \
                 got {item}"
            );
        }

        // The item's configuration is the certificate as ACM reports it, read back through
        // ACM's own `DescribeCertificate` rather than written by this test.
        let detail = emulator.described(&held.arn).await;
        let reported_key_algorithm = detail
            .key_algorithm
            .as_ref()
            .map(|algorithm| algorithm.as_str().to_string());
        let latest = items
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected an item, got {items:?}"));
        let configuration: Value = latest["configuration"]
            .as_str()
            .map(|document| {
                serde_json::from_str(document).unwrap_or_else(|error| {
                    panic!("case {case:?}: the configuration is JSON, got {error} in {latest}")
                })
            })
            .unwrap_or_else(|| panic!("case {case:?}: expected a configuration, got {latest}"));
        assert_eq!(
            (
                configuration["certificateArn"].as_str(),
                configuration["domainName"].as_str(),
                configuration["keyAlgorithm"].as_str(),
                configuration["status"].as_str(),
            ),
            (
                Some(held.arn.as_str()),
                Some(held.domain_name),
                reported_key_algorithm.as_deref(),
                detail.status.as_ref().map(|status| status.as_str()),
            ),
            "case {case:?}: the recorded document is the certificate ACM reports \
             (requested over {}), got {configuration}",
            held.key_algorithm
        );
    }
}

/// Every verdict the rule `rule` holds, as the PER-RULE view reports it: the resource id
/// each result is about, paired with the `ComplianceType` it places that resource at.
async fn verdicts_by_rule(emulator: &Emulator, rule: &str) -> Vec<(String, String)> {
    let body = emulator
        .config(
            "GetComplianceDetailsByConfigRule",
            &json!({ "ConfigRuleName": rule }),
        )
        .await;
    body["EvaluationResults"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| {
            let qualifier = &result["EvaluationResultIdentifier"]["EvaluationResultQualifier"];
            (
                qualifier["ResourceId"].as_str().unwrap_or_default().to_string(),
                result["ComplianceType"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Every verdict the PER-RESOURCE view reports for the certificate `arn`.
async fn verdicts_by_resource(emulator: &Emulator, arn: &str) -> Vec<String> {
    let body = emulator
        .config(
            "GetComplianceDetailsByResource",
            &json!({ "ResourceType": CERTIFICATE_RESOURCE_TYPE, "ResourceId": arn }),
        )
        .await;
    body["EvaluationResults"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| {
            result["ComplianceType"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn the_rsa_check_places_each_recorded_certificate_by_its_key() {
    let emulator = Emulator::new();
    emulator.recording().await;
    let held = one_of_each(&emulator).await;

    // The rule, scoped to the type it judges, created the way a client creates one: writing
    // it is what makes Config evaluate the account's resources against it.
    emulator
        .config(
            "PutConfigRule",
            &json!({
                "ConfigRule": {
                    "ConfigRuleName": "rsa-check",
                    "Source": { "Owner": "AWS", "SourceIdentifier": RSA_CHECK },
                    "Scope": { "ComplianceResourceTypes": [CERTIFICATE_RESOURCE_TYPE] },
                }
            }),
        )
        .await;

    // What the rule must hold once the pass it was written for has run: one verdict per
    // certificate, each placed by the key that certificate was issued over.
    let mut expected: Vec<(String, String)> = held
        .iter()
        .map(|held| (held.arn.clone(), held.verdict.to_string()))
        .collect();
    expected.sort();

    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    let mut reported = loop {
        let mut reported = verdicts_by_rule(&emulator, "rsa-check").await;
        reported.sort();
        if reported == expected {
            break reported;
        }
        assert!(
            Instant::now() < deadline,
            "expected the rule to place every recorded certificate at {expected:?}, got \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    reported.sort();
    assert_eq!(
        reported, expected,
        "expected the per-rule view to report {expected:?}, got {reported:?}"
    );

    // The PER-RESOURCE view reports the same verdict for the same certificate: one
    // evaluation, read through two surfaces.
    for held in &held {
        let case = held.case;
        let reported = verdicts_by_resource(&emulator, &held.arn).await;
        assert_eq!(
            reported,
            vec![held.verdict.to_string()],
            "case {case:?}: expected the per-resource view to report {}, got {reported:?}",
            held.verdict
        );
    }
}
