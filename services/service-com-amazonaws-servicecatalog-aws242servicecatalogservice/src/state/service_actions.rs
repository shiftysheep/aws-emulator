// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION of a self-service action on a provisioned product.
//!
//! Which actions can be executed on a provisioned product is decided by the association
//! `AssociateServiceActionWithProvisioningArtifact` stores on a product VERSION
//! ([`super::ProvisioningArtifact::service_action_ids`]): a provisioned product carries the
//! version it was provisioned from, so the actions available on it are the ones associated
//! with that version, and an action associated with none of them is not available on it
//! ([`service_action_not_associated_message`]).
//!
//! What such an execution RUNS is not this service's work — it is the Systems Manager
//! automation the action's definition names ([`super::service_action_automation`]) — so the
//! record of one reports that automation and settles on what that service answered for it.

use std::time::SystemTime;

use crate::ops::types::RecordOutput;

use super::{
    AutomationProgress, ComAmazonawsServicecatalogAws242servicecatalogserviceState as CatalogState,
    Record,
};

/// The `ProvisionedProductStatus` values a provisioned product must be in for a
/// self-service action to be executed on it: the two stable ones.
///
/// The action is performed on the RESOURCES the provisioning stood up, and the model
/// documents the transitive statuses as exactly the ones to wait out — `UNDER_CHANGE`:
/// "operations performed might not have valid results. Wait for an AVAILABLE status before
/// performing operations", `PLAN_IN_PROGRESS`: "resources have not yet been created" — and
/// `ERROR` as a provisioned product whose "stack is not running". So an execution is
/// accepted from the stable statuses and refused from every other
/// ([`service_action_not_executable_message`]).
pub const SERVICE_ACTION_EXECUTABLE_PROVISIONED_PRODUCT_STATUSES: &[&str] = &[
    super::PROVISIONED_PRODUCT_STATUS_AVAILABLE,
    super::PROVISIONED_PRODUCT_STATUS_TAINTED,
];

/// Why an execution of a self-service action whose definition names no Systems Manager
/// document could not run: there is nothing to run, which this service decides from its
/// own record of the action and so words itself, no call having been made.
pub const NO_AUTOMATION_ADDRESSED: &str =
    "The self-service action names no Systems Manager automation document.";

/// The `OutputKey` the record of an execution of a self-service action reports the action
/// it ran under.
///
/// A record's outputs are "information about the product created as the result of a
/// request", and what an execution of a self-service action reports is the action that was
/// executed and the automation it started: RECORDED BEHAVIOUR (corpus
/// `simparity-behavioral-aws-v1`, check
/// `servicecatalog.execute-service-action-not-associated-with-artifact-rejected`).
pub const RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID: &str = "ProvisionedProductActionId";

/// The `Description` the action entry carries: "the description of the output", which for
/// this entry is Service Catalog's own fixed text rather than anything a template declares,
/// so every execution reports the same sentence for it.
pub const RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID_DESCRIPTION: &str =
    "The id of provisioned product action.";

/// The `OutputKey` the same record reports the AUTOMATION that execution started under; see
/// [`RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID`] for where both keys come from.
pub const RECORD_OUTPUT_AUTOMATION_EXECUTION_ID: &str = "AutomationExecutionID";

/// The `Description` the automation entry carries, Service Catalog's own fixed text the same
/// way [`RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID_DESCRIPTION`] is.
pub const RECORD_OUTPUT_AUTOMATION_EXECUTION_ID_DESCRIPTION: &str =
    "The execution id for SSM automation.";

