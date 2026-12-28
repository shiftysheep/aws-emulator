// SPDX-License-Identifier: CC0-1.0

//! The record a state-changing Connect-instance call leaves behind, end to end over
//! the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves,
//! so each assertion exercises the restJson1 wire protocol, the modelled constraints
//! and the handlers together. The rule under test:
//!
//! * a call that is asked to change a Connect instance leaves EXACTLY ONE structured
//!   record naming the operation, the access key id the request presented, the
//!   instance the request named and how the call ended — the accepted outcome when the
//!   instance changed, and the name of the modelled error otherwise — so an attempt is
//!   as visible when it was refused as when it succeeded, whichever operation was
//!   called;
//! * repeating a refused attempt leaves one record per attempt;
//! * a reporting call leaves none, and so does a request the modelled constraints
//!   refuse before any handler runs;
//! * no record carries what the instance holds — a key or resource ARN, a limits or
//!   integration config — only wire metadata and the instance id the request named.

use serde_json::{json, Value};

use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    MAX_COMMUNICATION_LIMITS, ONBOARDING_STATUS_FAILED, ONBOARDING_STATUS_SUCCEEDED,
};

use super::common::{call, create_campaign, error_code, router, Harness};
// The fixture of the suite that OWNS the onboarding-job remover: how a case reaches a
// job the clock settles FAILED, and the poll that waits for the status a job settles at
// — so the rows below reach those states through that fixture rather than a second copy
// of it.
use super::onboarding_job_deletion::{await_status, on_a_key_that_resolves_to_nothing};
// The fixture of the suite that OWNS the dependency a removal of the record weighs: how
// a case reaches a job the clock settles FAILED on an instance whose campaigns still
// hold the record, which is one of the states the job remover answers from — reached
// through that fixture rather than a second copy of it.
use super::onboarding_record_campaign_dependency::job_that_failed;

/// The region every case here signs for; nothing in an audit record is
/// region-dependent, so one is enough.
const REGION: &str = "us-east-1";

/// The access key id [`super::common::authorization`] presents, which is what the
/// record names as the caller.
const CALLER_AKID: &str = "AKIDEXAMPLE";

/// How the instance under a row has to be set up before the row's request runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setup {
    /// Nothing at all: the service holds no record of the instance, and neither does
    /// the account's Connect instance registry.
    Fresh,
    /// The account's Connect registry holds the instance, so there is an instance to
    /// onboard, and this service holds nothing for it yet.
    Registered,
    /// `StartInstanceOnboardingJob` has been called and the clock has NOT yet
    /// finished the job, so the instance is at the transient status.
    Onboarding,
    /// The onboarding job has finished, so the instance has a configuration.
    Onboarded,
    /// The onboarding job has settled FAILED — started on a KMS key that resolves to
    /// nothing — which is the one status its own remover clears, so a row on this setup
    /// reaches the exit that really changes what the service holds for the instance.
    Failed,
    /// The onboarding job has finished AND the instance owns a campaign, so the
    /// configuration record its readers resolve is one that campaign depends on: a call
    /// that would take the record out of that state without saying what is to become of
    /// the campaign is refused for the conflict with the instance's current state.
    HeldByCampaigns,
    /// The onboarding job has settled FAILED AND the instance still owns a campaign:
    /// the record is at the one status its own remover clears, and the campaigns of the
    /// instance depend on it, so that remover is answered from the dependency rather
    /// than from the status of the job ([`job_that_failed`] is how a case gets here).
    FailedHeldByCampaigns,
}

impl Setup {
    /// The `encryptionConfig` the instance's onboarding job is started on before the
    /// row's request runs, and the status the clock settles that job at — `None` for a
    /// setup that needs no settled job.
    ///
    /// A job on the service's own key needs no key of the caller's and so SUCCEEDS;
    /// one on a key that resolves to nothing cannot be finished and so FAILS
    /// ([`on_a_key_that_resolves_to_nothing`]).
    fn settled_job(self) -> Option<(Value, &'static str)> {
        match self {
            // The setups that end with a campaign START on the service's own key
            // whatever status they end at, since only an instance whose job SUCCEEDED
            // is a campaign target at all.
            Self::Onboarded | Self::HeldByCampaigns | Self::FailedHeldByCampaigns => {
                Some((service_key_config(), ONBOARDING_STATUS_SUCCEEDED))
            }
            Self::Failed => Some((
                on_a_key_that_resolves_to_nothing(),
                ONBOARDING_STATUS_FAILED,
            )),
            Self::Fresh | Self::Registered | Self::Onboarding => None,
        }
    }

