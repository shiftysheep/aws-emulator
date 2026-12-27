// SPDX-License-Identifier: CC0-1.0

//! The RESOURCE PROVIDER surface of an appliance over the wire: `CreateResourceProvider`,
//! `GetResourceProvider` and `StartResourceProviderSync`.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * an operation addressed by a resource's own ARN answers out of the stored record that ARN
//!   resolves to, and REFUSES (404 `ResourceNotFoundException`) an ARN this emulator holds no
//!   such resource for — never an empty success and never an unmodelled 501;
//! * a create mints the resource the request asked for and every later read answers out of
//!   that one record, so a create, a read and a synchronisation cannot disagree about an ARN,
//!   a configuration, a status or a timestamp;
//! * starting a synchronisation records WHEN it started on the provider, which is what the
//!   call answers and what a later read reports, and the synchronisation completes when the
//!   clock owes it rather than when something waited for it;
//! * a provider that is on its way to another appliance or out of the service serves no
//!   synchronisation (409 `ConflictException`) and nothing of it changes.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness, and a case that has to
//! cross a transition's span advances it.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::RESOURCE_PROVIDER_TYPE_VALUES;
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::{
    ComAmazonawsBackupexternalBackupexternalState as ApplianceStore, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a request
/// carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "eu-west-3";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// Percent-encode the reserved characters an ARN bound to a URI label carries — including the
/// `/` a `ResourceProviderArn` carries between the provider's type and its id, which a
/// non-greedy label spells `%2F`.
fn encoded(resource_arn: &str) -> String {
    resource_arn
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// The configuration and the default target configuration a provider of `provider_type` is
/// created with, one row per `ResourceProviderType` the model publishes
/// (`smithy_query(query="shape",shape="ResourceProviderConfiguration")`: the union member is
/// named for the type it configures, and each `Endpoint` is inside its modelled
/// `^[a-zA-Z0-9._:-]+$`).
fn configuration_for(provider_type: &str) -> (Value, Value) {
    match provider_type {
        "MSSQL_SERVER" => (
            json!({ "MssqlServer": { "Endpoint": "mssql.example.internal" } }),
            json!({ "MssqlDatabase": { "FullBackupAfterDays": 7, "IsCopyOnlyFull": false } }),
        ),
        "NAS_SHARE" => (
            json!({ "NasShare": { "SharePath": "//10.0.0.1/smb_share", "Protocol": "SMB" } }),
            json!({ "NasFilesystem": { "AllowUnencryptedDataTransfer": false } }),
        ),
        "ORACLEDB_SERVER" => (
            json!({ "OracledbServer": { "Endpoint": "oracle.example.internal" } }),
            json!({ "OracledbDatabase": { "FullBackupAfterDays": 7 } }),
        ),
        "ORACLEDB_CLUSTER" => (
            json!({ "OracledbCluster": { "Endpoint": "oracle-cluster.example.internal" } }),
            json!({ "OracledbDatabase": { "FullBackupAfterDays": 7 } }),
        ),
        "SERVER_HOST" => (
            json!({ "ServerHost": { "Endpoint": "host.example.internal" } }),
            json!({ "ServerFilesystem": { "BackupConsistency": "CRASH_CONSISTENT" } }),
        ),
        "VMWARE_ESXI" => (
            json!({ "VmwareEsxi": { "Endpoint": "esxi.example.internal" } }),
            json!({ "VmwareVm": { "BackupConsistency": "CRASH_CONSISTENT" } }),
        ),
        "VMWARE_VCENTER" => (
            json!({
                "VmwareVcenter": {
                    "Endpoint": "vcenter.example.internal",
                    "MaxConcurrentVmBackups": 4,
                }
            }),
            json!({ "VmwareVm": { "BackupConsistency": "APP_CONSISTENT" } }),
        ),
        other => panic!("the suite has no configuration for the provider type {other:?}"),
    }
}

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

    /// Move this emulator's clock on past a transition's span, which is how a case crosses one
    /// without waiting for it.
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
                    "{method} {path} answered {status} with a body that is not JSON ({error}): \
                     {:?}",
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
    async fn create_appliance(&self, case: &str) -> String {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": format!("providers-{case}"),
                    "EnvironmentType": "VMWARE",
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
        answer.expect_status(case, 201);
        answer.text(case, "ApplianceArn")
    }

    async fn create_provider(&self, body: Value) -> Answer {
        self.call("POST", "/resources/providers", Some(body)).await
    }

    async fn get_provider(&self, provider_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!("/resources/providers/{}", encoded(provider_arn)),
            None,
        )
        .await
    }

    async fn list_tags(&self, resource_arn: &str) -> Answer {
        self.call("GET", &format!("/tags/{}", encoded(resource_arn)), None)
            .await
    }

    async fn start_sync(&self, provider_arn: &str) -> Answer {
        self.call(
            "PUT",
            &format!("/resources/providers/{}/sync", encoded(provider_arn)),
            None,
        )
        .await
    }

    /// Put the stored provider into `status`, which is how a case arranges a status no
    /// operation of this slice reaches — the way the sibling suites arrange one.
    fn hold_provider_in(&self, provider_arn: &str, status: &str) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let provider = held
            .resource_providers
            .get_mut(provider_arn)
            .unwrap_or_else(|| panic!("the store holds the provider {provider_arn}"));
        provider.status = status.to_string();
        provider.pending = None;
    }

    /// Create an appliance and one `VMWARE_VCENTER` provider on it, answering both ARNs.
    async fn provider_on_a_new_appliance(&self, case: &str) -> (String, String) {
        let appliance_arn = self.create_appliance(case).await;
        let (provider_configuration, target_configuration) = configuration_for("VMWARE_VCENTER");
        let answer = self
            .create_provider(json!({
                "ApplianceArn": appliance_arn,
                "ProviderType": "VMWARE_VCENTER",
                "ProviderConfiguration": provider_configuration,
                "TargetConfiguration": target_configuration,
            }))
            .await;
        answer.expect_status(case, 201);
        let provider_arn = answer.text(case, "Arn");
        (appliance_arn, provider_arn)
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

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries, falling back to
    /// the `__type` of the error envelope, with any namespace prefix dropped.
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

    /// The epoch instant a `Timestamp` member carries, as `restJson1` renders one.
    fn instant(&self, case: &str, member: &str) -> f64 {
        self.document[member].as_f64().unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a {member} timestamp in the answer, got {}",
                self.document
            )
        })
    }

    /// Whether the answer carries `member` at all, which is how an optional member is asserted
    /// ABSENT rather than null.
    fn carries(&self, member: &str) -> bool {
        !self.document[member].is_null()
    }
}

