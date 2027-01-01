// SPDX-License-Identifier: CC0-1.0

//! The ROLE a CA certificate's `registrationConfig` names, end to end over the wire, with
//! AWS IoT and IAM mounted on ONE engine — the shape `core/router/src/lib.rs` mounts them in
//! — so the role a `registrationConfig` names is a role created with `CreateRole`.
//!
//! The rule under test: just-in-time provisioning runs UNDER that role, so a
//! `registrationConfig` naming a role AWS IoT could not assume FOR THIS CA is refused (HTTP
//! 400 `InvalidRequestException`, "The role <roleArn> included in the RegistrationConfig
//! does not exist or cannot be assumed by AWS IoT.") and the record keeps the configuration
//! and the statuses it already had — rather than being stored and failing at
//! device-registration time. The assume is an assume FOR ONE RESOURCE, so a trust policy
//! scoped by `aws:SourceArn` to a DIFFERENT CA withholds it exactly as a policy naming
//! another service does.
//!
//! The table spans what the rule generalises over rather than one recorded request: WHICH
//! answer IAM gives about the role — a role trusting this service unconditionally, one
//! trusting it only for this CA, one trusting it only for a sibling CA, one trusting another
//! service, one trusting nobody, and no role under that name at all — and it is asserted on
//! both writers of a `registrationConfig`, the register and the update. A role this
//! account's IAM holds NOTHING under is the one answer that refuses nothing: a provisioning
//! role is routinely created out of band, so a refusal has to be grounded in a stored trust
//! document that withholds the assume.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::ca_registration_role::unassumable_registration_role_message;
use service_com_amazonaws_iot_awsiotservice::state::{ca_certificate_arn, SERVICE_PRINCIPAL};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_role_trust::trust_policy;
use crate::topic_rule_kinesis_action::{form_encode, xml_text};

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The modelled error a refused write carries (`@httpError 400`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// A service principal that is NOT this service, for a role trusting somebody else.
const OTHER_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The certificate mode whose registration needs no verification certificate, so a case
/// registers a CA with the shortest legal request.
const SNI_ONLY: &str = "SNI_ONLY";

/// AWS IoT and IAM on ONE shared engine, behind the real router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One IoT control-plane call: restJson1, the body carrying the operation's members.
    async fn iot(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("host", format!("iot.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        Reply { status, raw }
    }

    /// One IAM call over the `awsQuery` protocol, answered with its XML body.
    async fn iam(&self, case: &str, action: &str, params: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://iam.{REGION}.amazonaws.com/"))
            .header("host", format!("iam.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDTESTIOT/20260101/{REGION}/iam/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/x-www-form-urlencoded")
            .body(bytes::Bytes::from(body.into_bytes()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: {action} answered {status}: {text}"
        );
        text
    }

    /// A role carrying `trust` as its trust policy, answered with the ARN IAM persisted.
    async fn given_role(&self, case: &str, name: &str, trust: &str) -> String {
        let created = self
            .iam(
                case,
                "CreateRole",
                &[("RoleName", name), ("AssumeRolePolicyDocument", trust)],
            )
            .await;
        xml_text(&created, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole reported no Arn: {created}"))
    }

    /// `POST /cacertificate` — `RegisterCACertificate`, answered with the record's id.
    async fn register_ca(&self, case: &str, ca_certificate: &str, config: Option<&Value>) -> Reply {
        let mut body = json!({
            "caCertificate": ca_certificate,
            "certificateMode": SNI_ONLY,
            "setAsActive": true,
            "allowAutoRegistration": true,
        });
        if let Some(config) = config {
            body["registrationConfig"] = config.clone();
        }
        let _ = case;
        self.iot("POST", "/cacertificate", Some(&body)).await
    }

    /// `PUT /cacertificate/{certificateId}` — `UpdateCACertificate`.
    async fn update_ca(&self, certificate_id: &str, body: &Value) -> Reply {
        self.iot(
            "PUT",
            &format!("/cacertificate/{certificateId}", certificateId = certificate_id),
            Some(body),
        )
        .await
    }

    /// `GET /cacertificate/{certificateId}` — `DescribeCACertificate`, the reader that
    /// proves what a write left behind.
    async fn describe_ca(&self, certificate_id: &str) -> Reply {
        self.iot("GET", &format!("/cacertificate/{certificate_id}"), None)
            .await
    }
}

/// A dispatched response, reduced to what the assertions read.
struct Reply {
    status: u16,
    raw: bytes::Bytes,
}

impl Reply {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.raw).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.raw)
            .unwrap_or_else(|error| panic!("a response body is JSON ({error}): {}", self.text()))
    }

    fn member(&self, name: &str) -> Option<String> {
        self.json()[name].as_str().map(str::to_string)
    }

    fn error_code(&self) -> String {
        self.json()["__type"]
            .as_str()
            .unwrap_or_else(|| panic!("no __type in {}", self.text()))
            .to_string()
    }
}

/// A trust policy admitting this service to assume the role only when the assume is made for
/// the resource `source_arn`.
///
/// `aws:SourceArn` is the condition key a cross-service assume carries the resource it is
/// made for in, which is how a provisioning role is scoped to ONE CA.
fn trust_policy_scoped_to(source_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": SERVICE_PRINCIPAL },
            "Action": "sts:AssumeRole",
            "Condition": { "StringEquals": { "aws:SourceArn": source_arn } },
        }],
    })
    .to_string()
}

