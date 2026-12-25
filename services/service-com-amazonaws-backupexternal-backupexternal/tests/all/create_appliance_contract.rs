// SPDX-License-Identifier: CC0-1.0

//! What `CreateAppliance` answers, and what it refuses, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service — and, where a
//! rule is about the account's IAM records, the IAM emulator — on one shared engine and
//! dispatches real `restJson1` requests, so what is pinned is the HTTP behaviour rather than a
//! handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * `CreateApplianceOutput$Image` carries the image the appliance's `EnvironmentType` is
//!   deployed from — an AMI id for the environment that boots a machine image, and a download
//!   address for the one that downloads an Open Virtual Appliance image — and a repeat under
//!   one `ClientToken` answers with the image the first call answered;
//! * a value the model's own constraints refuse is answered `400 ValidationException` in AWS's
//!   envelope with the member and the requirement and NO value of the request;
//! * a `ClientToken` already answered under is a REPEAT only for the same parameters; reused
//!   with other parameters it is refused and nothing is written;
//! * a tag key outside what `TagKey` declares is refused and nothing is written;
//! * the appliance's IAM role is accepted only where this account's IAM answers that this
//!   service can assume it AND that its permissions allow the appliance platform's action.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::APPLIANCE_ENVIRONMENT_TYPE_VALUES;
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a request
/// carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "us-west-2";

/// An IAM role ARN inside `RoleArn`'s modelled pattern that names a role of ANOTHER account,
/// so this emulator's IAM is never asked about it and the create turns on nothing but the
/// rule under test.
const UNRESOLVED_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// `ClientToken`'s modelled `@length` maximum (1..64).
const CLIENT_TOKEN_MAX_LENGTH: usize = 64;

/// `NextToken`'s modelled `@length` maximum (1..5000).
const NEXT_TOKEN_MAX_LENGTH: usize = 5000;

/// `MaxResults`' modelled `@range` (1..100).
const MAX_RESULTS_MAX: i64 = 100;

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// This service alone: nothing is known about any IAM role, which is what every rule that
    /// is not about the role is asserted against.
    fn new() -> Self {
        Self::built(false)
    }

    /// This service over the SAME engine as IAM, so a create resolves the appliance role in
    /// the service that owns those records — exactly what `core/router` assembles.
    fn with_iam() -> Self {
        Self::built(true)
    }

    fn built(with_iam: bool) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        if with_iam {
            router.register_service(
                service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                    Arc::clone(&engine),
                ),
            );
        }
        // With the clock stopped no transition falls due, so nothing a case asserts can
        // depend on how fast the host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} answered {status} with a body that is not JSON ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            error_type,
            document,
        }
    }

    async fn create(&self, body: Value) -> Answer {
        self.call("POST", "/appliances/appliance", Some(body)).await
    }

    async fn create_ok(&self, case: &str, body: Value) -> Answer {
        let answer = self.create(body).await;
        answer.expect_status(case, 201);
        answer
    }

    async fn list(&self, query: &str) -> Answer {
        self.call("GET", &format!("/appliances/appliance{query}"), None)
            .await
    }

    /// Every `ApplianceArn` this emulator holds, in creation order.
    async fn held_arns(&self) -> Vec<String> {
        let page = self.list("").await;
        page.expect_status("the listing", 200);
        page.document["Appliances"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry["ApplianceArn"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One IAM awsQuery call, answering its status and its XML body.
    async fn iam(&self, body: String) -> (u16, String) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(::bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let xml = String::from_utf8_lossy(response.body()).to_string();
        (status, xml)
    }

    /// Create one role through IAM's own `CreateRole` and answer the ARN IAM persisted — read
    /// off the answer rather than constructed, so the value a create names is the one IAM
    /// really holds.
    async fn given_role(&self, case: &str, name: &str, trust: &Value) -> String {
        let (status, xml) = self
            .iam(format!(
                "Action=CreateRole&Version=2010-05-08&Path=%2F&RoleName={}\
                 &AssumeRolePolicyDocument={}",
                form_value(name),
                form_value(&trust.to_string()),
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the role must be created in IAM first, got {status} {xml}"
        );
        let start = xml
            .find("<Arn>")
            .map(|at| at + "<Arn>".len())
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole must answer an ARN, got {xml}"));
        let end = xml[start..]
            .find("</Arn>")
            .map(|at| at + start)
            .unwrap_or_else(|| panic!("case {case:?}: the ARN is never closed in {xml}"));
        xml[start..end].to_string()
    }

    /// Put one inline permission policy on the role `name`, through IAM's own
    /// `PutRolePolicy`, so the documents the decision reads are the ones IAM stored.
    async fn given_role_policy(&self, case: &str, name: &str, policy: &Value) {
        let (status, xml) = self
            .iam(format!(
                "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=appliance\
                 &PolicyDocument={}",
                form_value(name),
                form_value(&policy.to_string()),
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the role's permissions must be stored in IAM, got {status} {xml}"
        );
    }
}

/// One answer from the wire: its status, the error shape `restJson1` names in
/// `x-amzn-errortype`, and its JSON document.
struct Answer {
    status: u16,
    error_type: String,
    document: Value,
}

impl Answer {
    fn expect_status(&self, case: &str, expected: u16) {
        assert_eq!(
            self.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} ({})",
            self.status, self.document
        );
    }

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries, falling back
    /// to the `__type` the error envelope carries, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':']).next().unwrap_or(raw).to_string()
    }

    fn message(&self) -> String {
        for key in ["Message", "message"] {
            if let Some(text) = self.document[key].as_str() {
                return text.to_string();
            }
        }
        String::new()
    }

    fn text(&self, case: &str, member: &str) -> String {
        self.document[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {member} in the answer, got {}",
                    self.document
                )
            })
            .to_string()
    }
}