/// RULE: a create mints the provider the request asked for and `GetResourceProvider` answers
/// out of that one stored record — the same ARN, the same configuration, the same tags and the
/// same instants.
///
/// The rows span every `ResourceProviderType` the model publishes
/// (`smithy_query(query="shape",shape="ResourceProviderType")`), each with the configuration
/// and the default target configuration its own type names, so the round trip is asserted for
/// each kind of provider rather than for the one a case happened to pick.
#[tokio::test]
async fn a_created_provider_is_read_back_for_every_modelled_provider_type() {
    let emulator = Emulator::new();
    let appliance_arn = emulator.create_appliance("round-trip").await;
    let account = engine::EMULATOR_ACCOUNT_ID;

    for provider_type in RESOURCE_PROVIDER_TYPE_VALUES {
        let case = *provider_type;
        let (provider_configuration, target_configuration) = configuration_for(provider_type);
        let created = emulator
            .create_provider(json!({
                "ApplianceArn": appliance_arn,
                "Name": format!("provider-{}", provider_type.to_lowercase()),
                "ProviderType": provider_type,
                "ProviderConfiguration": provider_configuration,
                "TargetConfiguration": target_configuration,
                "TargetTagsOnCreate": { "owner": "platform" },
                "TargetTagKeysToSync": ["owner", "stage"],
                "AutoDeleteNotFoundTargetsAfterDays": 14,
                "Tags": { "team": "orders" },
            }))
            .await;
        created.expect_status(case, 201);
        let provider_arn = created.text(case, "Arn");

        // The ARN names this Region, this account, the KIND of provider and an identifier
        // inside the `[a-z0-9]{1,36}` `ResourceProviderArn` admits.
        let prefix = format!(
            "arn:aws:backup-external:{REGION}:{account}:resource-provider:{}/",
            provider_type.to_lowercase().replace('_', "-")
        );
        let Some(provider_id) = provider_arn.strip_prefix(&prefix) else {
            panic!("case {case:?}: expected an ARN under {prefix:?}, got {provider_arn:?}");
        };
        assert!(
            !provider_id.is_empty()
                && provider_id.len() <= 36
                && provider_id
                    .chars()
                    .all(|character| character.is_ascii_lowercase()
                        || character.is_ascii_digit()),
            "case {case:?}: expected an id inside [a-z0-9]{{1,36}}, got {provider_id:?}"
        );

        let read = emulator.get_provider(&provider_arn).await;
        read.expect_status(case, 200);
        assert_eq!(
            read.text(case, "Arn"),
            provider_arn,
            "case {case:?}: the read must report the ARN the create minted"
        );
        assert_eq!(
            read.text(case, "ApplianceArn"),
            appliance_arn,
            "case {case:?}: the read must report the appliance the provider was created on"
        );
        assert_eq!(
            read.text(case, "ProviderType"),
            *provider_type,
            "case {case:?}: the read must report the requested type"
        );
        assert_eq!(
            read.text(case, "Name"),
            format!("provider-{}", provider_type.to_lowercase()),
            "case {case:?}: the read must report the requested name"
        );
        let (expected_configuration, expected_targets) = configuration_for(provider_type);
        assert_eq!(
            read.document["ProviderConfiguration"], expected_configuration,
            "case {case:?}: expected {expected_configuration}, got {}",
            read.document["ProviderConfiguration"]
        );
        assert_eq!(
            read.document["TargetConfiguration"], expected_targets,
            "case {case:?}: expected {expected_targets}, got {}",
            read.document["TargetConfiguration"]
        );
        assert_eq!(
            read.document["TargetTagsOnCreate"],
            json!({ "owner": "platform" }),
            "case {case:?}: expected the requested tags on create, got {}",
            read.document["TargetTagsOnCreate"]
        );
        assert_eq!(
            read.document["TargetTagKeysToSync"],
            json!(["owner", "stage"]),
            "case {case:?}: expected the requested tag keys in the order they were listed, \
             got {}",
            read.document["TargetTagKeysToSync"]
        );
        assert_eq!(
            read.document["AutoDeleteNotFoundTargetsAfterDays"],
            json!(14),
            "case {case:?}: expected the requested auto-delete window, got {}",
            read.document["AutoDeleteNotFoundTargetsAfterDays"]
        );
        // Creating a provider starts the synchronisation of its resource targets, so the
        // provider a create hands back is one whose first synchronisation is running.
        assert_eq!(
            read.text(case, "Status"),
            state::PROVIDER_STATUS_SYNCING,
            "case {case:?}: expected the first synchronisation to be running"
        );
        let created_at = read.instant(case, "CreatedAt");
        let sync_started_at = read.instant(case, "LastSyncStartedAt");
        assert_eq!(
            sync_started_at, created_at,
            "case {case:?}: the first synchronisation starts WITH the create, so the two \
             instants are one; got created_at={created_at} and sync_started_at={sync_started_at}"
        );
        assert!(
            !read.carries("LastSyncCompletedAt"),
            "case {case:?}: a running synchronisation has not completed, got {}",
            read.document
        );
        // Nothing has changed the provider since the create, and no agent of a nodeless
        // appliance has reported a version, so neither is invented.
        for absent in [
            "UpdatedAt",
            "AgentVersionCurrent",
            "AgentVersionLatest",
            "AgentComplianceStatus",
            "AgentUpgradeStatus",
            "ProviderMetadata",
            "SecretConfigurationArn",
        ] {
            assert!(
                !read.carries(absent),
                "case {case:?}: expected no {absent}, got {}",
                read.document
            );
        }

        // The tags the create carried are held on the provider the create minted, so the tag
        // listing addressed by its ARN reports them rather than refusing an ARN it resolves.
        let tags = emulator.list_tags(&provider_arn).await;
        tags.expect_status(case, 200);
        assert_eq!(
            tags.document["Tags"],
            json!({ "team": "orders" }),
            "case {case:?}: expected the tags the create carried, got {}",
            tags.document
        );
    }
}

