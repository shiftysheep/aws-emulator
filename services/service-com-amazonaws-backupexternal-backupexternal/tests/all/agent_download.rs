// SPDX-License-Identifier: CC0-1.0

//! Where an appliance's agent installer is downloaded from, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * the installer an appliance serves is the agent build matching the software version the
//!   appliance runs, which is the version its NODES report, so `GetAgentDownload` reports
//!   that stored build and an address scoped to the appliance and the platform asked for —
//!   for EVERY platform `AgentPlatform` publishes;
//! * an appliance no node has come up on, and one that is already gone, serve no installer:
//!   the call is refused 404 `ResourceNotFoundException` with text that interpolates
//!   nothing of the request, never answered with an address nothing is published at;
//! * an `ApplianceArn` this emulator holds no appliance for is refused 404 too, and that
//!   refusal names the appliance, so a caller can tell "no such appliance" from "no agent";
//! * a platform outside the modelled set is refused 400 `ValidationException`, whatever the
//!   appliance serves;
//! * every address reported leads back to THIS emulator: the installer and the appliance's
//!   certificate bundle are query-signed, and the installer's signing certificate is the
//!   public address its member documents;
//! * reading changes nothing a later caller sees.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness, and a case that has
//! to cross a transition's span advances it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::AGENT_PLATFORM_VALUES;
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::{
    ComAmazonawsBackupexternalBackupexternalState as ApplianceStore, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "us-west-2";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// The query parameter a SigV4 query-presigned URL carries its signature in, which is what
/// makes an address this emulator reports a presigned one.
const PRESIGNED_SIGNATURE: &str = "X-Amz-Signature=";

/// The sentence an appliance that serves no agent build is refused with, as recorded: fixed
/// text throughout, interpolating neither the appliance nor the platform, with no trailing
/// period.
const NO_COMPATIBLE_AGENT: &str = "No compatible agent found for the specified appliance";

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // Every case decides its own time: with the clock stopped, no transition falls due
        // until a case advances it, so a status asserted here cannot depend on how fast the
        // host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router, engine }
    }

    /// Move this emulator's clock on past a transition's span, which is how a case crosses
    /// one without waiting for it.
    fn settle(&self) {
        ::service_common::clock::advance(
            &*self.engine,
            state::TRANSITION_SPAN + Duration::from_secs(1),
        )
        .expect("the in-memory engine holds a clock");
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
                    "{method} {path} answered {status} with a body that is not JSON \
                     ({error}): {:?}",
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

    /// Create an appliance that must be accepted, answering its `ApplianceArn`.
    async fn create_appliance(&self, name: &str) -> String {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": name,
                    "EnvironmentType": "EC2",
                    "ApplianceIamRoleArn": ROLE_ARN,
                    "NodeFaultTolerance": 1,
                    "NetworkConfiguration": {
                        "SubnetGateway": "10.0.0.1",
                        "SubnetMask": "255.255.255.0",
                        "DnsServers": ["10.0.0.2"],
                        "NtpServers": ["10.0.0.3"],
                    },
                })),
            )
            .await;
        answer.expect_status(name, 201);
        answer.text(name, "ApplianceArn")
    }

    async fn agent_download(&self, appliance_arn: &str, platform: &str) -> Answer {
        self.call(
            "GET",
            &format!(
                "/appliances/appliance/{}/agent?platform={platform}",
                encoded(appliance_arn)
            ),
            None,
        )
        .await
    }

    async fn get_appliance(&self, appliance_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!("/appliances/appliance/{}", encoded(appliance_arn)),
            None,
        )
        .await
    }

    async fn delete_appliance(&self, case: &str, appliance_arn: &str) {
        let answer = self
            .call(
                "DELETE",
                &format!("/appliances/appliance/{}", encoded(appliance_arn)),
                None,
            )
            .await;
        answer.expect_status(case, 200);
    }

    /// Record the software version a NODE of `appliance_arn` reports once it has come up.
    ///
    /// No modelled operation of this service registers a node — a node registers itself with
    /// the activation token when the appliance image is deployed, which is why `VerifyNodes`
    /// takes node ARNs it expects to exist already — so a case that needs an appliance which
    /// HAS come up arranges it in the store, exactly as the lifecycle suite arranges a
    /// management status no operation reaches.
    fn node_reported_software_version(&self, appliance_arn: &str, software_version: &str) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.software_version = Some(software_version.to_string());
        // The node that reported it is recorded too, so the appliance really holds the node
        // whose build it serves — and so a deletion of it has that node to wait for.
        appliance.nodes.push(state::ApplianceNode::registered(
            state::node_arn(REGION, "00000000-0000-0000-0000-000000000000"),
            "10.0.1.0".to_string(),
            Some(software_version.to_string()),
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        ));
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

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries — the header
    /// `restJson1` resolves an error shape from — falling back to the `__type` the error
    /// envelope carries in the document, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':'])
            .next()
            .unwrap_or(raw)
            .to_string()
    }

    /// The error message this answer carries, under either casing the protocols render the
    /// member with.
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