/// Percent-encode one value of IAM's `application/x-www-form-urlencoded` awsQuery body.
fn form_value(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// The network configuration every create below carries: the two members
/// `ApplianceNetworkConfigurationForCreate` requires plus the two server lists.
fn network_configuration() -> Value {
    json!({
        "SubnetGateway": "10.0.0.1",
        "SubnetMask": "255.255.255.0",
        "DnsServers": ["10.0.0.2"],
        "NtpServers": ["10.0.0.3"],
    })
}

/// A well-formed `CreateAppliance` body naming `role_arn`.
fn create_body(name: &str, environment_type: &str, role_arn: &str) -> Value {
    json!({
        "ApplianceName": name,
        "EnvironmentType": environment_type,
        "ApplianceIamRoleArn": role_arn,
        "NodeFaultTolerance": 1,
        "NetworkConfiguration": network_configuration(),
    })
}

/// The AWS validation envelope over one clause, as every other suite of this crate states it
/// ([`crate::validation_envelope::refusal`]).
fn one_violation(clause: &str) -> String {
    crate::validation_envelope::refusal(&[clause.to_string()])
}

/// A trust policy with one statement: `effect` on `sts:AssumeRole` for `principal`.
fn trust(effect: &str, principal: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
}

/// A tag map as the wire carries one: the entries in the order they are given.
fn tag_map(entries: &[(String, String)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| (key.clone(), json!(value)))
            .collect(),
    )
}

/// One tag entry, for a row that carries a single tag.
fn one_tag(key: &str, value: &str) -> Value {
    tag_map(&[(key.to_string(), value.to_string())])
}

/// A permission policy allowing `action` on `resource`.
fn permission(action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": action,
            "Resource": resource,
        }],
    })
}

/// Every appliance of `region` this account holds, as a policy names them.
fn appliances_of(region: &str) -> String {
    format!(
        "arn:aws:backup-external:{region}:{}:appliance:*",
        engine::EMULATOR_ACCOUNT_ID
    )
}