/// RULE: starting a synchronisation records WHEN it started on the provider — which is what the
/// call answers and what a later read reports as `LastSyncStartedAt` — and the synchronisation
/// completes when the clock owes it, not when something waited for it.
///
/// Driven over a SET of synchronisations of one provider: the one its create started, and two
/// more started by the operation, so the recorded instant is asserted to MOVE rather than to
/// hold one value.
#[tokio::test]
async fn a_sync_records_when_it_started_and_completes_when_the_clock_owes_it() {
    let emulator = Emulator::new();
    let (_, provider_arn) = emulator.provider_on_a_new_appliance("sync").await;

    // The synchronisation the create started completes once its span has passed, and nothing
    // waited for it.
    emulator.settle();
    let read = emulator.get_provider(&provider_arn).await;
    read.expect_status("the create's own synchronisation", 200);
    assert_eq!(
        read.text("the create's own synchronisation", "Status"),
        state::PROVIDER_STATUS_SYNC_COMPLETED,
        "a synchronisation whose span has passed has completed, got {}",
        read.document
    );
    let first_completed = read.instant("the create's own synchronisation", "LastSyncCompletedAt");
    let first_started = read.instant("the create's own synchronisation", "LastSyncStartedAt");
    assert!(
        first_completed >= first_started,
        "a synchronisation completes no earlier than it started, got started={first_started} \
         and completed={first_completed}"
    );

    let mut previous_started = first_started;
    for case in ["the first requested synchronisation", "a repeat of it"] {
        let started = emulator.start_sync(&provider_arn).await;
        started.expect_status(case, 200);
        let answered = started.instant(case, "SyncStartedAt");
        assert!(
            answered >= previous_started,
            "case {case:?}: a synchronisation starts no earlier than the previous one, got \
             {answered} after {previous_started}"
        );

        let read = emulator.get_provider(&provider_arn).await;
        read.expect_status(case, 200);
        assert_eq!(
            read.text(case, "Status"),
            state::PROVIDER_STATUS_SYNCING,
            "case {case:?}: the provider must report the synchronisation that is running, \
             got {}",
            read.document
        );
        assert_eq!(
            read.instant(case, "LastSyncStartedAt"),
            answered,
            "case {case:?}: the read must report the instant the call answered"
        );
        assert!(
            !read.carries("LastSyncCompletedAt"),
            "case {case:?}: a running synchronisation has not completed, got {}",
            read.document
        );

        // ... and it completes at the instant it fell due, which a read materialises.
        emulator.settle();
        let read = emulator.get_provider(&provider_arn).await;
        read.expect_status(case, 200);
        assert_eq!(
            read.text(case, "Status"),
            state::PROVIDER_STATUS_SYNC_COMPLETED,
            "case {case:?}: a synchronisation whose span has passed has completed, got {}",
            read.document
        );
        let completed = read.instant(case, "LastSyncCompletedAt");
        assert!(
            completed >= answered,
            "case {case:?}: a synchronisation completes no earlier than it started, got \
             started={answered} and completed={completed}"
        );
        previous_started = answered;
    }
}