/// Percent-encode the one reserved character an `ApplianceArn` carries so the whole ARN
/// fits the single URI label these operations bind it to: `:` is a path delimiter
/// (RFC 3986 section 2.2).
fn encoded(appliance_arn: &str) -> String {
    appliance_arn.replace('%', "%25").replace(':', "%3A")
}

/// The 36-character identifier an `ApplianceArn` ends with, as its modelled pattern
/// publishes it (`:appliance:[a-zA-Z0-9-]{36}$`).
fn appliance_id(appliance_arn: &str) -> String {
    appliance_arn
        .rsplit_once(':')
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| appliance_arn.to_string())
}

/// An `ApplianceArn` of the modelled form that nothing minted.
fn unminted_arn() -> String {
    format!(
        "arn:aws:backup-external:{REGION}:{}:appliance:00000000-0000-4000-8000-000000000000",
        ::engine::emulator_account_id()
    )
}

#[tokio::test]
async fn an_appliance_no_node_has_come_up_on_serves_no_agent_for_any_platform() {
    let emulator = Emulator::new();
    // An appliance is created with no node of its own, in either management status a caller
    // can catch a created appliance in: the installer is served by the appliance, so until
    // one has come up there is nothing to download, whatever platform is asked for.
    for (case, cross_the_span) in [
        ("a pending appliance", false),
        ("an available appliance", true),
    ] {
        let arn = emulator.create_appliance(case).await;
        if cross_the_span {
            emulator.settle();
        }
        for platform in AGENT_PLATFORM_VALUES {
            let case = format!("{case} asked for {platform}");
            let answer = emulator.agent_download(&arn, platform).await;
            answer.expect_status(&case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: got {}",
                answer.document
            );
            let message = answer.message();
            assert_eq!(
                message, NO_COMPATIBLE_AGENT,
                "case {case:?}: expected {NO_COMPATIBLE_AGENT:?}, got {message:?}"
            );
            // The appliance the request names is the appliance the caller meant, and every
            // platform is refused the same way, so the refusal interpolates nothing of the
            // request: it reports the agent that is missing, not a value to correct.
            for echoed in [arn.as_str(), appliance_id(&arn).as_str(), platform] {
                assert!(
                    !message.contains(echoed),
                    "case {case:?}: the refusal must not echo {echoed:?}, got {message:?}"
                );
            }
            assert!(
                answer.document["AgentDownloadUrl"].is_null(),
                "case {case:?}: a refused call must report no address, got {}",
                answer.document
            );
        }
    }
}

#[tokio::test]
async fn the_no_agent_refusal_is_one_fixed_sentence_whatever_the_appliance() {
    let emulator = Emulator::new();
    // Appliances differing along the one thing a create lets a caller choose that a refusal
    // could leak — the name's length and alphabet — none of which reaches an answer that
    // reports a missing agent build.
    let appliances = [
        ("a short name", "nodeless"),
        ("a hyphenated name", "appliance-without-any-node-at-all"),
        ("a name of digits", "0123456789"),
    ];
    let unknown = unminted_arn();
    // How the SAME status answers an appliance this emulator holds nothing for: that sentence
    // names the appliance, which is what tells the two 404s apart.
    let unknown_message = emulator
        .agent_download(&unknown, AGENT_PLATFORM_VALUES[0])
        .await
        .message();

    for (case, name) in appliances {
        let arn = emulator.create_appliance(name).await;
        for platform in AGENT_PLATFORM_VALUES {
            let case = format!("{case} asked for {platform}");
            let answer = emulator.agent_download(&arn, platform).await;
            answer.expect_status(&case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: got {}",
                answer.document
            );
            let message = answer.message();
            assert_eq!(
                message, NO_COMPATIBLE_AGENT,
                "case {case:?}: expected {NO_COMPATIBLE_AGENT:?}, got {message:?}"
            );
            assert!(
                !message.ends_with('.'),
                "case {case:?}: the recorded sentence carries no trailing period, got \
                 {message:?}"
            );
            // Nothing of the appliance or of the request is spliced in, so the sentence a
            // client matches on is the same one every time.
            for echoed in [arn.as_str(), appliance_id(&arn).as_str(), name, platform] {
                assert!(
                    !message.contains(echoed),
                    "case {case:?}: the refusal must not echo {echoed:?}, got {message:?}"
                );
            }
            // And it is NOT the sentence an appliance this emulator does not hold is refused
            // with: a client telling "finish activating this appliance" from "no such
            // appliance" by the text has two different sentences to match.
            assert_ne!(
                message, unknown_message,
                "case {case:?}: a nodeless appliance and an unknown one must be refused with \
                 different text, got {message:?} for both"
            );
        }
    }
}