#[tokio::test]
async fn the_image_a_create_answers_follows_the_environment_type() {
    let emulator = Emulator::new();

    // The whole modelled vocabulary of `ApplianceEnvironmentType`, read from the model rather
    // than written out here: one environment boots a machine image, the other downloads an
    // Open Virtual Appliance image, and the member reports whichever applies.
    for environment_type in APPLIANCE_ENVIRONMENT_TYPE_VALUES {
        let case = format!("an appliance of {environment_type}");
        let token = format!("token-{environment_type}");
        let mut body = create_body(
            &format!("appliance-{environment_type}"),
            environment_type,
            UNRESOLVED_ROLE_ARN,
        );
        body["ClientToken"] = json!(token);

        let answer = emulator.create_ok(&case, body.clone()).await;
        let image = answer.text(&case, "Image");
        assert!(
            !image.is_empty(),
            "case {case:?}: a create must answer an image, got {}",
            answer.document
        );

        if *environment_type == state::ENVIRONMENT_TYPE_EC2 {
            // "the Amazon Machine Image (AMI) ID for an `EC2` appliance": `ami-` and
            // lowercase hexadecimal, and the image this service publishes for the Region.
            let digits = image
                .strip_prefix("ami-")
                .unwrap_or_else(|| panic!("case {case:?}: expected an AMI id, got {image:?}"));
            assert!(
                (8..=17).contains(&digits.len())
                    && digits
                        .chars()
                        .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit)),
                "case {case:?}: expected ami- and 8 to 17 lowercase hexadecimal digits, got \
                 {image:?}"
            );
            assert_eq!(
                image,
                state::machine_image_id(REGION),
                "case {case:?}: the image is the one this service publishes for the Region"
            );
            assert!(
                answer.document["AwsOvaImageRootCertificateDownloadUrl"].is_null(),
                "case {case:?}: an appliance that boots a machine image downloads no OVA \
                 image, so it has no OVA root certificate, got {}",
                answer.document
            );
        } else {
            // "the URL to download the Open Virtual Appliance (OVA) image": an address that
            // leads back to THIS emulator, signed so it can be followed.
            for (member, url) in [
                ("Image", image.clone()),
                (
                    "AwsOvaImageRootCertificateDownloadUrl",
                    answer.text(&case, "AwsOvaImageRootCertificateDownloadUrl"),
                ),
            ] {
                assert!(
                    url.starts_with("http") && url.contains("/appliance-images/"),
                    "case {case:?}: {member} must address this emulator, got {url:?}"
                );
                assert!(
                    url.contains("X-Amz-Signature="),
                    "case {case:?}: {member} must be signed so it can be followed, got {url:?}"
                );
            }
        }

        // A repeat under one `ClientToken` is answered with the appliance the first call
        // minted, and so with the image information that call answered — both members come
        // out of the one stored record.
        let repeat = emulator.create_ok(&case, body).await;
        assert_eq!(
            repeat.document["ApplianceArn"], answer.document["ApplianceArn"],
            "case {case:?}: a repeat must answer the appliance the first call minted"
        );
        for member in ["Image", "AwsOvaImageRootCertificateDownloadUrl"] {
            assert_eq!(
                repeat.document[member], answer.document[member],
                "case {case:?}: a repeat must answer the {member} the first call answered, got \
                 {} against {}",
                repeat.document, answer.document
            );
        }
    }
}

