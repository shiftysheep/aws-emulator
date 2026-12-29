// SPDX-License-Identifier: CC0-1.0

//! What this service SAYS when a `connectInstanceId` names no instance it can serve,
//! end to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and
//! the handlers together. The rule under test: a 404 `ResourceNotFoundException` carries
//! the sentence the ANSWERING operation's own wire states, composed from the request and
//! never from the store, and every operation that states one sentence states exactly it —
//!
//! * the operations whose wire reports the instance's Campaigns CONFIGURATION as not
//!   found name the instance asked about (the config READ, and the two that write an
//!   instance's integrations);
//! * the operations whose wire reports the instance's USABILITY by Campaigns answer the
//!   service's fixed sentence about it, which carries nothing from the request
//!   (`CreateCampaign`, the integration LISTING, and the two on the instance's
//!   communication limits);
//! * the removal of the configuration reports the instance as NOT ONBOARDED, the fixed
//!   sentence its own wire states;
//! * the two whose own resource is the onboarding JOB report that record as not
//!   existing, naming the AWS account the call was made in beside the instance asked
//!   about — an onboarding record belongs to one account's instance, so that is how a
//!   caller tells "never onboarded in THIS account" from a cross-account mistake;
//! * the one that MINTS an instance's configuration reports the instance ID itself as
//!   unresolved, naming it: nothing of this service's own is missing there, the id
//!   names no Amazon Connect instance to onboard at all;
//! * the removal of one INTEGRATION of an instance this service CAN serve reports that
//!   the instance holds none under the identity the request named, naming the instance
//!   and the integration kind — the one class about a record of the integration plane
//!   rather than about the instance itself;
//!
//! so two operations that state one sentence cannot disagree about a request they both
//! refuse.
//!
//! The rows differ along what the rule generalises over: the operation (every
//! instance-scoped one, across all six classes the `Refusal` enum below declares),
//! the form of the instance id (its length bounds, the punctuation its pattern admits,
//! the uuid form a Connect instance id takes) and WHY the request cannot be served —
//! the instance unknown to Amazon Connect, registered but never onboarded, onboarding
//! still in progress, onboarded only in another region, its configuration deleted since,
//! or the instance served and the integration the request names not held.
//!
//! Not every class reports on every one of those states, which is what
//! `Refusal::refuses` states: a class answers its 404 only where the state the request
//! meets is the one that class reports on, and an operation the state gives something
//! to SERVE is served instead — pinned, for the class that is served in five of the
//! six states, by `the_onboarding_start_refuses_only_an_unregistered_instance`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    instance_config_not_found_message, instance_id_not_found_message,
    instance_integration_not_found_message, onboarding_job_not_found_message, IntegrationKind,
    INSTANCE_NOT_FOUND_MESSAGE, INSTANCE_NOT_ONBOARDED_MESSAGE,
};

use super::common::{call, error_code, onboard_instance, router, Harness};

/// The region every case signs for unless it is about more than one.
const REGION: &str = "us-east-1";

/// A second region, for the row whose instance is onboarded only through another
/// region's endpoint: its configuration is that region's resource, so this one holds
/// none.
const OTHER_REGION: &str = "eu-west-1";

/// The ARN every row that names an integration identity asks under: a Lambda function
/// no case here puts an integration of, so the identity names nothing the instance
/// holds.
const PROBE_FUNCTION_ARN: &str = "arn:aws:lambda:us-east-1:000000000000:function:refusal-probe";

/// The integration kind that identity is of — the union member it is carried in, which
/// is part of the sentence the integration class states. One kind is enough HERE, where
/// the rule under test is which class each operation states; the wording across all
/// three kinds the `IntegrationIdentifier` union declares is pinned by
/// `instance_integration_refusal_message.rs`.
const PROBE_INTEGRATION_KIND: IntegrationKind = IntegrationKind::Lambda;