#[tokio::test]
async fn an_appliance_that_is_gone_serves_no_agent() {
    let emulator = Emulator::new();
    // A deleted appliance runs nothing, so it serves no installer either — and nor does one
    // whose node HAD reported a build before the deletion completed.
    for (case, cross_the_span) in [
        ("a deleting appliance", false),
        ("a deleted appliance", true),
    ] {
        let arn = emulator.create_appliance(case).await;
        emulator.settle();
        emulator.node_reported_software_version(&arn, "1.4.0");
        emulator.delete_appliance(case, &arn).await;
        if cross_the_span {
            emulator.settle();
        }

        let answer = emulator.agent_download(&arn, "WINDOWS").await;
        if cross_the_span {
            answer.expect_status(case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: got {}",
                answer.document
            );
        } else {
            // Until the deletion completes the appliance is still running the build its node
            // reported, so it still serves that build's installer.
            answer.expect_status(case, 200);
            assert_eq!(
                answer.text(case, "AgentVersion"),
                "1.4.0",
                "case {case:?}: got {}",
                answer.document
            );
        }
    }
}

#[tokio::test]
async fn an_appliance_this_emulator_does_not_hold_is_refused_by_naming_it() {
    let emulator = Emulator::new();
    // An ARN of the modelled form that nothing minted, and one minted in another Region: an
    // appliance belongs to the Region its create was signed for.
    let elsewhere = emulator
        .create_appliance("minted-here")
        .await
        .replace(REGION, "eu-central-1");
    for (case, arn) in [
        ("an ARN nothing minted", unminted_arn()),
        ("an ARN of another Region", elsewhere),
    ] {
        for platform in ["WINDOWS", "LINUX_DEB"] {
            let case = format!("{case} asked for {platform}");
            let answer = emulator.agent_download(&arn, platform).await;
            answer.expect_status(&case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: got {}",
                answer.document
            );
            // This refusal is about the appliance, which is the one thing the caller has to
            // correct, so it names it — which is what tells it apart from the refusal of an
            // appliance that holds no agent.
            assert!(
                answer.message().contains(&appliance_id(&arn)),
                "case {case:?}: the refusal must name the appliance asked for, got {:?}",
                answer.message()
            );
        }
    }
}