#[tokio::test]
async fn a_constraint_violation_states_the_member_and_no_value_of_the_request() {
    let emulator = Emulator::new();

    // Each row is a request a modelled constraint refuses, and the message AWS answers it
    // with. They differ along the constraint CLASS (`@length` on a string, `@pattern`,
    // `@range` on a number, an enumerated value set), the operation, and where the member
    // travels (a JSON body member and a query parameter).
    let overlong_token = "t".repeat(CLIENT_TOKEN_MAX_LENGTH + 1);
    let overlong_next_token = "T".repeat(NEXT_TOKEN_MAX_LENGTH + 1);
    let user_arn = format!(
        "arn:aws:iam::{}:user/BackupExternalUser",
        engine::EMULATOR_ACCOUNT_ID
    );

    let mut token_body = create_body("over-long-token", "EC2", UNRESOLVED_ROLE_ARN);
    token_body["ClientToken"] = json!(overlong_token);
    let mut enum_body = create_body("outside-the-enum", "EC2", UNRESOLVED_ROLE_ARN);
    enum_body["EnvironmentType"] = json!("CONTAINER");

    let over_the_range = (MAX_RESULTS_MAX + 1).to_string();
    // (case, the answer, the message expected, the value the request sent).
    let rows: Vec<(&str, Answer, String, &str)> = vec![
        (
            "a ClientToken one character past its maximum",
            emulator.create(token_body).await,
            one_violation(
                "Value at 'clientToken' failed to satisfy constraint: Member must have length \
                 less than or equal to 64",
            ),
            overlong_token.as_str(),
        ),
        (
            "an appliance role that is an IAM user",
            emulator
                .create(create_body("user-as-role", "EC2", &user_arn))
                .await,
            one_violation(
                "Value at 'applianceIamRoleArn' failed to satisfy constraint: Member must \
                 satisfy regular expression pattern: \
                 arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+",
            ),
            user_arn.as_str(),
        ),
        (
            "an EnvironmentType outside the modelled value set",
            emulator.create(enum_body).await,
            // The value set is listed in the order the front door's own table over those
            // values is walked, which for this two-value type puts `VMWARE` first: both
            // values sit in one bucket of that table and a shared bucket is read from the
            // head each value was pushed onto
            // (`service_common::validation_message::in_hashed_enum_order`).
            one_violation(
                "Value at 'environmentType' failed to satisfy constraint: Member must satisfy \
                 enum value set: [VMWARE, EC2]",
            ),
            "CONTAINER",
        ),
        (
            "a NextToken one character past its maximum",
            emulator
                .list(&format!("?nextToken={overlong_next_token}"))
                .await,
            one_violation(
                "Value at 'nextToken' failed to satisfy constraint: Member must have length \
                 less than or equal to 5000",
            ),
            overlong_next_token.as_str(),
        ),
        (
            "a MaxResults one past the top of its range",
            emulator.list(&format!("?maxResults={over_the_range}")).await,
            one_violation(
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 less than or equal to 100",
            ),
            over_the_range.as_str(),
        ),
    ];

    for (case, answer, expected, sent) in rows {
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        // The value the caller sent is nowhere in the refusal — a `ClientToken` is the
        // caller's own identifier for its request, and this service does not echo one back
        // into an error body.
        assert!(
            !answer.message().contains(sent),
            "case {case:?}: the refusal states nothing of the value that was sent, got {:?}",
            answer.message()
        );
    }

    // A member the request left out sent no value to leave out either, so its clause carries
    // no value segment at all — not even the word `null` in the place a value would go.
    let mut absent = create_body("absent-name", "EC2", UNRESOLVED_ROLE_ARN);
    absent
        .as_object_mut()
        .expect("the body is an object")
        .remove("ApplianceName");
    let answer = emulator.create(absent).await;
    answer.expect_status("a create carrying no ApplianceName", 400);
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "a create carrying no ApplianceName: got {}",
        answer.document
    );
    assert_eq!(
        answer.message(),
        one_violation(
            "Value at 'applianceName' failed to satisfy constraint: Member must not be null"
        ),
        "a create carrying no ApplianceName: got {:?}",
        answer.message()
    );
}