/// Which sentence an operation's own wire states, and so which text its 404 carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Refusal {
    /// The instance's Campaigns configuration reported as not found, naming it.
    Config,
    /// The instance reported as not usable by Campaigns.
    Instance,
    /// The instance reported as not onboarded.
    NotOnboarded,
    /// The instance's onboarding job reported as not existing.
    Job,
    /// The instance id itself reported as unresolved, naming it.
    InstanceId,
    /// The instance reported as holding no integration under the identity named.
    Integration,
}

/// Every sentence class this service's instance-scoped 404s are drawn from, so the
/// census can be checked for COMPLETENESS and not only for wording: a class the crate
/// holds and no operation here answers, or two classes that say the same thing, is the
/// drift `every_sentence_class_the_crate_holds_is_stated_by_operations_of_its_own`
/// fails on.
const ALL_REFUSALS: [Refusal; 6] = [
    Refusal::Config,
    Refusal::Instance,
    Refusal::NotOnboarded,
    Refusal::Job,
    Refusal::InstanceId,
    Refusal::Integration,
];

impl Refusal {
    /// The message this sentence states for `instance`, spelled out HERE rather than
    /// taken from the crate, so the assertion pins the wording and not merely the fact
    /// that every handler calls the same helper.
    fn message(self, instance: &str) -> String {
        match self {
            Refusal::Config => format!("ConnectInstanceConfig not found {instance}."),
            Refusal::Instance => {
                "Connect Instance does not exist or is not enabled to use Campaigns.".to_string()
            }
            Refusal::NotOnboarded => "Instance is not onboarded".to_string(),
            Refusal::Job => format!(
                "Instance onboarding record does not exist for aws account id {} and \
                 instance id {instance}",
                ::engine::emulator_account_id()
            ),
            Refusal::InstanceId => format!("ConnectInstanceId not found {instance}."),
            Refusal::Integration => format!(
                "Connect instance {instance} has no lambda integration under the \
                 integrationIdentifier provided"
            ),
        }
    }

    /// Whether an operation of this class refuses at all in the state `setup`
    /// describes: the rule is about what a refusal SAYS, so a row belongs to a case
    /// only where the state that case puts the instance in is one this class reports
    /// on.
    fn refuses(self, setup: Setup) -> bool {
        match self {
            // A job that has STARTED is a job: while it is in progress the two
            // onboarding-job operations are answering about a record they hold, not
            // refusing a resource they do not.
            // An instance this service can serve gives the two onboarding-job
            // operations a finished record to report on, so neither refuses there
            // either.
            Refusal::Job => !matches!(setup, Setup::Onboarding | Setup::Onboarded),
            // The onboarding START is gated on Amazon Connect's registry alone — every
            // other state here has that registry holding the instance, so the call has
            // an instance to onboard and is served. It is also the one row that WRITES,
            // so it is driven only where it is refused before writing anything.
            Refusal::InstanceId => matches!(setup, Setup::Unknown),
            // The integration plane reports a record of ITS OWN as missing only once
            // the instance is served: in every other state the delete refuses on the
            // instance's configuration before it reaches the integration store at all.
            Refusal::Integration => matches!(setup, Setup::Onboarded),
            // Every class about the INSTANCE is served rather than refused once the
            // instance is onboarded here.
            Refusal::Config | Refusal::Instance | Refusal::NotOnboarded => {
                !matches!(setup, Setup::Onboarded)
            }
        }
    }
}

/// One request to drive against one instance, and the class its 404 belongs to.
struct Op {
    name: &'static str,
    method: &'static str,
    path: String,
    body: Value,
    refusal: Refusal,
}

/// Instance ids spanning `InstanceId` (len 1..256, pattern `^[-_.a-zA-Z0-9]+$`, from
/// `smithy_query(query="operation", operation="GetConnectInstanceConfig")`): the
/// shortest id, the uuid form a Connect instance id takes, every punctuation character
/// the pattern admits, and the longest id the length bound allows.
fn instance_ids() -> Vec<(&'static str, String)> {
    vec![
        ("one character (length minimum)", "a".to_string()),
        (
            "uuid form",
            "7c9e6679-7425-40de-944b-e07fc1f90ae7".to_string(),
        ),
        ("every admitted punctuation", "A-z_0.9".to_string()),
        ("256 characters (length maximum)", "r".repeat(256)),
    ]
}