/// A self-signed certificate AUTHORITY under `common_name`, as the PEM a caller registers.
fn ca_certificate(common_name: &str) -> String {
    let key = ::rcgen::KeyPair::generate().expect("a key pair is generated");
    let mut params =
        ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(::rcgen::DnType::CommonName, common_name);
    params.distinguished_name = subject;
    params.not_before = ::rcgen::date_time_ymd(2020, 1, 1);
    params.not_after = ::rcgen::date_time_ymd(2040, 1, 1);
    params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
    params
        .self_signed(&key)
        .expect("a self-signed certificate")
        .pem()
}

/// A provisioning template body, which is the other half of a `registrationConfig`.
fn template_body() -> String {
    json!({
        "Parameters": { "AWS::IoT::Certificate::CommonName": { "Type": "String" } },
        "Resources": {
            "thing": {
                "Type": "AWS::IoT::Thing",
                "Properties": {
                    "ThingName": { "Ref": "AWS::IoT::Certificate::CommonName" },
                },
            },
        },
    })
    .to_string()
}

/// Which trust policy the role a case names carries.
#[derive(Debug, Clone, Copy)]
enum Trust {
    /// A role trusting this service for every resource.
    ThisService,
    /// A role trusting this service beside another, for every resource.
    ThisServiceAndAnother,
    /// A role trusting this service only for the CA the case writes the configuration on.
    ScopedToThisCa,
    /// A role trusting this service only for ANOTHER CA of the account.
    ScopedToAnotherCa,
    /// A role trusting only another service.
    AnotherService,
    /// A role whose trust policy admits nobody.
    Nobody,
    /// No role at all under the ARN the configuration names.
    NoSuchRole,
}