/// RULE: an operation addressed by a `ResourceProviderArn` this emulator holds no provider for
/// is refused 404 `ResourceNotFoundException`, naming the provider the request asked about —
/// never answered with an empty provider and never served as if it existed.
///
/// The rows differ along what "holds no such provider" generalises over: an identifier nothing
/// minted, a held provider re-addressed as another Region's or another account's, and a held
/// provider's identifier under another provider TYPE. Both operations addressed by that ARN are
/// driven over every row.
#[tokio::test]
async fn provider_reads_and_syncs_refuse_an_arn_naming_no_provider() {
    let emulator = Emulator::new();
    let (_, held) = emulator.provider_on_a_new_appliance("absent").await;
    let account = engine::EMULATOR_ACCOUNT_ID;

    let absent: Vec<(&str, String)> = vec![
        (
            "an identifier nothing minted",
            format!(
                "arn:aws:backup-external:{REGION}:{account}:resource-provider:vmware-vcenter/\
                 00000000000000000000000000000000"
            ),
            ),
        (
            "the held provider re-addressed as another Region's",
            held.replace(REGION, "us-east-1"),
        ),
        (
            "the held provider re-addressed as another account's",
            held.replace(account, "123456789012"),
        ),
        (
            "the held provider's identifier under another provider type",
            held.replace("vmware-vcenter", "mssql-server"),
        ),
    ];

    for (case, arn) in &absent {
        let expected = format!(
            "Resource provider not found: {}",
            arn.rsplit("resource-provider:")
                .next()
                .expect("a provider ARN names the provider after its resource type")
        );
        for (operation, answer) in [
            ("GetResourceProvider", emulator.get_provider(arn).await),
            ("StartResourceProviderSync", emulator.start_sync(arn).await),
        ] {
            answer.expect_status(case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?} on {operation}: got {}",
                answer.document
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?} on {operation}: expected {expected:?}, got {:?}",
                answer.message()
            );
        }
    }

    // The provider this emulator really holds is still served, so the refusals above are about
    // the ARN that was named and not about an empty store.
    let read = emulator.get_provider(&held).await;
    read.expect_status("the held provider", 200);
}