/// What one execution of a self-service action RAN, as the record of it reports it.
#[derive(Debug, Clone)]
pub struct ServiceActionExecution {
    /// The self-service action that was executed.
    pub service_action_id: String,
    /// The Region the automation was started in: the one the provisioned product the
    /// action was executed on lives in, where its own resources are. Stored on the
    /// execution because a record OUTLIVES the provisioned product it describes, so the
    /// automation is read back there however the provisioned product fares.
    pub region: String,
    /// The automation Systems Manager started for it, by the execution id it minted;
    /// `None` until Systems Manager has answered for the automation, and for an execution
    /// it would not run — there being no automation to name.
    pub automation_execution_id: Option<String>,
    /// What that automation PRODUCED, as Systems Manager reported it when the automation
    /// ended ([`super::AutomationOutputs`]): the record of the execution reports those
    /// outputs as its own ([`service_action_record_outputs`]).
    ///
    /// Empty until the automation has ended, and for one that produced nothing. Written
    /// when the execution settles, because the outputs are the ENDED automation's and a
    /// record outlives the automation it reports.
    pub automation_outputs: super::AutomationOutputs,
    /// Whether Systems Manager has answered that the automation ENDED, which is what says
    /// this execution has been settled against the service that ran it
    /// ([`settle_service_action_executions`]).
    ///
    /// `false` for an execution that service has not answered for yet, and for one it would
    /// not run at all — there being no automation to answer for.
    pub automation_ended: bool,
}

impl ServiceActionExecution {
    /// Whether the service that RUNS this execution still has to answer for it: it started
    /// an automation and has not reported that automation ended.
    ///
    /// An execution of a self-service action is complete when the automation it started is,
    /// so this is what keeps the record of one in flight ([`super::Record::in_flight`]) and
    /// what keeps it being settled against Systems Manager however long that automation
    /// takes — the span this service's own clock owes says nothing about when another
    /// service's work ends.
    ///
    /// `false` for an execution no automation was started for: nothing is owed an answer,
    /// so such a record completes on this service's own clock
    /// ([`super::PROVISIONING_COMPLETES_AFTER`]), carrying whatever outcome was written for
    /// it.
    pub fn awaits_its_automation(&self) -> bool {
        self.automation_execution_id.is_some() && !self.automation_ended
    }
}

/// The `RecordOutputs` of `record`, for the record of an EXECUTION of a self-service
/// action: what that execution affected, what it ran, and what the run produced. Empty for
/// every other record, whose outputs are the ones the stack its launch stood up holds.
///
/// `deployed` is the outputs of the DEPLOYMENT the provisioned product the action was
/// executed on is backed by, as CloudFormation reports them ([`super::launch_outputs`]),
/// which carry that deployment's own handle under [`super::STACK_ARN_OUTPUT`]. An execution
/// is performed on those resources, so the record of one reports the RESOURCE it affected
/// first, then the action, then the outputs the automation produced, then the automation
/// itself — the order Service Catalog reports them in, the model fixing neither the keys nor
/// their order (`smithy_query query="shape" shape="RecordOutput"`). An execution produced no
/// product of its own, so the outputs the stack's own template declares are not among them:
/// what this request produced is what the automation produced.
///
/// A provisioned product nothing stood a deployment up for, and one CloudFormation would not
/// answer for, name no resource here: the record then reports what this service ran and
/// nothing of a deployment it could not read.
///
/// Every value of this service's own entries is read from the stored execution, so a record
/// reports the automation Systems Manager really started for it, the outputs that automation
/// really produced, and nothing before Systems Manager has answered.
pub fn service_action_record_outputs(
    record: &Record,
    deployed: Vec<RecordOutput>,
) -> Vec<RecordOutput> {
    let Some(executed) = record.service_action.as_ref() else {
        return Vec::new();
    };
    // The deployment's own handle, which the reading of a deployment's outputs reports
    // under [`super::STACK_ARN_OUTPUT`]: the resource the action was performed on.
    let mut outputs: Vec<RecordOutput> = deployed
        .into_iter()
        .filter(|output| output.output_key.as_deref() == Some(super::STACK_ARN_OUTPUT))
        .collect();
    outputs.push(RecordOutput {
        output_key: Some(RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID.to_string()),
        output_value: Some(executed.service_action_id.clone()),
        description: Some(RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID_DESCRIPTION.to_string()),
    });
    // What the automation produced, under the step-and-output name the runbook defines it
    // by. The values are the automation's own, and a record states each as the LIST it is.
    outputs.extend(
        executed
            .automation_outputs
            .iter()
            .map(|(key, values)| RecordOutput {
                output_key: Some(key.clone()),
                output_value: Some(automation_output_value(values)),
                // The outputs of a runbook's steps carry no description: the runbook
                // defines no text for them, and this service invents none.
                description: None,
            }),
    );
    outputs.extend(
        executed
            .automation_execution_id
            .iter()
            .map(|automation_execution_id| RecordOutput {
                output_key: Some(RECORD_OUTPUT_AUTOMATION_EXECUTION_ID.to_string()),
                output_value: Some(automation_execution_id.clone()),
                description: Some(RECORD_OUTPUT_AUTOMATION_EXECUTION_ID_DESCRIPTION.to_string()),
            }),
    );
    outputs
}