#[tokio::test]
async fn a_client_token_reused_with_other_parameters_is_refused() {
    let emulator = Emulator::new();
    const TOKEN: &str = "one-token";

    let first = create_body("the-first-appliance", "EC2", UNRESOLVED_ROLE_ARN);
    let mut body = first.clone();
    body["ClientToken"] = json!(TOKEN);
    body["Tags"] = one_tag("team", "orders");
    let minted = emulator.create_ok("the first create", body.clone()).await;
    let held = emulator.held_arns().await;

    // The identical request under the same token is a REPEAT: it answers with the appliance
    // the first call minted and mints no second one.
    let repeat = emulator.create_ok("the identical repeat", body.clone()).await;
    assert_eq!(
        repeat.document["ApplianceArn"], minted.document["ApplianceArn"],
        "the identical repeat must answer the appliance the first call minted"
    );
    assert_eq!(
        emulator.held_arns().await,
        held,
        "the identical repeat must mint no second appliance"
    );

    // Every parameter of the request decides whether it IS that request. The rows differ
    // along each member a create carries, including each member of the network configuration
    // and the tags.
    let mut rows: Vec<(&str, Value)> = Vec::new();
    for (case, member, value) in [
        ("the appliance name", "ApplianceName", json!("renamed")),
        ("the environment type", "EnvironmentType", json!("VMWARE")),
        (
            "the appliance role",
            "ApplianceIamRoleArn",
            json!("arn:aws:iam::123456789012:role/BackupExternalOtherRole"),
        ),
        ("the fault tolerance", "NodeFaultTolerance", json!(3)),
        ("the tags", "Tags", one_tag("team", "billing")),
    ] {
        let mut changed = body.clone();
        changed[member] = value;
        rows.push((case, changed));
    }
    for (case, member, value) in [
        ("a required network member", "SubnetGateway", json!("10.9.0.1")),
        (
            "an optional network member",
            "DomainName",
            json!("example.internal"),
        ),
        ("a network server list", "DnsServers", json!(["10.9.0.2"])),
    ] {
        let mut changed = body.clone();
        changed["NetworkConfiguration"][member] = value;
        rows.push((case, changed));
    }
    let mut without_tags = body.clone();
    without_tags
        .as_object_mut()
        .expect("the body is an object")
        .remove("Tags");
    rows.push(("no tag at all", without_tags));

    for (case, changed) in rows {
        let answer = emulator.create(changed).await;
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            "The clientToken was already used with different request parameters.",
            "case {case:?}: expected the reused-token refusal, got {:?}",
            answer.message()
        );
        assert!(
            answer.document.get("ApplianceArn").is_none(),
            "case {case:?}: a refused create answers no appliance, got {}",
            answer.document
        );
        assert_eq!(
            emulator.held_arns().await,
            held,
            "case {case:?}: a refused create must write nothing"
        );
    }

    // Another token with those other parameters is not a reuse of anything, so it mints.
    let mut other = first;
    other["ClientToken"] = json!("another-token");
    emulator.create_ok("another token", other).await;
    assert_eq!(
        emulator.held_arns().await.len(),
        held.len() + 1,
        "another token mints its own appliance"
    );
}