/// RULE: a provider that is on its way to another appliance or out of the service serves no
/// synchronisation — it is refused 409 `ConflictException` naming the provider, the status it
/// stands in and the call that was refused — and nothing of the provider changes.
///
/// The rows are the statuses a provider leaves in (`DELETING`, `MIGRATING`), which no operation
/// of this slice reaches yet, so each is arranged on the stored record.
#[tokio::test]
async fn a_sync_is_refused_while_the_provider_is_leaving() {
    for status in [
        state::PROVIDER_STATUS_DELETING,
        state::PROVIDER_STATUS_MIGRATING,
    ] {
        let case = status;
        let emulator = Emulator::new();
        let (_, provider_arn) = emulator.provider_on_a_new_appliance(case).await;
        let before = emulator.get_provider(&provider_arn).await;
        before.expect_status(case, 200);
        let started_before = before.instant(case, "LastSyncStartedAt");
        emulator.hold_provider_in(&provider_arn, status);

        let answer = emulator.start_sync(&provider_arn).await;
        answer.expect_status(case, 409);
        assert_eq!(
            answer.error_code(),
            "ConflictException",
            "case {case:?}: got {}",
            answer.document
        );
        let provider_id = provider_arn
            .rsplit("resource-provider:")
            .next()
            .expect("a provider ARN names the provider after its resource type");
        let expected = format!(
            "Cannot sync resource provider {provider_id}: resource provider is in state {status}."
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );

        // Nothing of the provider changed: it stands where it stood and no synchronisation
        // was started.
        let after = emulator.get_provider(&provider_arn).await;
        after.expect_status(case, 200);
        assert_eq!(
            after.text(case, "Status"),
            status,
            "case {case:?}: a refused call leaves the provider where it stood, got {}",
            after.document
        );
        assert_eq!(
            after.instant(case, "LastSyncStartedAt"),
            started_before,
            "case {case:?}: a refused call starts no synchronisation"
        );
    }
}