/// One row: which role the `registrationConfig` names, and whether the write is accepted.
struct Case {
    label: &'static str,
    role_name: &'static str,
    trust: Trust,
    accepted: bool,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a role whose trust policy admits this service",
            role_name: "JitpRole",
            trust: Trust::ThisService,
            accepted: true,
        },
        Case {
            label: "a role trusting this service beside another",
            role_name: "SharedJitpRole",
            trust: Trust::ThisServiceAndAnother,
            accepted: true,
        },
        Case {
            label: "a role scoped by aws:SourceArn to this CA",
            role_name: "ScopedJitpRole",
            trust: Trust::ScopedToThisCa,
            accepted: true,
        },
        Case {
            label: "a role scoped by aws:SourceArn to another CA",
            role_name: "SiblingScopedJitpRole",
            trust: Trust::ScopedToAnotherCa,
            accepted: false,
        },
        Case {
            label: "a role whose trust policy admits only another service",
            role_name: "LambdaOnlyJitpRole",
            trust: Trust::AnotherService,
            accepted: false,
        },
        Case {
            label: "a role whose trust policy admits nobody",
            role_name: "UntrustedJitpRole",
            trust: Trust::Nobody,
            accepted: false,
        },
        Case {
            // A role this account's IAM holds nothing under is no evidence ABOUT the role:
            // a provisioning role is routinely created out of band, so only a stored trust
            // document that itself withholds the assume is refused.
            label: "an ARN naming no role this account holds",
            role_name: "NeverCreated",
            trust: Trust::NoSuchRole,
            accepted: true,
        },
    ]
}

/// The role ARN a case's configuration names, with the role created in IAM where the case
/// says IAM holds one.
async fn given_role_for(
    emulator: &Emulator,
    case: &Case,
    this_ca_arn: &str,
    other_ca_arn: &str,
) -> String {
    let trust = match case.trust {
        Trust::ThisService => trust_policy(&[SERVICE_PRINCIPAL]),
        Trust::ThisServiceAndAnother => trust_policy(&[OTHER_PRINCIPAL, SERVICE_PRINCIPAL]),
        Trust::ScopedToThisCa => trust_policy_scoped_to(this_ca_arn),
        Trust::ScopedToAnotherCa => trust_policy_scoped_to(other_ca_arn),
        Trust::AnotherService => trust_policy(&[OTHER_PRINCIPAL]),
        Trust::Nobody => trust_policy(&[]),
        Trust::NoSuchRole => {
            return format!("arn:aws:iam::000000000000:role/{}", case.role_name);
        }
    };
    emulator
        .given_role(case.label, case.role_name, &trust)
        .await
}

/// RULE: `UpdateCACertificate` stores a `registrationConfig` only when the role it names is
/// one AWS IoT could assume FOR THAT CA, and a refused write leaves the record exactly as it
/// found it.
#[tokio::test]
async fn an_update_stores_a_registration_config_only_under_an_assumable_role() {
    for case in cases() {
        let emulator = Emulator::new();

        // Two CAs of the account, so a role scoped to one of them is a role the other
        // cannot be configured with.
        let registered = emulator
            .register_ca(case.label, &ca_certificate("jitp-ca"), None)
            .await;
        assert_eq!(
            registered.status,
            200,
            "case {:?}: the CA must register, got {} body {}",
            case.label,
            registered.status,
            registered.text()
        );
        let certificate_id = registered
            .member("certificateId")
            .unwrap_or_else(|| panic!("case {:?}: no certificateId", case.label));
        let sibling = emulator
            .register_ca(case.label, &ca_certificate("sibling-ca"), None)
            .await;
        let sibling_id = sibling
            .member("certificateId")
            .unwrap_or_else(|| panic!("case {:?}: no sibling certificateId", case.label));
        let this_ca_arn = ca_certificate_arn(REGION, &certificate_id);
        let other_ca_arn = ca_certificate_arn(REGION, &sibling_id);
        assert_eq!(
            registered.member("certificateArn").as_deref(),
            Some(this_ca_arn.as_str()),
            "case {:?}: the register must report the CA's own ARN, got {}",
            case.label,
            registered.text()
        );

        let role_arn = given_role_for(&emulator, &case, &this_ca_arn, &other_ca_arn).await;
        let update = emulator
            .update_ca(
                &certificate_id,
                &json!({
                    "registrationConfig": {
                        "templateBody": template_body(),
                        "roleArn": role_arn,
                    },
                }),
            )
            .await;
        let described = emulator.describe_ca(&certificate_id).await;
        let body = described.json();
        let description = &body["certificateDescription"];
        let configured = body["registrationConfig"]["roleArn"]
            .as_str()
            .map(str::to_string);

        if case.accepted {
            assert_eq!(
                update.status,
                200,
                "case {:?}: this role must be accepted, got {} body {}",
                case.label,
                update.status,
                update.text()
            );
            assert_eq!(
                configured.as_deref(),
                Some(role_arn.as_str()),
                "case {:?}: the accepted write must store the role, got {}",
                case.label,
                described.text()
            );
            continue;
        }

        assert_eq!(
            update.status,
            400,
            "case {:?}: this role must be refused 400, got {} body {}",
            case.label,
            update.status,
            update.text()
        );
        assert_eq!(
            update.error_code(),
            INVALID_REQUEST,
            "case {:?}: got {}",
            case.label,
            update.text()
        );
        assert_eq!(
            update.member("message"),
            Some(unassumable_registration_role_message(&role_arn)),
            "case {:?}: got {}",
            case.label,
            update.text()
        );
        // The refused write stored nothing, and left the statuses the registration set.
        assert_eq!(
            configured, None,
            "case {:?}: a refused write must store no registrationConfig, got {}",
            case.label,
            described.text()
        );
        assert_eq!(
            (
                description["status"].as_str(),
                description["autoRegistrationStatus"].as_str(),
            ),
            (Some("ACTIVE"), Some("ENABLE")),
            "case {:?}: a refused write must leave the statuses the registration set, got {}",
            case.label,
            described.text()
        );
    }
}