#[tokio::test]
async fn a_tag_key_outside_what_the_model_declares_is_refused() {
    let emulator = Emulator::new();

    // The clause AWS answers: the member, what a key has to satisfy, and no value of the
    // request. The bounds and the expression are `TagKey`'s own.
    let expected = one_violation(
        "Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: \
         [Member must have length less than or equal to 128, Member must have length greater \
         than or equal to 1, Member must satisfy regular expression pattern: \
         [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]",
    );

    // The rows differ along what `TagKey`'s constraints generalise over: its published length
    // bounds and one past each, and characters inside and outside the declared charset.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a key using every class the charset admits",
            one_tag("team:a/b=c+d-e@f.g h_1", "x"),
            false,
        ),
        (
            "a key at the length maximum",
            one_tag(&"k".repeat(128), "x"),
            false,
        ),
        (
            "a key one past the length maximum",
            one_tag(&"k".repeat(129), "x"),
            true,
        ),
        ("a key short of the length minimum", one_tag("", "x"), true),
        (
            "one well-formed key beside one carrying a hash",
            tag_map(&[
                ("sim2real".to_string(), "x".to_string()),
                ("team#a".to_string(), "x".to_string()),
            ]),
            true,
        ),
        ("a key carrying a comma", one_tag("team,a", "x"), true),
        ("a key carrying a quote", one_tag("team\"a", "x"), true),
        (
            "a tag value at the value maximum, under a well-formed key",
            one_tag("sim2real", &"v".repeat(256)),
            false,
        ),
    ];

    let mut served = 0_usize;
    for (index, (case, tags, refused)) in rows.into_iter().enumerate() {
        let before = emulator.held_arns().await;
        let mut body = create_body(&format!("tagged-{index}"), "EC2", UNRESOLVED_ROLE_ARN);
        body["Tags"] = tags;
        let answer = emulator.create(body).await;

        if refused {
            answer.expect_status(case, 400);
            assert_eq!(
                answer.error_code(),
                "ValidationException",
                "case {case:?}: got {}",
                answer.document
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected the map-keys clause, got {:?}",
                answer.message()
            );
            assert_eq!(
                emulator.held_arns().await,
                before,
                "case {case:?}: a refused create must store nothing"
            );
        } else {
            answer.expect_status(case, 201);
            served += 1;
            assert_eq!(
                emulator.held_arns().await.len(),
                before.len() + 1,
                "case {case:?}: an accepted create stores its appliance"
            );
        }
    }
    assert!(
        served > 0,
        "the table must carry tag maps this service accepts, or it proves nothing"
    );

    // How many tags a create may carry is bounded twice: by the per-resource user-tag quota,
    // and by the shape's own `@length(max: 200)` on the map itself. The quota is the stricter
    // of the two and is applied by the handler; the map's length is applied by the validating
    // walk in front of it, so a map past THAT bound is refused by the walk's own clause.
    let quota_clause = format!(
        "The resultant tag set must not have more than {} user tags.",
        state::MAX_USER_TAGS
    );
    let length_clause = one_violation(&format!(
        "Value at 'tags' failed to satisfy constraint: Member must have length less than or \
         equal to {}",
        state::MAX_TAGS
    ));
    for (case, count, expected_status, expected_message) in [
        (
            "a map at the per-resource user-tag quota",
            state::MAX_USER_TAGS,
            201,
            String::new(),
        ),
        (
            "a map one tag past the per-resource user-tag quota",
            state::MAX_USER_TAGS + 1,
            400,
            quota_clause.clone(),
        ),
        (
            "a map at the shape's own length maximum",
            state::MAX_TAGS,
            400,
            quota_clause.clone(),
        ),
        (
            "a map one tag past the shape's own length maximum",
            state::MAX_TAGS + 1,
            400,
            length_clause,
        ),
    ] {
        let before = emulator.held_arns().await;
        let entries: Vec<(String, String)> = (0..count)
            .map(|index| (format!("tag{index}"), index.to_string()))
            .collect();
        let mut body = create_body(&format!("tagged-{count}"), "EC2", UNRESOLVED_ROLE_ARN);
        body["Tags"] = tag_map(&entries);
        let answer = emulator.create(body).await;
        answer.expect_status(case, expected_status);
        if expected_status == 400 {
            assert_eq!(
                answer.error_code(),
                "ValidationException",
                "case {case:?}: got {}",
                answer.document
            );
            assert_eq!(
                answer.message(),
                expected_message,
                "case {case:?}: expected {expected_message:?}, got {:?}",
                answer.message()
            );
            assert_eq!(
                emulator.held_arns().await,
                before,
                "case {case:?}: a refused create must store nothing"
            );
        } else {
            assert_eq!(
                emulator.held_arns().await.len(),
                before.len() + 1,
                "case {case:?}: an accepted create stores its appliance"
            );
        }
    }

    // A tag's VALUE outside what `TagValue` declares is refused too — by the validating walk
    // in front of the handler, stated at the MAP member with the value shape's whole declared
    // set, exactly as a key's constraints are stated at it, rather than at the entry that
    // offended. A second offending entry is the same one validation error.
    let expected_value_clause = one_violation(
        "Value at 'tags' failed to satisfy constraint: Map value must satisfy constraint: \
         [Member must have length less than or equal to 256, Member must have length greater \
         than or equal to 0, Member must satisfy regular expression pattern: \
         [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]",
    );
    for (case, tags) in [
        (
            "a tag value past its maximum",
            one_tag("sim2real", &"v".repeat(257)),
        ),
        (
            "a tag value outside the declared charset",
            one_tag("sim2real", "value#1"),
        ),
        (
            "two offending values at once",
            tag_map(&[
                ("sim2real".to_string(), "v".repeat(257)),
                ("team".to_string(), "value#1".to_string()),
            ]),
        ),
    ] {
        let mut body = create_body("bad-tag-value", "EC2", UNRESOLVED_ROLE_ARN);
        body["Tags"] = tags;
        let answer = emulator.create(body).await;
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            expected_value_clause,
            "case {case:?}: expected {expected_value_clause:?}, got {:?}",
            answer.message()
        );
    }
}