    /// Whether the instance under this setup is given a campaign, so that the record
    /// its readers resolve is one a campaign of the instance depends on.
    fn takes_a_campaign(self) -> bool {
        matches!(self, Self::HeldByCampaigns | Self::FailedHeldByCampaigns)
    }
}

/// The `encryptionConfig` every row that needs a finished onboarding job is onboarded
/// on: the service's own key, which needs no key of the caller's.
///
/// It is also what the conflict row below asks to be onboarded OFF — a start naming any
/// other configuration would re-start the job on the record the instance's campaign
/// holds.
fn service_key_config() -> Value {
    json!({"enabled": false})
}

/// One row: the request to drive against one instance, and the single audit record it
/// is expected to leave (`None` for a reporting call, which leaves none).
struct Row {
    case: &'static str,
    instance: &'static str,
    setup: Setup,
    method: &'static str,
    /// Appended to `/v2/connect-instance/{instance}` — the instance-scoped routes.
    path: &'static str,
    body: Value,
    status: u16,
    /// The modelled error code the response is expected to carry, if any.
    error: Option<&'static str>,
    /// `(operation, outcome)` of the record the call must leave.
    record: Option<(&'static str, &'static str)>,
}

/// An instance-wide communication-limits config whose `communicationLimitsList` holds
/// `count` entries, as `PutInstanceCommunicationLimits` takes it. Each entry is inside
/// `CommunicationLimit`'s own modelled bounds (`maxCountPerRecipient` at least 1,
/// `frequency` in 1..30, `unit` from `CommunicationLimitTimeUnit`), so the only thing a
/// case turns on is the LENGTH.
///
/// Shared with [`super::instance_mutation_audit_refusal_paths`], which drives the same
/// operation on other lengths, so this crate keeps one builder for the config.
pub(crate) fn limits_body(count: usize) -> Value {
    let entries: Vec<Value> = (0..count)
        .map(|index| json!({"maxCountPerRecipient": index + 1, "frequency": 1, "unit": "DAY"}))
        .collect();
    json!({"communicationLimitsConfig": {"allChannelSubtypes": {
        "communicationLimitsList": entries,
    }}})
}

/// [`limits_body`] carrying one entry MORE than `communicationLimitsList` admits — the
/// list's modelled `@length` maximum, which the crate restates once as
/// `state::MAX_COMMUNICATION_LIMITS`. A union member's `@length` is one the boundary
/// walk does not reach, so this is the handler's own refusal, taken before the instance
/// is looked up.
fn over_long_limits_body() -> Value {
    limits_body(MAX_COMMUNICATION_LIMITS + 1)
}

/// An `IntegrationIdentifier` whose Lambda ARN is outside `LambdaArn`'s `@pattern` —
/// its account field is not twelve digits. The ARN is also what no audit record may
/// repeat.
fn malformed_integration_identifier() -> Value {
    json!({"integrationIdentifier": {"lambda": {
        "functionArn": "arn:aws:lambda:us-east-1:123:function:short-account",
    }}})
}

/// A Lambda integration config, as `PutConnectInstanceIntegration` takes it. The ARN
/// it carries is what no audit record may repeat.
pub(crate) fn integration_body() -> Value {
    json!({"integrationConfig": {"lambda": {
        "functionArn": "arn:aws:lambda:us-east-1:000000000000:function:audited-handler",
    }}})
}

/// The `IntegrationIdentifier` naming the integration [`integration_body`]
/// configures, as `DeleteConnectInstanceIntegration` takes it.
pub(crate) fn integration_identifier() -> Value {
    json!({"integrationIdentifier": {"lambda": {
        "functionArn": "arn:aws:lambda:us-east-1:000000000000:function:audited-handler",
    }}})
}

