// SPDX-License-Identifier: CC0-1.0

//! The ROLE a device under test is reached under, resolved against the account's own IAM
//! records.
//!
//! The rule under test:
//!
//! > `DeviceUnderTest$deviceRoleArn` is the IAM role Device Advisor takes on to reach that
//! > device, so a suite definition is accepted only while every device that NAMES a role
//! > names one this account's IAM holds and whose trust policy lets Device Advisor assume
//! > it; anything else is refused with the modelled `ValidationException` (HTTP 400) and the
//! > service's one sentence about an unusable device role, and nothing is stored. The rule
//! > is a property of the configuration SHAPE, so the update that replaces a configuration
//! > answers it exactly as the create that mints one does.
//!
//! Only an emulator with IAM mounted can pin this: whether the account holds a role, and
//! what its trust policy admits, is IAM's to answer — so every row that needs a role creates
//! it through IAM's own `CreateRole` on the same engine rather than writing a record this
//! service would then read back. The rows differ along what the rule generalises over: the
//! role is held and trusts this service, is held and trusts another service, carries a trust
//! policy that denies this service, is not held at all, and — on the accepting side —
//! is reached under an IAM path and named by a device beside one naming a thing.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iotdeviceadvisor_iotsenateservice as iotdeviceadvisor;
use smithy_server_runtime::MultiServiceRouter;

use super::thing_arn;

/// The region every call below signs for.
const REGION: &str = "us-east-1";

/// The service principal a device role's trust policy has to admit.
const SERVICE_PRINCIPAL: &str = "iotdeviceadvisor.amazonaws.com";

/// The sentence Device Advisor refuses a device role it cannot assume with.
fn unassumable_message() -> String {
    "Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure \
     it\u{2019}s a valid ARN and allow AWS Device Advisor to assume this."
        .to_string()
}

/// Device Advisor and IAM on ONE engine: the role a configuration names is created through
/// IAM's own API and resolved by Device Advisor over the in-process hop to it.
struct Emulator {
    router: MultiServiceRouter,
}

/// One answer, reduced to what a client branches on.
struct Answer {
    status: u16,
    body: Value,
    error_code: Option<String>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the framework's own concern; the credential scope is
        // what routes a request in this harness.
        router.set_request_authentication(false);
        router.register_service(iotdeviceadvisor::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One request against Device Advisor's restJson1 surface.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(serde_json::to_vec(&value).expect("the request body serializes"))
        });
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("api.iotdeviceadvisor.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", authorization("iotdeviceadvisor"))
            .body(payload)
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer {
            status,
            body,
            error_code,
        }
    }

    /// One `awsQuery` request against IAM through the same front door, answering its status
    /// and XML body: IAM's model declares `awsQuery`, so its parameters travel as a form
    /// body.
    async fn iam_query(&self, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization("iam"))
            .body(bytes::Bytes::from(body))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// Create one IAM role through IAM's own `CreateRole`, answering the ARN IAM persisted
    /// for it. `trust` is the role's trust document, and `path` the IAM path to hold it
    /// under.
    async fn given_role(&self, name: &str, trust: Option<&str>, path: Option<&str>) -> String {
        let mut params: Vec<(&str, &str)> = vec![("RoleName", name)];
        if let Some(trust) = trust {
            params.push(("AssumeRolePolicyDocument", trust));
        }
        if let Some(path) = path {
            params.push(("Path", path));
        }
        let (status, created) = self.iam_query("CreateRole", &params).await;
        assert_eq!(
            status, 200,
            "CreateRole {name} must succeed, got {status} with {created}"
        );
        xml_field(&created, "Arn")
            .unwrap_or_else(|| panic!("CreateRole {name} answered no Arn: {created}"))
    }

    /// `CreateSuiteDefinition` with the configuration `configuration`.
    async fn create_definition(&self, configuration: Value) -> Answer {
        self.call(
            "POST",
            "/suiteDefinitions",
            Some(json!({ "suiteDefinitionConfiguration": configuration })),
        )
        .await
    }
}