/// RULE: a provider is created ON an appliance, so a create naming an appliance this emulator
/// holds none of is refused 404 `ResourceNotFoundException` and one naming an appliance on its
/// way out is refused 409 `ConflictException` — each with nothing stored.
#[tokio::test]
async fn a_create_refuses_an_appliance_it_cannot_resolve_or_use() {
    let emulator = Emulator::new();
    let appliance_arn = emulator.create_appliance("appliance-refusals").await;
    let account = engine::EMULATOR_ACCOUNT_ID;
    let (provider_configuration, target_configuration) = configuration_for("VMWARE_VCENTER");
    let body = |appliance: &str| {
        json!({
            "ApplianceArn": appliance,
            "ProviderType": "VMWARE_VCENTER",
            "ProviderConfiguration": provider_configuration,
            "TargetConfiguration": target_configuration,
        })
    };

    // (case, the appliance ARN, the expected status, code and message).
    let ghost = format!(
        "arn:aws:backup-external:{REGION}:{account}:appliance:\
         00000000-0000-4000-8000-000000000000"
    );
    let other_region = appliance_arn.replace(REGION, "us-east-1");
    let rows: Vec<(&str, &str, u16, &str, String)> = vec![
        (
            "an appliance identifier nothing minted",
            ghost.as_str(),
            404,
            "ResourceNotFoundException",
            "Appliance not found: 00000000-0000-4000-8000-000000000000".to_string(),
        ),
        (
            "the held appliance re-addressed as another Region's",
            other_region.as_str(),
            404,
            "ResourceNotFoundException",
            format!(
                "Appliance not found: {}",
                appliance_arn
                    .rsplit(':')
                    .next()
                    .expect("an appliance ARN ends in its identifier")
            ),
        ),
    ];
    for (case, appliance, status, code, message) in rows {
        let answer = emulator.create_provider(body(appliance)).await;
        answer.expect_status(case, status);
        assert_eq!(
            answer.error_code(),
            code,
            "case {case:?}: got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            message,
            "case {case:?}: expected {message:?}, got {:?}",
            answer.message()
        );
    }

    // An appliance on its way out serves no create: it is deleted here through its own
    // operation, and the deletion of a nodeless appliance is complete as of that call.
    let deleted = emulator
        .call(
            "DELETE",
            &format!("/appliances/appliance/{}", encoded(&appliance_arn)),
            None,
        )
        .await;
    deleted.expect_status("the deletion", 200);
    let answer = emulator.create_provider(body(&appliance_arn)).await;
    answer.expect_status("a deleted appliance", 409);
    assert_eq!(
        answer.error_code(),
        "ConflictException",
        "a deleted appliance: got {}",
        answer.document
    );
    let appliance_id = appliance_arn
        .rsplit(':')
        .next()
        .expect("an appliance ARN ends in its identifier");
    assert_eq!(
        answer.message(),
        format!(
            "Cannot create a resource provider on appliance {appliance_id}: appliance is in \
             state {}.",
            state::STATUS_DELETED
        ),
        "a deleted appliance: got {:?}",
        answer.message()
    );
}