/// A Customer Profiles integration config whose `objectTypeNames` map is keyed by an
/// event type the model's `EventType` catalog does not hold, which
/// `PutConnectInstanceIntegration` refuses inside the handler — so the attempt is one
/// this trail records.
pub(crate) fn off_catalog_integration_body() -> Value {
    json!({"integrationConfig": {"customerProfiles": {
        "domainArn": "arn:aws:profile:us-east-1:000000000000:domains/audited-domain",
        "objectTypeNames": {"Campaign-Fax": "object-type"},
    }}})
}

/// The table: one row per (operation, outcome) pair this service can answer an
/// instance-scoped call with once a handler has seen the request, plus the reporting
/// calls that must leave nothing.
///
/// The rows differ along the operation called and along the outcome it ends in —
/// accepted, and each modelled refusal that operation can answer — which is what the
/// rule generalises over. A pair the service reaches from more than one state is driven
/// once per state, so some pairs carry several rows.
///
/// Two neighbouring suites own the pairs this table hands off: the exits decided
/// BEFORE the instance is looked up — the server fault, and the bad request a handler
/// weighs on the body itself — belong to
/// `instance_mutation_audit_refusal_paths.rs`, and the remaining pairs of the two
/// INTEGRATION mutators — the conflict the store's own ceiling answers and the accepted
/// exit of `DeleteConnectInstanceIntegration` — to `integration_mutation_audit.rs`. The
/// only exits no suite drives are the ones no request reaches: a handler's backstop on
/// a body the boundary validator refuses first.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "onboarding accepted",
            instance: "audit-onboard-ok",
            setup: Setup::Registered,
            method: "PUT",
            path: "/onboarding",
            body: json!({"encryptionConfig": {"enabled": false}}),
            status: 200,
            error: None,
            record: Some(("StartInstanceOnboardingJob", "accepted")),
        },
        Row {
            case: "onboarding refused: the account holds no such Connect instance",
            instance: "audit-onboard-unknown",
            setup: Setup::Fresh,
            method: "PUT",
            path: "/onboarding",
            body: json!({"encryptionConfig": {"enabled": false}}),
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some(("StartInstanceOnboardingJob", "ResourceNotFoundException")),
        },
        Row {
            case: "onboarding refused: encryption enabled with no key",
            instance: "audit-onboard-no-key",
            setup: Setup::Fresh,
            method: "PUT",
            path: "/onboarding",
            body: json!({"encryptionConfig": {"enabled": true}}),
            status: 400,
            error: Some("ValidationException"),
            record: Some(("StartInstanceOnboardingJob", "ValidationException")),
        },
        // The WRITER of the configuration record answers the same conflict its removers
        // do: a start asking for a configuration other than the one the instance is on
        // would re-start the job ON the record the instance's campaign depends on, and
        // this call says nothing about what is to become of that campaign.
        Row {
            case: "onboarding refused: the instance's campaigns hold the configuration",
            instance: "audit-onboard-held",
            setup: Setup::HeldByCampaigns,
            method: "PUT",
            path: "/onboarding",
            body: json!({"encryptionConfig": {"enabled": false, "encryptionType": "KMS"}}),
            status: 409,
            error: Some("ConflictException"),
            record: Some(("StartInstanceOnboardingJob", "ConflictException")),
        },
        Row {
            case: "instance limits accepted",
            instance: "audit-limits-ok",
            setup: Setup::Onboarded,
            method: "PUT",
            path: "/communication-limits",
            body: limits_body(1),
            status: 200,
            error: None,
            record: Some(("PutInstanceCommunicationLimits", "accepted")),
        },
        Row {
            case: "instance limits refused: no configuration",
            instance: "audit-limits-missing",
            setup: Setup::Fresh,
            method: "PUT",
            path: "/communication-limits",
            body: limits_body(1),
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some((
                "PutInstanceCommunicationLimits",
                "ResourceNotFoundException",
            )),
        },
        // The same outcome from the OTHER half of the question "is this instance usable
        // by Campaigns?": the account's registry does hold the instance, so the registry
        // half passes and it is this service's own store — holding no finished
        // onboarding job for the instance — that answers. One row per state that store
        // distinguishes while it holds no finished job: no record of the instance at
        // all, a job the clock has not finished yet, and a job it settled FAILED.
        Row {
            case: "instance limits refused: registered, never onboarded",
            instance: "audit-limits-registered",
            setup: Setup::Registered,
            method: "PUT",
            path: "/communication-limits",
            body: limits_body(1),
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some((
                "PutInstanceCommunicationLimits",
                "ResourceNotFoundException",
            )),
        },
        Row {
            case: "instance limits refused: onboarding not finished",
            instance: "audit-limits-onboarding",
            setup: Setup::Onboarding,
            method: "PUT",
            path: "/communication-limits",
            body: limits_body(1),
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some((
                "PutInstanceCommunicationLimits",
                "ResourceNotFoundException",
            )),
        },
        Row {
            case: "instance limits refused: onboarding failed",
            instance: "audit-limits-failed",
            setup: Setup::Failed,
            method: "PUT",
            path: "/communication-limits",
            body: limits_body(1),
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some((
                "PutInstanceCommunicationLimits",
                "ResourceNotFoundException",
            )),
        },
        Row {
            case: "instance limits refused: more limits than the list admits",
            instance: "audit-limits-too-many",
            setup: Setup::Onboarded,
            method: "PUT",
            path: "/communication-limits",
            body: over_long_limits_body(),
            status: 400,
            error: Some("ValidationException"),
            record: Some(("PutInstanceCommunicationLimits", "ValidationException")),
        },
        // The same refusal on an instance this service holds nothing for: the
        // over-long list is weighed before the instance is resolved, so the attempt
        // ends in the bad request and is recorded as that outcome and no other.
        Row {
            case: "instance limits refused: more limits than the list admits, no configuration",
            instance: "audit-limits-too-many-missing",
            setup: Setup::Fresh,
            method: "PUT",
            path: "/communication-limits",
            body: over_long_limits_body(),
            status: 400,
            error: Some("ValidationException"),
            record: Some(("PutInstanceCommunicationLimits", "ValidationException")),
        },
        Row {
            case: "integration accepted",
            instance: "audit-integration-ok",
            setup: Setup::Onboarded,
            method: "PUT",
            path: "/integrations",
            body: integration_body(),
            status: 200,
            error: None,
            record: Some(("PutConnectInstanceIntegration", "accepted")),
        },
        Row {
            case: "integration refused: instance not onboarded",
            instance: "audit-integration-missing",
            setup: Setup::Fresh,
            method: "PUT",
            path: "/integrations",
            body: integration_body(),
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some(("PutConnectInstanceIntegration", "ResourceNotFoundException")),
        },
        Row {
            case: "integration refused: an object type key outside the modelled catalog",
            instance: "audit-integration-bad-key",
            setup: Setup::Onboarded,
            method: "PUT",
            path: "/integrations",
            body: off_catalog_integration_body(),
            status: 400,
            error: Some("ValidationException"),
            record: Some(("PutConnectInstanceIntegration", "ValidationException")),
        },
        Row {
            case: "integration delete refused: nothing under that identifier",
            instance: "audit-integration-delete",
            setup: Setup::Onboarded,
            method: "POST",
            path: "/integrations/delete",
            body: integration_identifier(),
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some((
                "DeleteConnectInstanceIntegration",
                "ResourceNotFoundException",
            )),
        },
        // The identifier's ARN is judged off the generated schema of the structure
        // behind the union member, so the boundary validator refuses it BEFORE the
        // handler runs: the request never reaches an instance mutation, which is why it
        // leaves no record of one — unlike the over-long list above, whose `@length`
        // sits on the union member itself and so is the handler's own refusal.
        Row {
            case: "integration delete refused at the boundary: an ARN outside the modelled bounds",
            instance: "audit-integration-delete-bad-arn",
            setup: Setup::Onboarded,
            method: "POST",
            path: "/integrations/delete",
            body: malformed_integration_identifier(),
            status: 400,
            error: Some("ValidationException"),
            record: None,
        },
        Row {
            case: "config delete accepted",
            instance: "audit-config-ok",
            setup: Setup::Onboarded,
            method: "DELETE",
            path: "/config",
            body: Value::Null,
            status: 200,
            error: None,
            record: Some(("DeleteConnectInstanceConfig", "accepted")),
        },
        Row {
            case: "config delete refused: no configuration",
            instance: "audit-config-missing",
            setup: Setup::Fresh,
            method: "DELETE",
            path: "/config",
            body: Value::Null,
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some(("DeleteConnectInstanceConfig", "ResourceNotFoundException")),
        },
        Row {
            case: "config delete refused: onboarding not finished",
            instance: "audit-config-onboarding",
            setup: Setup::Onboarding,
            method: "DELETE",
            path: "/config",
            body: Value::Null,
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some(("DeleteConnectInstanceConfig", "ResourceNotFoundException")),
        },
        // The refusal `campaignDeletionPolicy` exists for: the instance still owns a
        // campaign and the request asked for none of them to go, so the configuration
        // they depend on stays and the conflict with the instance's current state is
        // what the call is answered with.
        Row {
            case: "config delete refused: the instance's campaigns hold the configuration",
            instance: "audit-config-held",
            setup: Setup::HeldByCampaigns,
            method: "DELETE",
            path: "/config",
            body: Value::Null,
            status: 409,
            error: Some("InvalidStateException"),
            record: Some(("DeleteConnectInstanceConfig", "InvalidStateException")),
        },
        // `campaignDeletionPolicy` targets a modelled enum, so an off-catalog value
        // is refused by the boundary validator BEFORE the handler runs: the request
        // never reaches an instance mutation, which is why it leaves no record of one.
        Row {
            case: "config delete refused at the boundary: off-catalog campaign deletion policy",
            instance: "audit-config-policy",
            setup: Setup::Onboarded,
            method: "DELETE",
            path: "/config?campaignDeletionPolicy=NOPE",
            body: Value::Null,
            status: 400,
            error: Some("ValidationException"),
            record: None,
        },
        // The ONLY exit of this operation that changes what this service holds for the
        // instance: the job settled FAILED, which is the one status it clears.
        Row {
            case: "onboarding job delete accepted: the job failed",
            instance: "audit-job-failed",
            setup: Setup::Failed,
            method: "DELETE",
            path: "/onboarding",
            body: Value::Null,
            status: 200,
            error: None,
            record: Some(("DeleteInstanceOnboardingJob", "accepted")),
        },
        Row {
            case: "onboarding job delete refused: no job",
            instance: "audit-job-missing",
            setup: Setup::Fresh,
            method: "DELETE",
            path: "/onboarding",
            body: Value::Null,
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: Some(("DeleteInstanceOnboardingJob", "ResourceNotFoundException")),
        },
        Row {
            case: "onboarding job delete refused: job in progress",
            instance: "audit-job-in-progress",
            setup: Setup::Onboarding,
            method: "DELETE",
            path: "/onboarding",
            body: Value::Null,
            status: 409,
            error: Some("InvalidStateException"),
            record: Some(("DeleteInstanceOnboardingJob", "InvalidStateException")),
        },
        Row {
            case: "onboarding job delete refused: job succeeded",
            instance: "audit-job-succeeded",
            setup: Setup::Onboarded,
            method: "DELETE",
            path: "/onboarding",
            body: Value::Null,
            status: 409,
            error: Some("InvalidStateException"),
            record: Some(("DeleteInstanceOnboardingJob", "InvalidStateException")),
        },
        // The third state this remover answers the same conflict from: the job settled
        // FAILED — the one status it clears — while the campaigns of the instance still
        // depend on the configuration that record is, so the removal is refused for the
        // dependency rather than for the status of the job. Which of the two arms
        // answered is pinned by `onboarding_record_campaign_dependency.rs`, whose cases
        // assert the dependency sentence this state is answered with; what this row adds
        // is the record the attempt leaves.
        Row {
            case: "onboarding job delete refused: job failed, the instance's campaigns hold the record",
            instance: "audit-job-failed-held",
            setup: Setup::FailedHeldByCampaigns,
            method: "DELETE",
            path: "/onboarding",
            body: Value::Null,
            status: 409,
            error: Some("InvalidStateException"),
            record: Some(("DeleteInstanceOnboardingJob", "InvalidStateException")),
        },
        // The reporting side of the rule: a call that only reports leaves no record,
        // whether it finds the instance or not.
        Row {
            case: "config read",
            instance: "audit-read-config",
            setup: Setup::Onboarded,
            method: "GET",
            path: "/config",
            body: Value::Null,
            status: 200,
            error: None,
            record: None,
        },
        Row {
            case: "config read of an instance with no configuration",
            instance: "audit-read-missing",
            setup: Setup::Fresh,
            method: "GET",
            path: "/config",
            body: Value::Null,
            status: 404,
            error: Some("ResourceNotFoundException"),
            record: None,
        },
        Row {
            case: "onboarding status read",
            instance: "audit-read-onboarding",
            setup: Setup::Onboarded,
            method: "GET",
            path: "/onboarding",
            body: Value::Null,
            status: 200,
            error: None,
            record: None,
        },
        Row {
            case: "instance limits read",
            instance: "audit-read-limits",
            setup: Setup::Onboarded,
            method: "GET",
            path: "/communication-limits",
            body: Value::Null,
            status: 200,
            error: None,
            record: None,
        },
        Row {
            case: "integration list",
            instance: "audit-read-integrations",
            setup: Setup::Onboarded,
            method: "GET",
            path: "/integrations",
            body: Value::Null,
            status: 200,
            error: None,
            record: None,
        },
    ]
}

