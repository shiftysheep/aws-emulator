// SPDX-License-Identifier: CC0-1.0

//! The Run Command command a State Manager association's run IS, for an association that
//! applies a COMMAND document: the command State Manager sent the nodes one run reached, and
//! the per-node invocation each of them holds of it.
//!
//! # What applies the document, and what this adds
//!
//! An association's run holds the nodes it has applied its document on
//! ([`super::associations::AssociationRunRecord`]), and a node that comes to match the
//! association's targets after that run was dispatched is folded into it by the settle that
//! owes that application ([`ComAmazonawsSsmAmazonssmState::settle_due_association_targets`]).
//! So nothing here decides WHICH nodes a run reached.
//!
//! What this adds is the DELIVERY the run performs. State Manager applies a command document
//! by running it on each node through Run Command, so the application is a command of that
//! tool: "an invocation is a copy of a command sent to a specific managed node"
//! (`CommandInvocation`), and a client reads what the association did on a node by reading
//! that invocation — `ListCommandInvocations` and `GetCommandInvocation` report it, and it
//! reaches a terminal `CommandInvocationStatus` like any other. Without it the association
//! reports a run on a node that Run Command — the tool that owns invocations — holds nothing
//! for, so a client waiting for the application to finish on the node waits for a record
//! nothing ever writes.
//!
//! A document whose steps this service performs in its OWN store rather than in the node's
//! guest is not dispatched here: the patch-baseline document's run is the patching operation
//! and the compliance it reports ([`super::association_patch_runs`]), which declares no script
//! for a guest to perform, and an association of a runbook is an automation rather than a
//! command. What is dispatched is exactly what an agent would be sent — the step of the
//! document the node's platform runs, with the association's own parameters resolved into it
//! ([`super::guest_execution::shell_step`]).
//!
//! # Why a read may make the write
//!
//! The command is sent when the run is DISPATCHED, whether or not anybody calls: the run's
//! instant is stored with it, so what is written here is what was already owed at that instant
//! — the command dated by the dispatch and the invocation's own move off `Pending` owed at the
//! instant the run was owed to have finished at
//! ([`super::associations::AssociationRunRecord::finished_at`]). A read therefore materialises
//! it exactly as the other clock-owed moves of this store are materialised
//! ([`ComAmazonawsSsmAmazonssmState::materialize_due`]).
//!
//! The script itself is delivered to the guest by the one delivery path Run Command has
//! ([`super::command_deliveries`]): the invocation is left with the script its agent has not
//! picked up yet, exactly as a send to a node whose guest is not up leaves one, so a run
//! performed for an association and one performed for a send cannot be recorded differently.
//!
//! It is written once per run and node: a run carries the command it was sent as
//! ([`super::associations::AssociationRunRecord::command_id`]) and that command carries one
//! invocation per node, so a second pass adds only the nodes that have joined the run since.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{AlarmConfiguration, Target};

use super::commands::{
    AwaitedDelivery, CommandInvocationRecord, CommandRecord, InvocationOutcome,
    COMMAND_STATUS_PENDING, DEFAULT_MAX_CONCURRENCY, DEFAULT_MAX_ERRORS, DEFAULT_TIMEOUT_SECONDS,
    MAX_GUEST_DELIVERIES_PER_SEND, NO_RESPONSE_CODE,
};
use super::guest_execution::ShellStep;
use super::ComAmazonawsSsmAmazonssmState;

/// The document type whose run is a Run Command command (the modelled `DocumentType` value,
/// `crate::ops::types::DOCUMENT_TYPE_VALUES`): "Command" documents are the ones Run Command
/// runs on a managed node, which is how State Manager applies one to the nodes an
/// association's targets select.
const COMMAND_DOCUMENT_TYPE: &str = "Command";