/// Every operation that resolves a `connectInstanceId` against this service's
/// instance-onboarding store and models the 404 this suite is about, with the request
/// bodies the model requires, as
/// `smithy_query(query="operation", operation="GetConnectInstanceConfig,...")` binds
/// them: the configuration read and its removal, the two on the instance's
/// communication limits, the three on its integrations, the campaign create, and the
/// three on its onboarding job — the job's START, its status and its removal.
///
/// `ListCampaigns` resolves a `connectInstanceId` too (its `instanceIdFilter`) and is
/// deliberately NOT a row: it declares no `ResourceNotFoundException` at all
/// (`smithy_query(query="operation", operation="ListCampaigns")`), so its refusal of an
/// instance it cannot list is a 400 `ValidationException` and belongs to
/// `campaign_listing_instance_filter.rs` rather than to this 404 census.
fn instance_scoped_operations(instance: &str) -> Vec<Op> {
    let instance_path = format!("/v2/connect-instance/{instance}");
    vec![
        Op {
            name: "GetConnectInstanceConfig",
            method: "GET",
            path: format!("{instance_path}/config"),
            body: Value::Null,
            refusal: Refusal::Config,
        },
        Op {
            name: "DeleteConnectInstanceConfig",
            method: "DELETE",
            path: format!("{instance_path}/config"),
            body: Value::Null,
            refusal: Refusal::NotOnboarded,
        },
        Op {
            name: "GetInstanceCommunicationLimits",
            method: "GET",
            path: format!("{instance_path}/communication-limits"),
            body: Value::Null,
            refusal: Refusal::Instance,
        },
        Op {
            name: "PutInstanceCommunicationLimits",
            method: "PUT",
            path: format!("{instance_path}/communication-limits"),
            body: json!({"communicationLimitsConfig": {"allChannelSubtypes": {
                "communicationLimitsList": [
                    {"maxCountPerRecipient": 3, "frequency": 1, "unit": "DAY"},
                ],
            }}}),
            refusal: Refusal::Instance,
        },
        Op {
            name: "ListConnectInstanceIntegrations",
            method: "GET",
            path: format!("{instance_path}/integrations"),
            body: Value::Null,
            refusal: Refusal::Instance,
        },
        Op {
            name: "PutConnectInstanceIntegration",
            method: "PUT",
            path: format!("{instance_path}/integrations"),
            body: json!({"integrationConfig": {"lambda": {
                "functionArn": PROBE_FUNCTION_ARN,
            }}}),
            refusal: Refusal::Config,
        },
        Op {
            name: "DeleteConnectInstanceIntegration",
            method: "POST",
            path: format!("{instance_path}/integrations/delete"),
            body: json!({"integrationIdentifier": {"lambda": {
                "functionArn": PROBE_FUNCTION_ARN,
            }}}),
            refusal: Refusal::Config,
        },
        // The same request, censused a SECOND time for the other class its wire states:
        // which of the two it answers is a fact of the state the instance is in, not of
        // the operation, so each row is driven in the states its own class reports on
        // (`Refusal::refuses`).
        Op {
            name: "DeleteConnectInstanceIntegration (integration not held)",
            method: "POST",
            path: format!("{instance_path}/integrations/delete"),
            body: json!({"integrationIdentifier": {"lambda": {
                "functionArn": PROBE_FUNCTION_ARN,
            }}}),
            refusal: Refusal::Integration,
        },
        Op {
            name: "CreateCampaign",
            method: "PUT",
            path: "/v2/campaigns".to_string(),
            body: json!({
                "name": "refusal-probe-campaign",
                "connectInstanceId": instance,
                // `outboundMode` and `defaultOutboundConfig` are both required by the
                // model.
                "channelSubtypeConfig": {"telephony": {
                    "outboundMode": {"agentless": {}},
                    "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"},
                }},
            }),
            refusal: Refusal::Instance,
        },
        Op {
            name: "StartInstanceOnboardingJob",
            method: "PUT",
            path: format!("{instance_path}/onboarding"),
            // `encryptionConfig` is required by the model, and `enabled: false` asks
            // for the service's own key, so the row needs no KMS key of the account's.
            body: json!({"encryptionConfig": {"enabled": false}}),
            refusal: Refusal::InstanceId,
        },
        Op {
            name: "GetInstanceOnboardingJobStatus",
            method: "GET",
            path: format!("{instance_path}/onboarding"),
            body: Value::Null,
            refusal: Refusal::Job,
        },
        Op {
            name: "DeleteInstanceOnboardingJob",
            method: "DELETE",
            path: format!("{instance_path}/onboarding"),
            body: Value::Null,
            refusal: Refusal::Job,
        },
    ]
}