#[tokio::test]
async fn an_appliance_whose_node_reported_a_build_serves_that_build_for_every_platform() {
    let emulator = Emulator::new();
    // Two appliances running two different builds: the installer an appliance serves is its
    // OWN build, so neither appliance's answer is the other's.
    let builds = [("first", "1.0.0"), ("second", "11.2.3-rc.1")];
    let mut addresses: BTreeSet<String> = BTreeSet::new();
    let mut signing_certificates: BTreeSet<String> = BTreeSet::new();

    for (name, software_version) in builds {
        let arn = emulator.create_appliance(name).await;
        emulator.settle();
        emulator.node_reported_software_version(&arn, software_version);
        let id = appliance_id(&arn);

        for platform in AGENT_PLATFORM_VALUES {
            let case = format!("{name} running {software_version} asked for {platform}");
            let answer = emulator.agent_download(&arn, platform).await;
            answer.expect_status(&case, 200);

            // The build reported is the build the appliance runs, not one the request or
            // this operation chose.
            assert_eq!(
                answer.text(&case, "AgentVersion"),
                software_version,
                "case {case:?}: got {}",
                answer.document
            );

            // The installer's address is scoped to THIS appliance, THIS platform and THIS
            // build, and leads back to this emulator with a signature of its own.
            let installer = answer.text(&case, "AgentDownloadUrl");
            for part in [id.as_str(), platform, software_version] {
                assert!(
                    installer.contains(part),
                    "case {case:?}: the installer address must name {part:?}, got \
                     {installer:?}"
                );
            }
            assert!(
                installer.contains(PRESIGNED_SIGNATURE),
                "case {case:?}: the installer address must be presigned, got {installer:?}"
            );
            assert!(
                addresses.insert(installer.clone()),
                "case {case:?}: every appliance and platform must have its own installer \
                 address, got {installer:?} twice"
            );

            // The certificate bundle is "this appliance's", so its address names the
            // appliance and is presigned too.
            let bundle = answer.text(&case, "AgentCertificateBundleDownloadUrl");
            assert!(
                bundle.contains(&id) && bundle.contains(PRESIGNED_SIGNATURE),
                "case {case:?}: the certificate bundle must be a presigned address of this \
                 appliance, got {bundle:?}"
            );

            // The certificate that signed the installer is PUBLIC — one certificate signs
            // every installer this service publishes — so it is an address with no
            // signature of its own, and the same one for every appliance and platform.
            let signing_certificate = answer.text(&case, "SigningCertificateDownloadUrl");
            assert!(
                !signing_certificate.contains(PRESIGNED_SIGNATURE),
                "case {case:?}: the signing certificate is public, got \
                 {signing_certificate:?}"
            );
            signing_certificates.insert(signing_certificate);

            // Reading twice reports the same build: a read of the agent download changes
            // none of it.
            let again = emulator.agent_download(&arn, platform).await;
            again.expect_status(&case, 200);
            assert_eq!(
                again.text(&case, "AgentVersion"),
                software_version,
                "case {case:?}: a second read must report the same build, got {}",
                again.document
            );
        }

        // Nothing about the appliance moved: the build it runs is still reported, and the
        // status it stood in is unchanged by having been asked for an installer.
        let appliance = emulator.get_appliance(&arn).await;
        appliance.expect_status(name, 200);
        assert_eq!(
            appliance.text(name, "SoftwareVersion"),
            software_version,
            "case {name:?}: got {}",
            appliance.document
        );
        assert_eq!(
            appliance.text(name, "ApplianceManagementStatus"),
            state::STATUS_AVAILABLE,
            "case {name:?}: a download address must move no status, got {}",
            appliance.document
        );
    }

    assert_eq!(
        addresses.len(),
        builds.len() * AGENT_PLATFORM_VALUES.len(),
        "every appliance and platform must have its own installer address, got {addresses:?}"
    );
    assert_eq!(
        signing_certificates.len(),
        1,
        "one certificate signs every installer this service publishes, got \
         {signing_certificates:?}"
    );
}

#[tokio::test]
async fn a_platform_outside_the_modelled_set_is_refused() {
    let emulator = Emulator::new();
    let arn = emulator.create_appliance("serving").await;
    emulator.settle();
    // The appliance DOES serve an installer, so a refusal here is the platform's and not the
    // agent's.
    emulator.node_reported_software_version(&arn, "2.0.0");

    // `AgentPlatform` publishes exactly WINDOWS | LINUX_RPM | LINUX_SUSE_RPM | LINUX_DEB |
    // LINUX_SCRIPT (`smithy_query(query="shape",shape="AgentPlatform")`); a value differing
    // from one of them in case, in spelling or by naming a platform outside the set is not
    // one of them.
    for platform in [
        "windows",
        "Windows",
        "LINUX",
        "LINUX_APK",
        "SOLARIS_PKG",
        "LINUX_RPM_",
    ] {
        let answer = emulator.agent_download(&arn, platform).await;
        answer.expect_status(platform, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {platform:?}: got {}",
            answer.document
        );
        assert!(
            answer.document["AgentDownloadUrl"].is_null(),
            "case {platform:?}: a refused call must report no address, got {}",
            answer.document
        );
    }

    // And every platform it DOES publish is served.
    for platform in AGENT_PLATFORM_VALUES {
        emulator
            .agent_download(&arn, platform)
            .await
            .expect_status(platform, 200);
    }
}