/// `StartInstanceOnboardingJob` for `instance` on `encryption_config`, asserted to
/// have started — on an instance registered in the account's Connect registry first,
/// since onboarding resolves the `connectInstanceId` against it.
///
/// The configuration is what decides the outcome the job the clock owes settles on, so
/// it is how a row reaches a SUCCEEDED job and how another reaches a FAILED one.
async fn start_onboarding_on(
    router: &Harness,
    instance: &str,
    case: &str,
    encryption_config: &Value,
) {
    router.register_connect_instance(REGION, instance);
    let (status, body) = call(
        router,
        REGION,
        "PUT",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &json!({"encryptionConfig": encryption_config}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 starting onboarding for {instance}, got {status} {body}"
    );
}

/// [`start_onboarding_on`] the service's own key, the configuration every row that
/// needs an onboarded instance is onboarded on.
async fn start_onboarding(router: &Harness, instance: &str, case: &str) {
    start_onboarding_on(router, instance, case, &service_key_config()).await;
}

/// Give `instance` the one campaign that holds its configuration record, so a call
/// asked to take that record out of the state its readers resolve has a dependency to
/// weigh. The instance is already onboarded by the time this runs, which is what makes
/// it a campaign target at all.
async fn hold_with_a_campaign(router: &Harness, instance: &str) {
    create_campaign(
        router,
        REGION,
        instance,
        &format!("{instance}-holding-campaign"),
        None,
    )
    .await;
}

/// Every state-changing instance call leaves one record naming how it ended, and
/// every reporting one leaves none.
#[tokio::test]
async fn every_instance_mutation_records_how_it_ended() {
    let captured = audit_capture();
    let router = router();
    let rows = rows();

    // The rows needing a SETTLED onboarding job start theirs together, so the span the
    // clock owes is waited out once rather than once per row; each is then waited on
    // until it reports the status its own configuration settles it at. Nothing in the
    // emulator sleeps for that transition — the record stores the due instant — so the
    // wait is on the CONDITION and not on a span of the clock.
    for row in &rows {
        if let Some((encryption_config, _)) = row.setup.settled_job() {
            start_onboarding_on(&router, row.instance, row.case, &encryption_config).await;
        }
    }
    for row in &rows {
        if let Some((_, settles_at)) = row.setup.settled_job() {
            await_status(&router, row.instance, settles_at).await;
        }
    }
    // Only an instance whose job has finished takes a campaign, so the rows whose record
    // is HELD by one get theirs once every job above has settled.
    for row in rows.iter().filter(|row| row.setup.takes_a_campaign()) {
        hold_with_a_campaign(&router, row.instance).await;
    }
    // A row whose record has to be FAILED *under* those campaigns is brought there last:
    // the configuration is removed with the campaigns retained and the instance is
    // onboarded again on a key that resolves to nothing, so the record the campaigns
    // still hold carries a job the clock settles FAILED.
    for row in rows
        .iter()
        .filter(|row| row.setup == Setup::FailedHeldByCampaigns)
    {
        job_that_failed(&router, row.instance, row.case).await;
    }

    for row in &rows {
        if row.setup == Setup::Registered {
            // The instance exists in the account's Connect registry and nowhere else:
            // this row's own request is what gives it an onboarding record.
            router.register_connect_instance(REGION, row.instance);
        }
        if row.setup == Setup::Onboarding {
            // Started and NOT waited out: the job is still at the transient status
            // when this row's request runs.
            start_onboarding(&router, row.instance, row.case).await;
        }

        // Whatever the setup wrote is already in the capture, so only the records this
        // row's own request adds are judged.
        let before = records_for(captured, row.instance).len();
        let (status, body) = call(
            &router,
            REGION,
            row.method,
            &format!("/v2/connect-instance/{}{}", row.instance, row.path),
            &row.body,
        )
        .await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected HTTP {}, got {status} {body}",
            row.case, row.status
        );
        if let Some(expected) = row.error {
            assert!(
                error_code(&body).ends_with(expected),
                "case {:?}: expected {expected}, got {:?}",
                row.case,
                error_code(&body)
            );
        }

        let mut after = records_for(captured, row.instance);
        let added = after.split_off(before);
        let outcomes: Vec<(String, String)> = added
            .iter()
            .map(|record| (field(record, "operation"), field(record, "outcome")))
            .collect();
        let expected: Vec<(String, String)> = row
            .record
            .map(|(operation, outcome)| vec![(operation.to_string(), outcome.to_string())])
            .unwrap_or_default();
        assert_eq!(
            outcomes, expected,
            "case {:?}: expected the audit records {expected:?}, got {outcomes:?} ({added:?})",
            row.case
        );

        for record in &added {
            assert_eq!(
                field(record, "caller_akid"),
                CALLER_AKID,
                "case {:?}: expected the record to name the presented access key id, \
                 got {record:?}",
                row.case
            );
            assert!(
                !record.contains("arn:"),
                "case {:?}: expected the record to carry nothing of what the instance \
                 holds, got {record:?}",
                row.case
            );
        }
    }
}