/// RULE: `ProviderConfiguration` is "the configuration for a resource provider, according to its
/// type", so a create whose configuration is not the one its `ProviderType` names is refused 400
/// `ValidationException` and stores nothing.
///
/// The rows pair each published `ResourceProviderType` with the configuration of the NEXT type
/// the model publishes, so the disagreement is asserted over every type rather than over one
/// pair, and the matching configuration of each is asserted to be accepted.
#[tokio::test]
async fn a_create_refuses_a_configuration_that_is_not_the_requested_type() {
    let emulator = Emulator::new();
    let appliance_arn = emulator.create_appliance("configuration").await;

    for (index, provider_type) in RESOURCE_PROVIDER_TYPE_VALUES.iter().enumerate() {
        let other = RESOURCE_PROVIDER_TYPE_VALUES[(index + 1) % RESOURCE_PROVIDER_TYPE_VALUES.len()];
        let case = format!("{provider_type} configured as {other}");
        let (mismatched, _) = configuration_for(other);
        let (_, target_configuration) = configuration_for(provider_type);
        let answer = emulator
            .create_provider(json!({
                "ApplianceArn": appliance_arn,
                "ProviderType": provider_type,
                "ProviderConfiguration": mismatched,
                "TargetConfiguration": target_configuration,
            }))
            .await;
        answer.expect_status(&case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            format!(
                "ProviderConfiguration is not the configuration of a {provider_type} resource \
                 provider."
            ),
            "case {case:?}: got {:?}",
            answer.message()
        );

        // The matching configuration of the same type is accepted, so the refusal is about the
        // disagreement and not about the type.
        let (matching, target_configuration) = configuration_for(provider_type);
        let accepted = emulator
            .create_provider(json!({
                "ApplianceArn": appliance_arn,
                "ProviderType": provider_type,
                "ProviderConfiguration": matching,
                "TargetConfiguration": target_configuration,
            }))
            .await;
        accepted.expect_status(&case, 201);
    }
}

/// RULE: `CreateResourceProvider` is `@idempotent` and its `ClientToken` is the
/// `@idempotencyToken`, so a repeat of one request under one token mints ONE provider and
/// answers with it, while the same token presented with OTHER parameters is refused 400
/// `ValidationException` and mints nothing.
///
/// The rows differ along which parameter the second call changed — a scalar, the
/// configuration, and a tag map — so the token is asserted to identify the whole request.
#[tokio::test]
async fn a_repeated_client_token_mints_one_provider_and_a_reused_one_is_refused() {
    let emulator = Emulator::new();
    let appliance_arn = emulator.create_appliance("idempotency").await;
    let (provider_configuration, target_configuration) = configuration_for("VMWARE_VCENTER");
    let request = json!({
        "ApplianceArn": appliance_arn,
        "ClientToken": "token-one",
        "Name": "vcenter-one",
        "ProviderType": "VMWARE_VCENTER",
        "ProviderConfiguration": provider_configuration,
        "TargetConfiguration": target_configuration,
        "Tags": { "team": "orders" },
    });

    let first = emulator.create_provider(request.clone()).await;
    first.expect_status("the first call", 201);
    let provider_arn = first.text("the first call", "Arn");
    let repeat = emulator.create_provider(request.clone()).await;
    repeat.expect_status("a repeat under the same token", 201);
    assert_eq!(
        repeat.text("a repeat under the same token", "Arn"),
        provider_arn,
        "a repeat under one token is answered with the provider the first call minted"
    );

    let mut changed: Vec<(&str, Value)> = Vec::new();
    let mut row = request.clone();
    row["Name"] = json!("vcenter-two");
    changed.push(("another name", row));
    let mut row = request.clone();
    row["ProviderConfiguration"] = json!({
        "VmwareVcenter": { "Endpoint": "other.example.internal", "MaxConcurrentVmBackups": 4 }
    });
    changed.push(("another configuration", row));
    let mut row = request.clone();
    row["Tags"] = json!({ "team": "billing" });
    changed.push(("another tag value", row));

    for (case, body) in changed {
        let answer = emulator.create_provider(body).await;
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
            "case {case:?}: got {:?}",
            answer.message()
        );
    }

    // Exactly one provider was minted under that token, and it is the one every accepted call
    // answered with.
    let read = emulator.get_provider(&provider_arn).await;
    read.expect_status("the minted provider", 200);
    assert_eq!(
        read.text("the minted provider", "Name"),
        "vcenter-one",
        "the stored provider is the one the first call asked for, got {}",
        read.document
    );
}