/// What one association run still owes the nodes it reached: the command it was sent as, and
/// the invocation each of those nodes has yet to be given. Read while the store's guard was
/// held, written by the pass below.
#[derive(Debug)]
struct OwedCommand {
    /// The association's own store key, so the run the command id is recorded on is found
    /// again for the write.
    key: (String, String),
    /// The Region the association — and so the command — belongs to.
    region: String,
    /// The command this run was already sent as, or `None` for a run nothing has been sent
    /// for yet.
    command_id: Option<String>,
    /// The document the association applies, by the name it is held under.
    document_name: String,
    /// The version selector the run applied, which is the version the command runs.
    document_version: String,
    /// The names of that version's steps, which is what `PluginName` names one of.
    step_names: Vec<String>,
    /// The parameter values the association's version in force supplies.
    parameters: BTreeMap<String, Vec<String>>,
    /// The node the association was created FOR, where one was named through the deprecated
    /// `InstanceId` member: the nodes such a command was "requested against".
    instance_ids: Vec<String>,
    /// The criteria the association selects its nodes by.
    targets: Vec<Target>,
    max_concurrency: String,
    max_errors: String,
    alarm_configuration: Option<AlarmConfiguration>,
    output_s3_bucket_name: Option<String>,
    output_s3_key_prefix: Option<String>,
    /// When State Manager dispatched the run, which is when the command was requested.
    requested_at: SystemTime,
    /// When the invocation's move off `Pending` falls due: the instant the run was owed to
    /// have finished at.
    due_at: SystemTime,
    /// One entry per node of the run that holds no invocation of this command yet: the node,
    /// the host name it reports, and the script its agent is to run.
    nodes: Vec<(String, Option<String>, ShellStep)>,
}

impl ComAmazonawsSsmAmazonssmState {
    /// Send, as the Run Command command it is, every application an association's current run
    /// already owes the nodes it reached at `now`.
    ///
    /// The write is one the CLOCK made due — the run was dispatched at an instant this store
    /// holds — so two callers read the same command and the same invocations whether or not
    /// either of them called. Bounded by the nodes one pass delivers to
    /// ([`MAX_GUEST_DELIVERIES_PER_SEND`]), the ceiling a send's own deliveries share; a node
    /// past it is given its invocation by the next pass.
    pub fn dispatch_due_association_commands(&mut self, now: SystemTime) {
        for owed in owed_association_commands(self, now) {
            self.send_one_association_command(owed);
        }
    }

    /// Record ONE such command and the invocations it owes: the command where the run has not
    /// been sent as one yet, and one invocation per node of the run that holds none.
    fn send_one_association_command(&mut self, owed: OwedCommand) {
        let command_id = match owed.command_id.clone() {
            Some(held) => held,
            None => {
                let minted = self.mint_command_id();
                self.insert_command(command_of(&owed, minted.clone()));
                // The run carries the command it was sent as, which is what keeps a second
                // pass from sending it again.
                if let Some(run) = self
                    .associations
                    .get_mut(&owed.key)
                    .and_then(|record| record.last_run_mut())
                {
                    run.command_id = Some(minted.clone());
                }
                minted
            }
        };
        let Some(command) = self.command_mut(&owed.region, &command_id) else {
            return;
        };
        for (instance_id, instance_name, step) in owed.nodes {
            let mut invocation =
                CommandInvocationRecord::pending(instance_id.clone(), instance_name);
            // The agent in the node's guest has not picked the script up yet, which is the
            // `Pending` every invocation starts in; the delivery itself is performed by the
            // one path Run Command delivers a script in
            // ([`super::command_deliveries::settle_due_deliveries`]).
            invocation.awaits_delivery(AwaitedDelivery {
                plugin_name: step.name,
                output_path: step.output_path,
                commands: step.commands,
                due_at: owed.due_at,
                // The agent took this script when State Manager dispatched the run: the
                // application happened then, however long afterwards this process performs the
                // script itself.
                ran_at: Some(owed.requested_at),
            });
            // ... and the placeholder a node nothing has reached carries beside it, so an
            // invocation whose guest never comes up stops waiting at the command's own
            // delivery timeout rather than staying `Pending` for ever — exactly what a send
            // leaves for such a node (`crate::ops::send_command`).
            invocation.delivered(undelivered(command.expires_after()));
            command.invocations.insert(instance_id, invocation);
        }
    }
}