/// One automation output as a record states it: the LIST of values that step produced,
/// each quoted, as one `OutputValue`.
///
/// An automation's output is a list (`AutomationExecution$Outputs` maps each output name to
/// "the list of execution outputs") and a `RecordOutput$OutputValue` is one string, so the
/// list is stated as a list. RECORDED BEHAVIOUR: Service Catalog states it in the bracketed,
/// single-quoted form (corpus `simparity-wire-aws-v1`, fixture
/// `servicecatalog-service-action-execute-on-provisioned-product`); the model fixes no
/// rendering, and the VALUES are the automation's own.
fn automation_output_value(values: &[String]) -> String {
    let stated: Vec<String> = values.iter().map(|value| format!("'{value}'")).collect();
    format!("[{}]", stated.join(", "))
}

/// The sentence an execution of a self-service action on a provisioned product is refused
/// with when that action is associated with none of the provisioned product's versions:
/// the action is not available there, so there is nothing of that name to execute on it.
///
/// AWS names both resources of the pair that does not exist — the action asked for and the
/// provisioned product it was asked for on — and those two ids are the only variable
/// parts.
pub fn service_action_not_associated_message(
    service_action_id: &str,
    provisioned_product_id: &str,
) -> String {
    format!(
        "ServiceAction: {service_action_id} is not associated with ProvisionedProduct \
         {provisioned_product_id}"
    )
}

/// The sentence an execution of a self-service action is refused with when the provisioned
/// product it was asked for is not in a status that allows actions
/// ([`SERVICE_ACTION_EXECUTABLE_PROVISIONED_PRODUCT_STATUSES`]): the operation its last
/// record describes is still in flight, or its resources are not standing.
///
/// One sentence covers the whole class — it names both reasons — and the only variable part
/// is the action the request asked to execute.
pub fn service_action_not_executable_message(service_action_id: &str) -> String {
    format!(
        "Can't execute action {service_action_id} because it's still under change or its \
         status does not allow Actions."
    )
}

/// Materialise what Systems Manager has done with the automation of every execution of a
/// self-service action this store still reports as in flight.
///
/// An execution of a self-service action is complete when the automation it started is, and
/// what that automation came to — when it ended, whether it succeeded and what it produced —
/// is Systems Manager's work: so a reader whose answer depends on such an execution asks
/// Systems Manager how far it has got and WRITES what it answered into the record,
/// materialising an outcome the other service's clock had already made due, which was owed
/// whether or not anybody asked.
///
/// Every execution that service has not answered for is asked about
/// ([`CatalogState::unsettled_service_action_executions`]) — an execution it has already
/// answered for is settled and is not asked about again, and an automation nothing answered
/// for leaves the execution as it stands.
///
/// The store's lock is not held across the calls: the unsettled executions are collected
/// under it, each is asked for on its own, and what they answered is written under it again.
pub async fn settle_service_action_executions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<CatalogState>,
) {
    let in_flight = state.lock().unsettled_service_action_executions();
    for (record_id, region, automation_execution_id) in in_flight {
        let progress =
            super::automation_progress(ctx, &region, &automation_execution_id).await;
        state
            .lock()
            .settle_service_action_execution(&record_id, &progress);
    }
}