/// The `Authorization` header a call presents: a SigV4 credential scope naming the service
/// the request is routed to. Signed in scope only — authentication is off in this suite.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// Percent-encode one `awsQuery` form value the way an AWS SDK encodes one.
fn form_encode(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The text of the first `<name>` element of an `awsQuery` XML answer.
fn xml_field(document: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = document.find(&open)? + open.len();
    let end = document[start..].find(&close)? + start;
    Some(document[start..end].to_string())
}

/// A trust policy admitting `principal`, and only `principal`.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A trust policy that DENIES `principal` the assume it would otherwise need.
fn denying_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A configuration naming `devices` as its devices under test.
fn configuration(name: &str, devices: Value) -> Value {
    json!({
        "suiteDefinitionName": name,
        "rootGroup": "g",
        "devicePermissionRoleArn": "arn:aws:iam::000000000000:role/DeviceAdvisorRole",
        "devices": devices,
    })
}

/// RULE: a device naming a role Device Advisor can assume is stored; one naming a role it
/// cannot is refused with the service's own sentence, and nothing is stored.
#[tokio::test]
async fn a_device_role_is_resolved_against_the_accounts_iam_records() {
    let emulator = Emulator::new();

    let trusted = emulator
        .given_role("DeviceAdvisorTrusted", Some(&trust_policy(SERVICE_PRINCIPAL)), None)
        .await;
    let trusted_under_a_path = emulator
        .given_role(
            "DeviceAdvisorPathed",
            Some(&trust_policy(SERVICE_PRINCIPAL)),
            Some("/service-role/"),
        )
        .await;
    let trusting_another_service = emulator
        .given_role("DeviceAdvisorForeign", Some(&trust_policy("iot.amazonaws.com")), None)
        .await;
    let denying_this_service = emulator
        .given_role(
            "DeviceAdvisorDenied",
            Some(&denying_policy(SERVICE_PRINCIPAL)),
            None,
        )
        .await;
    // A well-formed role ARN of this account that IAM holds nothing under.
    let absent = "arn:aws:iam::000000000000:role/DeviceAdvisorAbsent".to_string();

    // (case, the devices the configuration names, whether the request is refused)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a role this account holds that trusts Device Advisor",
            json!([{ "deviceRoleArn": trusted }]),
            false,
        ),
        (
            "the same role reached under an IAM path",
            json!([{ "deviceRoleArn": trusted_under_a_path }]),
            false,
        ),
        (
            "a device naming a thing rather than a role",
            json!([{ "thingArn": thing_arn(0) }]),
            false,
        ),
        (
            "a trusted role beside a device naming a thing",
            json!([{ "thingArn": thing_arn(1) }, { "deviceRoleArn": trusted }]),
            false,
        ),
        ("no devices at all", json!([]), false),
        (
            "a role this account does not hold",
            json!([{ "deviceRoleArn": absent }]),
            true,
        ),
        (
            "a role whose trust policy omits Device Advisor",
            json!([{ "deviceRoleArn": trusting_another_service }]),
            true,
        ),
        (
            "a role whose trust policy denies Device Advisor",
            json!([{ "deviceRoleArn": denying_this_service }]),
            true,
        ),
        (
            // No lookup could find this role: IAM holds a role under a name of at most 64
            // characters, so an ARN inside `AmazonResourceName`'s own bound can still name
            // no role at all — which is what makes the judgement about the ROLE and not
            // about the length of the value.
            "a role name longer than IAM holds a role under",
            json!([{
                "deviceRoleArn": format!("arn:aws:iam::000000000000:role/{}", "d".repeat(65)),
            }]),
            true,
        ),
        (
            "a role name carrying a character no role name may",
            json!([{ "deviceRoleArn": "arn:aws:iam::000000000000:role/device advisor" }]),
            true,
        ),
        (
            "an unassumable role beside an acceptable device",
            json!([{ "thingArn": thing_arn(2) }, { "deviceRoleArn": absent }]),
            true,
        ),
    ];

    for (index, (case, devices, refused)) in rows.into_iter().enumerate() {
        let name = format!("device-role-{index}");
        let created = emulator
            .create_definition(configuration(&name, devices.clone()))
            .await;

        if refused {
            assert_eq!(
                (created.status, created.error_code.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: an unassumable device role must be refused, got {} {:?} {}",
                created.status,
                created.error_code,
                created.body
            );
            assert_eq!(
                created.body["message"].as_str(),
                Some(unassumable_message().as_str()),
                "case {case:?}: the refusal must carry the service's own sentence, got {}",
                created.body
            );
            // Nothing was stored: the listing holds no definition under that name.
            let listed = emulator.call("GET", "/suiteDefinitions?maxResults=50", None).await;
            assert!(
                !listed.body.to_string().contains(&name),
                "case {case:?}: a refused create must store nothing, got {}",
                listed.body
            );
            continue;
        }

        assert_eq!(
            (created.status, created.error_code.as_deref()),
            (200, None),
            "case {case:?}: expected HTTP 200, got {} {:?} {}",
            created.status,
            created.error_code,
            created.body
        );
        // What was stored is what the configuration named: read it back through the service's
        // own reader.
        let id = created.body["suiteDefinitionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no id in {}", created.body))
            .to_string();
        let read = emulator
            .call("GET", &format!("/suiteDefinitions/{id}"), None)
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetSuiteDefinition, got {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.body["suiteDefinitionConfiguration"]["devices"], devices,
            "case {case:?}: the stored devices must be the ones named, got {}",
            read.body
        );
    }
}