/// The command record one owed dispatch describes, under the id State Manager minted for it.
fn command_of(owed: &OwedCommand, command_id: String) -> CommandRecord {
    CommandRecord {
        command_id,
        region: owed.region.clone(),
        document_name: owed.document_name.clone(),
        document_version: owed.document_version.clone(),
        step_names: owed.step_names.clone(),
        // State Manager states no comment for the application it runs.
        comment: None,
        parameters: owed.parameters.clone(),
        instance_ids: owed.instance_ids.clone(),
        targets: owed.targets.clone(),
        // Where the application's output is stored: the bucket the association's own
        // `OutputLocation` names, which is where State Manager puts what the document's run
        // wrote ("an S3 bucket where you want to store the results of this request",
        // `InstanceAssociationOutputLocation`).
        output_s3_bucket_name: owed.output_s3_bucket_name.clone(),
        output_s3_key_prefix: owed.output_s3_key_prefix.clone(),
        max_concurrency: owed.max_concurrency.clone(),
        max_errors: owed.max_errors.clone(),
        timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
        // Nothing of the association names a role for the command's notifications, and it
        // asks for none.
        service_role: None,
        notification_config: None,
        cloud_watch_output_config: None,
        alarm_configuration: owed.alarm_configuration.clone(),
        requested_at: owed.requested_at,
        status: COMMAND_STATUS_PENDING.to_string(),
        status_details: COMMAND_STATUS_PENDING.to_string(),
        invocations: BTreeMap::new(),
        // Nobody has cancelled a command that is only now being sent.
        cancel_settles_at: None,
        // The first status-change event this command publishes is the first status it moves
        // to (`super::command_events`).
        published_status: COMMAND_STATUS_PENDING.to_string(),
        // Nothing has settled yet, so the command owes no metric datapoint yet
        // (`super::command_metrics`).
        counted_in_command_metrics: false,
    }
}

/// The outcome an invocation nothing has reached carries: no step ran, so there is no step to
/// name and no exit code to report, and the invocation waits out the command's own delivery
/// timeout `undelivered_at`.
fn undelivered(undelivered_at: SystemTime) -> InvocationOutcome {
    InvocationOutcome {
        plugin_name: String::new(),
        output_path: String::new(),
        output: Vec::new(),
        errors: Vec::new(),
        output_ends_with_newline: false,
        errors_end_with_newline: false,
        response_code: NO_RESPONSE_CODE,
        due_at: undelivered_at,
        // No agent took the command, so there is no instant it was taken at.
        taken_at: undelivered_at,
        delivered: false,
        // The command WAS on its way to this node; nothing of it was withheld.
        withheld: false,
        // No run was started, so none is still going.
        running_until: None,
    }
}