/// A refusal is not a state change, so repeating one is refused the same way — and
/// each attempt leaves its own record, because what the trail records is the attempt
/// rather than a change.
///
/// The rows differ along the operation and the refusal it answers with.
#[tokio::test]
async fn a_repeated_refusal_is_recorded_once_per_attempt() {
    let captured = audit_capture();
    let router = router();

    // Onboarded, so the onboarding-job delete is refused for the status its job is at
    // rather than for there being no job. The wait is on the CONDITION the record's due
    // instant produces — the status it reports — and not on a span of the clock.
    let instance = "audit-repeat-instance";
    start_onboarding(&router, instance, "repeated refusals").await;
    await_status(&router, instance, ONBOARDING_STATUS_SUCCEEDED).await;

    for (case, method, path, request, status, operation, outcome) in [
        (
            "onboarding job delete of a job that has not failed",
            "DELETE",
            "/onboarding",
            Value::Null,
            409u16,
            "DeleteInstanceOnboardingJob",
            "InvalidStateException",
        ),
        (
            "config delete of an instance with no configuration",
            "DELETE",
            "/config",
            Value::Null,
            404u16,
            "DeleteConnectInstanceConfig",
            "ResourceNotFoundException",
        ),
        (
            "instance limits carrying more limits than the list admits",
            "PUT",
            "/communication-limits",
            over_long_limits_body(),
            400u16,
            "PutInstanceCommunicationLimits",
            "ValidationException",
        ),
    ] {
        // The configuration delete rows run against an instance that has none: a
        // dedicated id per case keeps the two rows' records apart.
        let target = if path == "/config" {
            format!("{instance}-no-config")
        } else {
            instance.to_string()
        };
        let before = records_for(captured, &target).len();
        for attempt in 1..=3 {
            let (got, body) = call(
                &router,
                REGION,
                method,
                &format!("/v2/connect-instance/{target}{path}"),
                &request,
            )
            .await;
            assert_eq!(
                got, status,
                "case {case:?} attempt {attempt}: expected HTTP {status}, got {got} {body}"
            );
        }

        let mut after = records_for(captured, &target);
        let added = after.split_off(before);
        let outcomes: Vec<(String, String)> = added
            .iter()
            .map(|record| (field(record, "operation"), field(record, "outcome")))
            .collect();
        let expected: Vec<(String, String)> = (0..3)
            .map(|_| (operation.to_string(), outcome.to_string()))
            .collect();
        assert_eq!(
            outcomes, expected,
            "case {case:?}: expected one record per attempt, got {outcomes:?} ({added:?})"
        );
    }
}