#[tokio::test]
async fn the_appliance_role_is_judged_against_this_accounts_iam_records() {
    let emulator = Emulator::with_iam();
    let principal = state::service_principal();

    // A role this service can assume AND whose permissions allow the appliance platform's
    // action: the control every refusal below is measured against.
    let granted = emulator
        .given_role("the granted role", "appliance-granted", &trust("Allow", &principal))
        .await;
    emulator
        .given_role_policy(
            "the granted role",
            "appliance-granted",
            &permission(state::APPLIANCE_PLATFORM_ACTION, &appliances_of(REGION)),
        )
        .await;

    // Trusted, but its permissions allow something else entirely.
    let other_permission = emulator
        .given_role(
            "a role granted another permission",
            "appliance-other-permission",
            &trust("Allow", &principal),
        )
        .await;
    emulator
        .given_role_policy(
            "a role granted another permission",
            "appliance-other-permission",
            &permission("cloudwatch:PutMetricData", "*"),
        )
        .await;

    // Trusted, granted the platform action — but only over ANOTHER Region's appliances.
    let other_region = emulator
        .given_role(
            "a role granted the action elsewhere",
            "appliance-other-region",
            &trust("Allow", &principal),
        )
        .await;
    emulator
        .given_role_policy(
            "a role granted the action elsewhere",
            "appliance-other-region",
            &permission(state::APPLIANCE_PLATFORM_ACTION, &appliances_of("eu-central-1")),
        )
        .await;

    // Trusted, carrying no permission policy at all.
    let no_permission = emulator
        .given_role(
            "a role carrying no permission",
            "appliance-no-permission",
            &trust("Allow", &principal),
        )
        .await;

    // Not trusted: another service's principal, and this service's denied.
    let other_principal = emulator
        .given_role(
            "a role trusting another service",
            "appliance-other-principal",
            &trust("Allow", "ec2.amazonaws.com"),
        )
        .await;
    let denied = emulator
        .given_role(
            "a role whose trust denies this service",
            "appliance-denied",
            &trust("Deny", &principal),
        )
        .await;

    // (case, the role ARN, the refusal expected of it — `None` for a create that is served).
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        ("a role trusted and granted the platform action", granted, None),
        (
            "a role granted another permission",
            other_permission,
            Some(state::ROLE_WITHOUT_PLATFORM_PERMISSION_MESSAGE),
        ),
        (
            "a role granted the platform action over another Region",
            other_region,
            Some(state::ROLE_WITHOUT_PLATFORM_PERMISSION_MESSAGE),
        ),
        (
            "a role carrying no permission policy",
            no_permission,
            Some(state::ROLE_WITHOUT_PLATFORM_PERMISSION_MESSAGE),
        ),
        (
            "a role trusting another service",
            other_principal,
            Some(state::ROLE_CANNOT_BE_ASSUMED_MESSAGE),
        ),
        (
            "a role whose trust denies this service",
            denied,
            Some(state::ROLE_CANNOT_BE_ASSUMED_MESSAGE),
        ),
        // Nothing is KNOWN about either of these, so the create is served: an appliance role
        // is routinely provisioned out of band, and another account's IAM is not this
        // emulator's to ask.
        (
            "a role this account's IAM holds nothing under",
            format!(
                "arn:aws:iam::{}:role/appliance-never-created",
                engine::EMULATOR_ACCOUNT_ID
            ),
            None,
        ),
        (
            "a role of another account",
            UNRESOLVED_ROLE_ARN.to_string(),
            None,
        ),
    ];

    let mut served = 0_usize;
    for (index, (case, role_arn, refusal)) in rows.into_iter().enumerate() {
        let before = emulator.held_arns().await;
        let answer = emulator
            .create(create_body(&format!("appliance-{index}"), "EC2", &role_arn))
            .await;
        match refusal {
            Some(expected) => {
                answer.expect_status(case, 400);
                assert_eq!(
                    answer.error_code(),
                    "ValidationException",
                    "case {case:?}: got {}",
                    answer.document
                );
                assert_eq!(
                    answer.message(),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answer.message()
                );
                assert_eq!(
                    emulator.held_arns().await,
                    before,
                    "case {case:?}: a refused create must store nothing"
                );
            }
            None => {
                answer.expect_status(case, 201);
                served += 1;
                assert_eq!(
                    emulator.held_arns().await.len(),
                    before.len() + 1,
                    "case {case:?}: an accepted create stores its appliance"
                );
            }
        }
    }
    assert_eq!(
        served, 3,
        "three of the rows name a role this service may act as"
    );
}