impl CatalogState {
    /// Every execution of a self-service action Systems Manager has still to answer for, as
    /// the record it is the execution of, the Region its automation was started in and the
    /// id of that automation ([`settle_service_action_executions`] asks about each).
    ///
    /// What selects one is the EXECUTION's own state — an automation was started and that
    /// service has not reported it ended ([`ServiceActionExecution::awaits_its_automation`])
    /// — and not the status the record reports: the status is derived from the instant the
    /// completion falls due, and the completion of this operation is the automation's to
    /// decide, so a record whose own span has run out is still owed that answer. An
    /// execution no automation was started for has nothing to be asked about.
    pub fn unsettled_service_action_executions(&self) -> Vec<(String, String, String)> {
        self.records
            .values()
            .filter_map(|record| {
                let executed = record.service_action.as_ref()?;
                if !executed.awaits_its_automation() {
                    return None;
                }
                let automation_execution_id = executed.automation_execution_id.clone()?;
                Some((
                    record.id.clone(),
                    executed.region.clone(),
                    automation_execution_id,
                ))
            })
            .collect()
    }
}

impl CatalogState {
    /// Write what Systems Manager answered about the automation the execution `record_id`
    /// describes started ([`settle_service_action_executions`]).
    ///
    /// The automation ended: the execution ended with it, at the instant Systems Manager
    /// gave, carrying that service's own failure if the automation did not succeed and the
    /// outputs it produced — which is the one write that settles the execution, after which
    /// the record reports what that automation produced
    /// ([`service_action_record_outputs`]). The automation is still RUNNING, and nothing
    /// answered for it: nothing is written either way — the execution stays in flight
    /// because the service that runs it has not answered that its automation ended
    /// ([`ServiceActionExecution::awaits_its_automation`]), not because of any instant
    /// written here.
    pub fn settle_service_action_execution(
        &mut self,
        record_id: &str,
        progress: &AutomationProgress,
    ) {
        let Some(record) = self.records.get_mut(record_id) else {
            return;
        };
        match progress {
            AutomationProgress::Ended {
                at,
                failure,
                outputs,
            } => {
                record.completed_at = *at;
                record.failure = failure.clone();
                if let Some(executed) = record.service_action.as_mut() {
                    executed.automation_outputs = outputs.clone();
                    executed.automation_ended = true;
                }
            }
            AutomationProgress::Running => ::tracing::debug!(
                record = %record_id,
                "the automation this execution started is still running"
            ),
            AutomationProgress::Unknown(reason) => ::tracing::debug!(
                record = %record_id,
                %reason,
                "nothing answered for the automation this execution started"
            ),
        }
    }

    /// Record WHICH automation Systems Manager started for the execution `record_id`
    /// describes, by the execution id it minted.
    ///
    /// The automation is asked for after the request has been accepted, so this is where
    /// what Systems Manager answered is written: the record then reports that automation as
    /// one of its outputs ([`service_action_record_outputs`]). Nothing is written for a
    /// record the store no longer holds, nor for one that is not the record of an
    /// execution.
    pub fn record_service_action_automation(
        &mut self,
        record_id: &str,
        automation_execution_id: String,
    ) {
        if let Some(executed) = self
            .records
            .get_mut(record_id)
            .and_then(|record| record.service_action.as_mut())
        {
            executed.automation_execution_id = Some(automation_execution_id);
        }
    }

    /// Whether `service_action_id` is associated with the product version
    /// `provisioning_artifact_id` of `product_id`.
    ///
    /// The one reading of that triple — the association is stored on the version
    /// ([`super::ProvisioningArtifact::service_action_ids`]) — so the execution of an
    /// action and every report of a version's associations agree about it. `false` when
    /// this account holds no such product, or no such version of it.
    pub fn service_action_associated(
        &self,
        product_id: &str,
        provisioning_artifact_id: &str,
        service_action_id: &str,
    ) -> bool {
        self.products
            .get(product_id)
            .and_then(|product| {
                product
                    .provisioning_artifacts
                    .get(provisioning_artifact_id)
            })
            .is_some_and(|artifact| artifact.service_action_ids.contains(service_action_id))
    }