/// The audit records the capture holds for `instance`, in the order they were
/// emitted.
///
/// Matched on the instance-id field's whole value — an instance id carries no
/// whitespace — so a record of an instance whose id merely starts with the same
/// characters is not picked up.
pub(crate) fn records_for(captured: &AuditCapture, instance: &str) -> Vec<String> {
    captured
        .audit_records()
        .into_iter()
        .filter(|record| field(record, "connect_instance_id") == instance)
        .collect()
}

/// The value one field carries in a rendered record.
pub(crate) fn field(record: &str, name: &str) -> String {
    record
        .split_once(&format!("{name}="))
        .map(|(_, rest)| rest.split(' ').next().unwrap_or_default())
        .unwrap_or_default()
        .to_string()
}

/// A `tracing` subscriber that keeps every event it is handed, rendered field by
/// field, so a case can assert on the records the handlers emit. Written against
/// `tracing` itself — a dependency this crate already carries — rather than pulling
/// in a collector crate.
#[derive(Clone, Default)]
pub(crate) struct AuditCapture {
    rendered: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl AuditCapture {
    /// Every event captured so far that carries the audit marker.
    fn audit_records(&self) -> Vec<String> {
        self.rendered
            .lock()
            .expect("the capture mutex is never poisoned")
            .iter()
            .filter(|rendered| rendered.contains("audit=true"))
            .cloned()
            .collect()
    }
}

impl tracing::Subscriber for AuditCapture {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Fields<'a>(&'a mut String);
        impl tracing::field::Visit for Fields<'_> {
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                use std::fmt::Write as _;
                let _ = write!(self.0, "{}={value} ", field.name());
            }

            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write as _;
                let _ = write!(self.0, "{}={value:?} ", field.name());
            }
        }

        let mut rendered = String::new();
        event.record(&mut Fields(&mut rendered));
        self.rendered
            .lock()
            .expect("the capture mutex is never poisoned")
            .push(rendered);
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

/// The capture, installed ONCE as the process-wide default subscriber.
///
/// It has to be global rather than thread-local: `tracing` caches each callsite's
/// interest GLOBALLY, computed from whatever subscriber the first thread to reach
/// that callsite happened to have, so with the harness running these suites in
/// parallel another case reaching an audit callsite first — with no subscriber
/// installed — caches it as "never" and a thread-local capture then sees nothing. One
/// global capture plus an interest-cache rebuild removes that ordering dependency;
/// the assertions above are scoped to the instance ids these cases name, so records
/// other cases produce into the same capture do not affect them.
pub(crate) fn audit_capture() -> &'static AuditCapture {
    static CAPTURE: std::sync::OnceLock<AuditCapture> = std::sync::OnceLock::new();
    CAPTURE.get_or_init(|| {
        let capture = AuditCapture::default();
        tracing::subscriber::set_global_default(capture.clone())
            .expect("these tests install no other global tracing subscriber");
        // Recompute interest for callsites a parallel case may already have reached —
        // and cached as "never" — before this subscriber existed.
        tracing::callsite::rebuild_interest_cache();
        capture
    })
}