/// RULE: the same resolution answers an UPDATE — the rule belongs to the configuration
/// shape, so a configuration an update carries is judged exactly as one a create carries,
/// and a refused update leaves the stored configuration alone.
#[tokio::test]
async fn an_update_resolves_the_device_role_the_same_way() {
    let emulator = Emulator::new();
    let trusted = emulator
        .given_role("DeviceAdvisorUpdatable", Some(&trust_policy(SERVICE_PRINCIPAL)), None)
        .await;
    let absent = "arn:aws:iam::000000000000:role/DeviceAdvisorNotThere";

    let stored_devices = json!([{ "deviceRoleArn": trusted }]);
    let created = emulator
        .create_definition(configuration("updatable", stored_devices.clone()))
        .await;
    assert_eq!(
        created.status, 200,
        "setup CreateSuiteDefinition failed with {} {}",
        created.status, created.body
    );
    let id = created.body["suiteDefinitionId"]
        .as_str()
        .expect("the create answers an id")
        .to_string();

    let refused = emulator
        .call(
            "PATCH",
            &format!("/suiteDefinitions/{id}"),
            Some(json!({
                "suiteDefinitionConfiguration":
                    configuration("updatable", json!([{ "deviceRoleArn": absent }])),
            })),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_code.as_deref()),
        (400, Some("ValidationException")),
        "an update naming an unassumable role must be refused, got {} {:?} {}",
        refused.status,
        refused.error_code,
        refused.body
    );
    assert_eq!(
        refused.body["message"].as_str(),
        Some(unassumable_message().as_str()),
        "the update's refusal must carry the service's own sentence, got {}",
        refused.body
    );

    let read = emulator
        .call("GET", &format!("/suiteDefinitions/{id}"), None)
        .await;
    assert_eq!(
        read.body["suiteDefinitionConfiguration"]["devices"], stored_devices,
        "a refused update must leave the stored configuration alone, got {}",
        read.body
    );

    // The same update naming a role it CAN assume is served.
    let updated = emulator
        .call(
            "PATCH",
            &format!("/suiteDefinitions/{id}"),
            Some(json!({
                "suiteDefinitionConfiguration":
                    configuration("updatable", json!([{ "thingArn": thing_arn(3) }])),
            })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "an update naming no role must be served, got {} {}",
        updated.status, updated.body
    );
}