    /// What an execute request carrying `token` and the parameters `fingerprint` renders is:
    /// the record of the execution that token already started when this is the same request
    /// again — if that record's provisioned product still resolves at `now` — the mismatch
    /// when the parameters differ, and a fresh execution otherwise
    /// ([`super::TokenedCreate`]).
    ///
    /// `ExecuteToken` is `@idempotencyToken` and required: "an idempotency token that
    /// uniquely identifies the execute request", so a repeat of that request is the SAME
    /// execution and answers its record rather than running the action a second time. An
    /// unseen token, or one whose provisioned product has been terminated, is a fresh
    /// execution — the latter is no longer a replay, exactly as a provisioning token whose
    /// provisioned product is gone is not ([`CatalogState::replayed_provision_record`]).
    pub fn replayed_service_action_execution(
        &self,
        token: &str,
        fingerprint: &str,
        now: SystemTime,
    ) -> super::TokenedCreate<&Record> {
        super::idempotency::tokened_create(
            &self.service_action_execution_idempotency,
            token,
            fingerprint,
            |id| {
                let record = self.records.get(id)?;
                self.provisioned_product(&record.provisioned_product_id, now)
                    .map(|_| record)
            },
        )
    }

    /// Remember an `ExecuteToken`, and the parameters it was spent on, so a repeat replays
    /// `record_id`, bounded exactly as the other token maps of this store are: every entry
    /// whose record the store no longer holds, or whose record names a provisioned product
    /// it no longer holds, is dropped first, so the map holds at most one entry per stored
    /// record.
    pub fn remember_service_action_execution_token(
        &mut self,
        token: String,
        record_id: String,
        fingerprint: String,
    ) {
        let records = &self.records;
        let provisioned = &self.provisioned_products;
        self.service_action_execution_idempotency.retain(|_, spent| {
            records
                .get(&spent.id)
                .is_some_and(|record| provisioned.contains_key(&record.provisioned_product_id))
        });
        self.service_action_execution_idempotency.insert(
            token,
            super::TokenedRequest {
                id: record_id,
                fingerprint,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::Duration;

    use super::super::{
        AutomationOutputs, LaunchFailure, RECORD_STATUS_CREATED, RECORD_STATUS_FAILED,
        RECORD_STATUS_SUCCEEDED, RECORD_TYPE_EXECUTE_PROVISIONED_PRODUCT_ACTION,
    };

    /// The instant every case below starts from.
    fn created_time() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// The record of one execution of a self-service action, as
    /// `ExecuteProvisionedProductServiceAction` mints it: in flight for this service's own span
    /// ([`super::super::PROVISIONING_COMPLETES_AFTER`]), carrying the execution `executed`.
    fn execution_record(executed: ServiceActionExecution) -> Record {
        Record {
            id: "rec-000000000000f".to_string(),
            record_type: RECORD_TYPE_EXECUTE_PROVISIONED_PRODUCT_ACTION.to_string(),
            provisioned_product_id: "pp-000000000000f".to_string(),
            provisioned_product_name: "a-provisioned-product".to_string(),
            provisioned_product_type: super::super::PROVISIONED_PRODUCT_TYPE_CFN_STACK.to_string(),
            product_id: "prod-000000000000f".to_string(),
            provisioning_artifact_id: "pa-000000000000f".to_string(),
            path_id: "lp-000000000000f".to_string(),
            region: "us-east-1".to_string(),
            deployment: None,
            created_time: created_time(),
            completed_at: created_time() + super::super::PROVISIONING_COMPLETES_AFTER,
            tags: std::collections::BTreeMap::new(),
            launch_graph: None,
            failure: None,
            service_action: Some(executed),
        }
    }

    /// One execution of a self-service action: the automation Systems Manager answered with,
    /// and whether it has answered that it ended.
    fn executed(automation_execution_id: Option<&str>, ended: bool) -> ServiceActionExecution {
        ServiceActionExecution {
            service_action_id: "act-000000000000f".to_string(),
            region: "us-east-1".to_string(),
            automation_execution_id: automation_execution_id.map(str::to_string),
            automation_outputs: AutomationOutputs::new(),
            automation_ended: ended,
        }
    }

    /// The instants a record is read at, either side of the one this service's own span makes
    /// its completion fall due at.
    fn instants() -> Vec<(&'static str, SystemTime)> {
        vec![
            ("the instant the execution was recorded", created_time()),
            (
                "halfway through this service's own span",
                created_time() + super::super::PROVISIONING_COMPLETES_AFTER / 2,
            ),
            (
                "the instant that span makes the completion fall due",
                created_time() + super::super::PROVISIONING_COMPLETES_AFTER,
            ),
            (
                "long after that span ran out",
                created_time() + super::super::PROVISIONING_COMPLETES_AFTER * 1_000,
            ),
        ]
    }

    /// RULE: an execution of a self-service action is complete when the automation it started
    /// is, so its record is in flight — and is still asked about — until Systems Manager has
    /// answered that the automation ENDED, whatever span this service's own clock owed.
    ///
    /// The rows span what Systems Manager has answered for the execution: no automation at all
    /// (nothing is owed an answer), one it started and has not answered for, and one it has
    /// answered ended. Each is read at every instant either side of the one this service's own
    /// span makes the completion fall due at.
    #[test]
    fn an_execution_is_in_flight_until_the_automation_it_started_has_ended() {
        // (case, the execution, whether the record is still owed an answer)
        let rows = vec![
            (
                "an automation Systems Manager has not answered for",
                executed(Some("07e4ff44-0000-4000-8000-00000000000f"), false),
                true,
            ),
            (
                "an automation it has answered ENDED",
                executed(Some("07e4ff44-0000-4000-8000-00000000000f"), true),
                false,
            ),
            (
                "an execution no automation was started for",
                executed(None, false),
                false,
            ),
        ];

        for (case, execution, owed) in rows {
            let record = execution_record(execution);
            let mut state = CatalogState::default();
            state.records.insert(record.id.clone(), record.clone());
            let unsettled = state.unsettled_service_action_executions();
            assert_eq!(
                unsettled.len(),
                usize::from(owed),
                "case {case:?}: expected the execution to be asked about {} time(s), got \
                 {unsettled:?}",
                usize::from(owed)
            );
            for (when, now) in instants() {
                let in_flight = record.in_flight(now);
                let expected = owed || now < record.completed_at;
                assert_eq!(
                    in_flight,
                    expected,
                    "case {case:?}/{when:?}: expected in flight {expected}, got {in_flight} with \
                     status {:?}",
                    record.status(now)
                );
            }
        }
    }

    /// One row of the outputs table: what the automation reported, and what the record must
    /// report for it.
    struct OutputsRow {
        case: &'static str,
        /// The outputs the automation reported, each under the runbook's own
        /// `<step>.<output>` key.
        produced: Vec<(&'static str, Vec<&'static str>)>,
        /// The `(OutputKey, OutputValue)` pairs the record must report for them, between the
        /// action it ran and the automation it started.
        reported: Vec<(&'static str, &'static str)>,
    }

    /// RULE: a record that has settled on an ENDED automation reports one `RecordOutput` per
    /// output that automation produced, under the runbook's own `<step>.<output>` key and with
    /// the values of that run, beside the action it ran and the automation it started.
    ///
    /// The rows span what the automation produced: nothing at all, one output of one value,
    /// one holding several values, and several outputs at once — each settled LONG AFTER this
    /// service's own span made the record's completion fall due, which is the instant a client
    /// polling a terminal record reads it at.
    #[test]
    fn a_settled_execution_reports_every_output_its_automation_produced() {
        let settled_at = created_time() + super::super::PROVISIONING_COMPLETES_AFTER * 1_000;
        let rows = vec![
            OutputsRow {
                case: "an automation that produced nothing",
                produced: vec![],
                reported: vec![],
            },
            OutputsRow {
                case: "one output of one value",
                produced: vec![("readBack.Stored", vec!["held"])],
                reported: vec![("readBack.Stored", "['held']")],
            },
            OutputsRow {
                case: "one output holding several values",
                produced: vec![("lookUp.Found", vec!["first", "second"])],
                reported: vec![("lookUp.Found", "['first', 'second']")],
            },
            OutputsRow {
                case: "several outputs of several steps",
                produced: vec![
                    ("readBack.Stored", vec!["held"]),
                    ("write.Version", vec!["2"]),
                ],
                reported: vec![("readBack.Stored", "['held']"), ("write.Version", "['2']")],
            },
        ];

        for row in rows {
            let OutputsRow {
                case,
                produced,
                reported,
            } = row;
            let mut state = CatalogState::default();
            let record = execution_record(executed(
                Some("07e4ff44-0000-4000-8000-00000000000f"),
                false,
            ));
            let record_id = record.id.clone();
            state.records.insert(record_id.clone(), record);
            let outputs: AutomationOutputs = produced
                .iter()
                .map(|(key, values)| {
                    (
                        (*key).to_string(),
                        values.iter().map(|value| (*value).to_string()).collect(),
                    )
                })
                .collect();
            state.settle_service_action_execution(
                &record_id,
                &AutomationProgress::Ended {
                    at: settled_at,
                    failure: None,
                    outputs,
                },
            );
            let settled = state
                .records
                .get(&record_id)
                .unwrap_or_else(|| panic!("case {case:?}: the record is held"));
            assert_eq!(
                settled.status(settled_at),
                RECORD_STATUS_SUCCEEDED,
                "case {case:?}: an execution whose automation ended successfully completes, got \
                 {settled:?}"
            );
            // The entries Service Catalog reports for a resource-less execution, in its own
            // order: the action it ran, then the automation's own outputs, then the automation.
            let mut expected: Vec<(String, Option<String>)> = vec![(
                RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID.to_string(),
                Some("act-000000000000f".to_string()),
            )];
            for (key, value) in &reported {
                expected.push(((*key).to_string(), Some((*value).to_string())));
            }
            expected.push((
                RECORD_OUTPUT_AUTOMATION_EXECUTION_ID.to_string(),
                Some("07e4ff44-0000-4000-8000-00000000000f".to_string()),
            ));
            let answered: Vec<(String, Option<String>)> =
                service_action_record_outputs(settled, Vec::new())
                    .into_iter()
                    .map(|output| (output.output_key.unwrap_or_default(), output.output_value))
                    .collect();
            assert_eq!(
                answered, expected,
                "case {case:?}: expected the record to report every output the automation \
                 produced, got {answered:?}"
            );
        }
    }

    /// RULE: the record of an execution carries the OUTCOME Systems Manager answered for the
    /// automation — a failure it reported fails the record whenever that answer arrives, and
    /// an automation still running leaves the record in flight with nothing written.
    #[test]
    fn a_record_settles_on_the_outcome_systems_manager_answered() {
        let settled_at = created_time() + super::super::PROVISIONING_COMPLETES_AFTER * 1_000;
        // (case, what Systems Manager answered, the status the record then reports)
        let rows = vec![
            (
                "an automation that ended as a failure",
                AutomationProgress::Ended {
                    at: settled_at,
                    failure: Some(LaunchFailure {
                        code: Some("Failed".to_string()),
                        description: "the runbook's step did not succeed".to_string(),
                    }),
                    outputs: AutomationOutputs::new(),
                },
                RECORD_STATUS_FAILED,
            ),
            (
                "an automation that is still running",
                AutomationProgress::Running,
                RECORD_STATUS_CREATED,
            ),
            (
                "an automation nothing answered for",
                AutomationProgress::Unknown("nothing answered".to_string()),
                RECORD_STATUS_CREATED,
            ),
        ];

        for (case, progress, status) in rows {
            let mut state = CatalogState::default();
            let record = execution_record(executed(
                Some("07e4ff44-0000-4000-8000-00000000000f"),
                false,
            ));
            let record_id = record.id.clone();
            state.records.insert(record_id.clone(), record);
            state.settle_service_action_execution(&record_id, &progress);
            let settled = state
                .records
                .get(&record_id)
                .unwrap_or_else(|| panic!("case {case:?}: the record is held"));
            assert_eq!(
                settled.status(settled_at),
                status,
                "case {case:?}: expected the record to report {status}, got {settled:?}"
            );
            // An execution the service that runs it has not answered for is still asked about,
            // whatever span has passed; one it answered ENDED is settled and is not.
            let expected = usize::from(status == RECORD_STATUS_CREATED);
            let unsettled = state.unsettled_service_action_executions().len();
            assert_eq!(
                unsettled, expected,
                "case {case:?}: expected the execution to be asked about {expected} time(s), got \
                 {unsettled}"
            );
        }
    }
}