/// Why the instance under a row cannot be served, and how the harness gets it there.
#[derive(Clone, Copy, Debug)]
enum Setup {
    /// Amazon Connect holds no instance under the id, so nothing was ever onboardable.
    Unknown,
    /// The account's Connect registry holds the instance, but Campaigns was never
    /// asked to onboard it.
    Registered,
    /// Onboarding was started and the clock has NOT yet finished the job, so the
    /// instance holds no configuration yet.
    Onboarding,
    /// The instance is onboarded through the OTHER region's endpoint only.
    OnboardedElsewhere,
    /// The instance was onboarded here and its configuration deleted since.
    ConfigDeleted,
    /// The instance is onboarded HERE, so every class about the instance itself is
    /// served and only a record the instance does not hold can be reported missing.
    Onboarded,
}

/// Every state this suite puts an instance into, and the order a class's representative
/// state is chosen from.
const ALL_SETUPS: [Setup; 6] = [
    Setup::Unknown,
    Setup::Registered,
    Setup::Onboarding,
    Setup::OnboardedElsewhere,
    Setup::ConfigDeleted,
    Setup::Onboarded,
];

/// Put `instance` into the state `setup` describes, in a freshly built router.
async fn set_up(setup: Setup, instance: &str) -> Harness {
    let router = router();
    match setup {
        Setup::Unknown => {}
        Setup::Registered => router.register_connect_instance(REGION, instance),
        Setup::Onboarding => {
            router.register_connect_instance(REGION, instance);
            // Started and deliberately NOT waited for: the job is due one
            // ONBOARDING_JOB_DURATION out, so the requests below run while it is still
            // IN_PROGRESS and the instance holds no configuration.
            let (status, body) = call(
                &router,
                REGION,
                "PUT",
                &format!("/v2/connect-instance/{instance}/onboarding"),
                &json!({"encryptionConfig": {"enabled": false}}),
            )
            .await;
            assert_eq!(
                status, 200,
                "setup {setup:?}: expected the job to start, got {status} {body}"
            );
        }
        Setup::OnboardedElsewhere => onboard_instance(&router, OTHER_REGION, instance).await,
        Setup::Onboarded => onboard_instance(&router, REGION, instance).await,
        Setup::ConfigDeleted => {
            onboard_instance(&router, REGION, instance).await;
            let (status, body) = call(
                &router,
                REGION,
                "DELETE",
                &format!("/v2/connect-instance/{instance}/config"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 200,
                "setup {setup:?}: expected the configuration to be deleted, got {status} {body}"
            );
        }
    }
    router
}

#[tokio::test]
async fn every_instance_scoped_refusal_carries_its_resources_one_text() {
    for setup in ALL_SETUPS {
        for (id_case, instance) in instance_ids() {
            let router = set_up(setup, &instance).await;
            // What each class of refusal was observed to say, so the rows can be
            // checked for AGREEMENT as well as for wording.
            let mut said: BTreeMap<Refusal, Vec<(&'static str, String)>> = BTreeMap::new();

            for op in instance_scoped_operations(&instance) {
                // Only the rows whose class reports on the state this case puts the
                // instance in; the rest are served rather than refused here, which
                // `Refusal::refuses` states and the suite's own tests pin.
                if !op.refusal.refuses(setup) {
                    continue;
                }
                let case = format!("{} / {id_case} / {setup:?}", op.name);
                let (status, body) = call(&router, REGION, op.method, &op.path, &op.body).await;
                assert_eq!(
                    status, 404,
                    "case {case:?}: expected HTTP 404 for an instance this region cannot \
                     serve, got {status} {body}"
                );
                assert!(
                    error_code(&body).ends_with("ResourceNotFoundException"),
                    "case {case:?}: expected ResourceNotFoundException, got {:?}",
                    error_code(&body)
                );
                let message = body
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("<no message>")
                    .to_string();
                assert_eq!(
                    message,
                    op.refusal.message(&instance),
                    "case {case:?}: expected the {:?} class text, got {message:?}",
                    op.refusal
                );
                said.entry(op.refusal).or_default().push((op.name, message));
            }

            // The invariant itself: within one class, every operation said the same
            // thing about the same request.
            for (refusal, answers) in said {
                let case = format!("{refusal:?} / {id_case} / {setup:?}");
                let (first_op, first) = &answers[0];
                for (other_op, other) in &answers[1..] {
                    assert_eq!(
                        first, other,
                        "case {case:?}: {first_op} and {other_op} refuse the same request, \
                         so they must say the same thing: got {first:?} and {other:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn every_sentence_class_the_crate_holds_is_stated_by_operations_of_its_own() {
    // The membership rule itself, rather than one class's wording: each sentence class
    // the crate holds is really what some operation's OWN wire states, and no two
    // classes state the same text — so the set of them has as many members as there are
    // classes, and a reader cannot take one class's sentence for another's.
    let instance = "7c9e6679-7425-40de-944b-e07fc1f90ae7";
    let mut observed: BTreeMap<Refusal, (&'static str, String)> = BTreeMap::new();

    for refusal in ALL_REFUSALS {
        let op = instance_scoped_operations(instance)
            .into_iter()
            .find(|op| op.refusal == refusal)
            .unwrap_or_else(|| {
                panic!("case {refusal:?}: no operation of this class is censused at all")
            });
        // The first state this suite sets up that this class reports on: an id Amazon
        // Connect holds no instance under for every class about the instance itself, and
        // the served instance for the class about a record of the integration plane. The
        // rows that would WRITE are refused before writing anything either way.
        let setup = ALL_SETUPS
            .into_iter()
            .find(|setup| refusal.refuses(*setup))
            .unwrap_or_else(|| {
                panic!("case {refusal:?}: no state this suite sets up has this class refuse at all")
            });
        let router = set_up(setup, instance).await;
        let (status, body) = call(&router, REGION, op.method, &op.path, &op.body).await;
        let case = format!("{refusal:?} / {} / {setup:?}", op.name);
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 for a resource this region cannot serve, \
             got {status} {body}"
        );
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("<no message>")
            .to_string();
        assert_eq!(
            message,
            refusal.message(instance),
            "case {case:?}: expected this class's own text, got {message:?}"
        );
        observed.insert(refusal, (op.name, message));
    }

    assert_eq!(
        observed.len(),
        ALL_REFUSALS.len(),
        "expected every declared class to be answered by an operation of its own, got {:?}",
        observed.keys().collect::<Vec<_>>()
    );
    for (refusal, (op_name, message)) in &observed {
        for (other, (other_op, other_message)) in &observed {
            if refusal == other {
                continue;
            }
            assert_ne!(
                message, other_message,
                "case {refusal:?}: {op_name} and {other_op} answer different classes, so \
                 they must not state the same text: both said {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_onboarding_start_refuses_only_an_unregistered_instance() {
    // The counterpart of the row above, so the state it is left out of is a SERVED call
    // and not an assertion quietly skipped: the onboarding start is gated on Amazon
    // Connect's registry alone, so an instance that registry holds is onboarded by it —
    // whether this service holds a job for the instance already or not.
    for setup in [Setup::Registered, Setup::Onboarding] {
        for (id_case, instance) in instance_ids() {
            let case = format!("{id_case} / {setup:?}");
            assert!(
                !Refusal::InstanceId.refuses(setup),
                "case {case:?}: the census claims the start refuses here, so the row \
                 below would have covered it"
            );
            let router = set_up(setup, &instance).await;
            let (status, body) = call(
                &router,
                REGION,
                "PUT",
                &format!("/v2/connect-instance/{instance}/onboarding"),
                &json!({"encryptionConfig": {"enabled": false}}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the onboarding of a registered instance to be \
                 served, got {status} {body}"
            );
        }
    }
}

#[tokio::test]
async fn the_instance_class_text_carries_nothing_from_the_request() {
    // The fixed sentence names no instance, so the SAME bytes come back whichever id
    // was asked about — which is what makes it a constant and not a template.
    let mut answers: Vec<String> = Vec::new();
    // Only the ids long enough that finding one inside the answer means the answer
    // really named it: a one-character id occurs in an English sentence by chance.
    let ids = instance_ids()
        .into_iter()
        .filter(|(_, id)| id.chars().count() > 3);
    for (id_case, instance) in ids {
        let router = set_up(Setup::Registered, &instance).await;
        let (status, body) = call(
            &router,
            REGION,
            "GET",
            &format!("/v2/connect-instance/{instance}/integrations"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {id_case:?}: expected HTTP 404, got {status} {body}"
        );
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("<no message>")
            .to_string();
        assert!(
            !message.contains(instance.as_str()),
            "case {id_case:?}: the fixed text carries nothing from the request, yet it \
             names the instance: {message:?}"
        );
        answers.push(message);
    }
    for (index, message) in answers.iter().enumerate() {
        assert_eq!(
            message, &answers[0],
            "case {index}: every id gets the same fixed text, got {message:?} and {:?}",
            answers[0]
        );
    }
}

#[tokio::test]
async fn the_shared_texts_are_the_ones_the_handlers_compose() {
    // The crate's helpers are what the handlers call, so the wording pinned above is
    // pinned at its single source too.
    for (id_case, instance) in instance_ids() {
        assert_eq!(
            instance_config_not_found_message(&instance),
            Refusal::Config.message(&instance),
            "case {id_case:?}: the configuration text drifted from what the wire carries"
        );
        assert_eq!(
            onboarding_job_not_found_message(&instance),
            Refusal::Job.message(&instance),
            "case {id_case:?}: the onboarding-job text drifted from what the wire carries"
        );
        assert_eq!(
            instance_id_not_found_message(&instance),
            Refusal::InstanceId.message(&instance),
            "case {id_case:?}: the instance-id text drifted from what the wire carries"
        );
        assert_eq!(
            instance_integration_not_found_message(&instance, PROBE_INTEGRATION_KIND),
            Refusal::Integration.message(&instance),
            "case {id_case:?}: the integration text drifted from what the wire carries"
        );
    }
    assert_eq!(
        INSTANCE_NOT_FOUND_MESSAGE,
        Refusal::Instance.message("any-instance"),
        "the instance text drifted from what the wire carries"
    );
    assert_eq!(
        INSTANCE_NOT_ONBOARDED_MESSAGE,
        Refusal::NotOnboarded.message("any-instance"),
        "the not-onboarded text drifted from what the wire carries"
    );
}

#[tokio::test]
async fn an_instance_this_region_can_serve_is_not_refused_at_all() {
    // The positive control: with the instance onboarded HERE, the same reads succeed,
    // so the 404s above are the instance lookup failing and not the operations being
    // broken.
    let instance = "served-instance";
    let router = router();
    onboard_instance(&router, REGION, instance).await;

    for (what, path) in [
        ("GetConnectInstanceConfig", "config"),
        ("GetInstanceCommunicationLimits", "communication-limits"),
        ("ListConnectInstanceIntegrations", "integrations"),
        ("GetInstanceOnboardingJobStatus", "onboarding"),
    ] {
        let (status, body) = call(
            &router,
            REGION,
            "GET",
            &format!("/v2/connect-instance/{instance}/{path}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {what:?}: expected HTTP 200 for an onboarded instance, got {status} {body}"
        );
    }
}