/// Every command an association's run still owes at `now`, over every Region this store
/// holds: one entry per run that has reached a node whose invocation is not there yet.
///
/// A READ of the store, so the pass that writes takes the guard again rather than holding one
/// while it writes. Nothing is owed for a run that reached no node — State Manager evaluated
/// the targets and had nothing to send the document to — nor for one whose nodes all hold
/// their invocation already, which is what makes a later pass cost no document read at all.
fn owed_association_commands(
    store: &ComAmazonawsSsmAmazonssmState,
    now: SystemTime,
) -> Vec<OwedCommand> {
    let mut owed: Vec<OwedCommand> = Vec::new();
    let mut budget = MAX_GUEST_DELIVERIES_PER_SEND;
    for (key, record) in &store.associations {
        if budget == 0 {
            break;
        }
        let region = record.region.as_str();
        let Some(run) = record.last_run() else {
            continue;
        };
        if run.nodes.is_empty() || now < run.started_at {
            continue;
        }
        // A run a CLOSED Change Calendar gated was not performed at all
        // ([`super::associations::AssociationRunRecord::gated_by_calendar`]), so nothing is
        // sent for it: the document was applied on none of the nodes it would have reached.
        if run.gated_by_calendar {
            continue;
        }
        let held = run
            .command_id
            .as_deref()
            .map(|command_id| store.command(region, command_id));
        // A run whose command is no longer part of the history Run Command keeps
        // (`super::commands::COMMAND_HISTORY_RETENTION`) has nothing left to add invocations
        // to: the application happened and its record has been dropped.
        if matches!(held, Some(None)) {
            continue;
        }
        let command = held.flatten();
        let missing: Vec<&String> = run
            .nodes
            .iter()
            .filter(|instance_id| {
                command.is_none_or(|held| !held.invocations.contains_key(*instance_id))
            })
            .take(budget)
            .collect();
        if missing.is_empty() {
            continue;
        }
        // The version that run APPLIED, whose parameters and targets are the ones it ran
        // with; an association keeps a bounded number of versions, so one a long-past run
        // applied may be gone, and what is left to read then is the version in force.
        let Some(version) = record
            .version_numbered(run.association_version)
            .or_else(|| record.latest())
        else {
            continue;
        };
        // The document the association applies: one this endpoint no longer holds is one
        // nothing applies, and one that is not a COMMAND document is not something Run
        // Command runs at all.
        let Some(document) = store.resolve_document(region, &record.name) else {
            continue;
        };
        if document.document_type != COMMAND_DOCUMENT_TYPE {
            continue;
        }
        let selector = version.pinned_document_version();
        let Some(content) = document.select(&selector) else {
            continue;
        };
        let mut nodes: Vec<(String, Option<String>, ShellStep)> = Vec::new();
        for instance_id in missing {
            let Some(node) = store.managed_node(region, instance_id) else {
                continue;
            };
            let Some(platform) = node.properties.platform_type.as_deref() else {
                continue;
            };
            // The step of THIS document that the node's platform runs, with the
            // association's parameters resolved into it. A document that declares no such
            // step — the patch-baseline document, whose operation this service performs in
            // its own store — is one nothing is delivered to a guest for.
            let Some(step) = super::guest_execution::shell_step(
                &content.content,
                platform,
                &version.parameters,
                &content.parsed.parameters,
            ) else {
                continue;
            };
            let instance_name = node
                .properties
                .computer_name
                .clone()
                .or_else(|| node.properties.name.clone());
            nodes.push((instance_id.clone(), instance_name, step));
        }
        if nodes.is_empty() {
            continue;
        }
        budget = budget.saturating_sub(nodes.len());
        owed.push(OwedCommand {
            key: key.clone(),
            region: region.to_string(),
            command_id: run.command_id.clone(),
            document_name: record.name.clone(),
            document_version: selector.to_string(),
            step_names: content.parsed.step_names.clone(),
            parameters: version.parameters.clone(),
            instance_ids: record.instance_id.iter().cloned().collect(),
            targets: version.targets.clone(),
            max_concurrency: version
                .max_concurrency
                .clone()
                .unwrap_or_else(|| DEFAULT_MAX_CONCURRENCY.to_string()),
            max_errors: version
                .max_errors
                .clone()
                .unwrap_or_else(|| DEFAULT_MAX_ERRORS.to_string()),
            alarm_configuration: version.alarm_configuration.clone(),
            output_s3_bucket_name: version
                .output_location
                .as_ref()
                .and_then(|location| location.s3_location.as_ref())
                .and_then(|s3| s3.output_s3_bucket_name.clone()),
            output_s3_key_prefix: version
                .output_location
                .as_ref()
                .and_then(|location| location.s3_location.as_ref())
                .and_then(|s3| s3.output_s3_key_prefix.clone()),
            requested_at: run.started_at,
            due_at: run.finished_at(),
            nodes,
        });
    }
    owed
}