/// RULE: the same reading decides the OTHER writer of a `registrationConfig` — the register
/// itself — so a CA is never registered carrying a role AWS IoT could not assume for it.
#[tokio::test]
async fn a_registration_carrying_an_unassumable_role_is_refused() {
    for case in cases() {
        let emulator = Emulator::new();

        // The CA's ARN is its material's own fingerprint, so the resource an assume for it
        // names is known before the registration: a role may be scoped to it in advance.
        let material = ca_certificate("registered-with-a-role");
        let probe = emulator.register_ca(case.label, &material, None).await;
        let certificate_id = probe
            .member("certificateId")
            .unwrap_or_else(|| panic!("case {:?}: no certificateId", case.label));
        let this_ca_arn = ca_certificate_arn(REGION, &certificate_id);
        let other_ca_arn = ca_certificate_arn(REGION, &"0".repeat(64));

        // A fresh emulator, so the registration under test is the first one of that
        // material; the role is created in it.
        let emulator = Emulator::new();
        let role_arn = given_role_for(&emulator, &case, &this_ca_arn, &other_ca_arn).await;
        let registered = emulator
            .register_ca(
                case.label,
                &material,
                Some(&json!({ "templateBody": template_body(), "roleArn": role_arn })),
            )
            .await;

        if case.accepted {
            assert_eq!(
                registered.status,
                200,
                "case {:?}: this role must be accepted, got {} body {}",
                case.label,
                registered.status,
                registered.text()
            );
            continue;
        }
        assert_eq!(
            registered.status,
            400,
            "case {:?}: this role must be refused 400, got {} body {}",
            case.label,
            registered.status,
            registered.text()
        );
        assert_eq!(
            registered.error_code(),
            INVALID_REQUEST,
            "case {:?}: got {}",
            case.label,
            registered.text()
        );
        assert_eq!(
            registered.member("message"),
            Some(unassumable_registration_role_message(&role_arn)),
            "case {:?}: got {}",
            case.label,
            registered.text()
        );
        // The refused registration recorded nothing.
        let described = emulator.describe_ca(&certificate_id).await;
        assert_eq!(
            described.status,
            404,
            "case {:?}: a refused registration must record no CA, got {} body {}",
            case.label,
            described.status,
            described.text()
        );
    }
}
