// SPDX-License-Identifier: CC0-1.0

//! The DISCOVERY a registration runs on the Amazon EC2 instances it named.
//!
//! Registering an SAP application is asynchronous because the service DISCOVERS the
//! application: it runs a Systems Manager document on each Amazon EC2 instance the
//! registration named, and what that run finds is the SAP system the registration ends up
//! managing. So the outcome of a registration is the outcome of that run, and a run that
//! could not be carried out at all is a registration that FAILED
//! ([`crate::state::DISCOVERY_STATUS_REGISTRATION_FAILED`]), not one that found nothing.
//!
//! An instance is EC2's resource, not this service's, so whether a document can be run on
//! one is EC2's to answer: this asks it, over the one client every hop into EC2 goes
//! through ([`super::ec2::client`]), and reports a discovery as carried out only for an
//! instance EC2 itself answers for and reports RUNNING. Every other answer EC2 gives about
//! that instance — a refusal of the id, any other refusal it words, or a reply that reports
//! the instance in another state, in no state, or not at all — is its answer that no
//! document reached the instance, so the discovery could not be carried out. Nothing here
//! invents an instance, and nothing is concluded from the id's form: an id EC2 holds no
//! record of, and one it will not read as an instance id at all, are alike in that no
//! document reached an instance.
//!
//! Nothing is invented when EC2 cannot be ASKED either (no EC2 mounted beside this
//! service, or a hop that reached no service that could answer): that hop is logged at
//! `warn` and carried back AS unanswered ([`DocumentRun::Unanswered`]), because this
//! service observed nothing about the instance — so it neither reports a discovery result
//! it did not get nor words a refusal nobody gave it.

use ::aws_sdk_ec2::error::ProvideErrorMetadata;

use super::{ec2_instance_arn, new_operation_id};

/// The IAM action the discovery of a registration needs on the instances it runs on:
/// running a Systems Manager document on a node is a `SendCommand`.
const DISCOVERY_ACTION: &str = "ssm:SendCommand";

/// The identity AWS Systems Manager for SAP discovers an application as: the service-linked
/// role it assumes in the account, and the session name it assumes it under, as the ARN of
/// the assumed role in a discovery refusal names them.
const DISCOVERY_IDENTITY: &str = "assumed-role/AWSServiceRoleForAWSSSMForSAP/ssm-sap";

/// The ARN namespace of an assumed-role identity, which is what the refusal names the
/// caller by rather than the role resource itself.
const STS_ARN_SERVICE: &str = "sts";

/// How many attempts the inner call that carries the document took: ONE, the call this
/// hop made. It is reported because the refusal a client reads is the inner SDK's own,
/// which states the attempt it failed on; the number is per-run information a client must
/// not depend on.
const DISCOVERY_ATTEMPT_COUNT: u32 = 1;

/// What a reply reports where it reports no state for the instance at all, as the hop is
/// logged — not a state of EC2's own, which is why it could not be one of its values.
const NO_STATE_REPORTED: &str = "<none reported>";

/// What the discovery of a registration could do on the instances it was handed.
///
/// The three answers are kept apart because only ONE of them is an answer about the
/// instance that lets this service report a discovery result: a registration reports a
/// discovery it carried out, or the refusal it ran into, and reports NEITHER for a hop
/// nobody answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentRun {
    /// The discovery can be carried out: every instance named is one the owner of
    /// instances answers for and reports ready to take a document.
    Ran,
    /// The owner of an instance answered, and its answer is that no document could be run
    /// on that instance: the refusal [`document_refusal`] words for the FIRST such
    /// instance, which is what a failed registration explains itself with.
    NotRun(String),
    /// No service able to answer for an instance was reached at all, so this service
    /// observed nothing about it: this hop judges the discovery neither way.
    Unanswered,
}

impl DocumentRun {
    /// The refusal the discovery ran into, and `None` where nothing refused it.
    ///
    /// This is what a failed registration, and a failed refresh, explain themselves with —
    /// so the one reading both handlers make of this answer lives here. A hop nobody
    /// answered words no refusal: this service would be stating, as EC2's answer, something
    /// EC2 never said.
    pub fn refusal(self) -> Option<String> {
        match self {
            Self::NotRun(refusal) => Some(refusal),
            Self::Ran | Self::Unanswered => None,
        }
    }
}

/// What the discovery of a registration on `instance_ids` could do, and the refusal it ran
/// into where the owner of an instance answered that no document could be run on it.
///
/// [`DocumentRun::Ran`] is a discovery that can complete: every instance named is one the
/// owner of instances answers for and reports ready to take a document. Where that owner
/// answered otherwise about one of them the walk answers [`DocumentRun::NotRun`] with the
/// refusal worded for the FIRST such instance — the registration converges to a failed
/// discovery as a whole, so one instance that could not take the document fails the run —
/// and where no service able to answer for an instance was reached at all, the walk answers
/// [`DocumentRun::Unanswered`]: nothing was observed about that instance, so this hop judges
/// the discovery neither way.
///
/// Each instance is asked about ON ITS OWN and EVERY instance named is asked about, so the
/// walk is as long as the list it is handed: the instances one registration named, which
/// the model bounds at one (`InstanceList` is `@length(min: 1, max: 1)`). Asking about all
/// of them is what lets a walk nobody answered for one of its instances be told from a walk
/// the owner refused ([`walk_verdict`]), and asking is a read of EC2's own record, so it
/// changes nothing about an instance a later hop could not take the document to.
pub async fn run_document(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_ids: &[String],
) -> DocumentRun {
    let client = super::ec2::client(ctx, region);
    let mut verdicts = Vec::with_capacity(instance_ids.len());
    for instance_id in instance_ids {
        let answer = client
            .describe_instances()
            .instance_ids(instance_id)
            .send()
            .await;
        let verdict = match &answer {
            Ok(described) => reply_verdict(region, described, instance_id),
            Err(error) => {
                let verdict = refusal_verdict(region, error.code(), instance_id);
                // Visible at default verbosity either way: a registration whose discovery
                // could not reach its instance is exactly what this reports, so neither
                // the refusal nor the unanswered hop is silent.
                ::tracing::warn!(
                    %region,
                    %instance_id,
                    answered = verdict != DocumentRun::Unanswered,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
                    "the Amazon EC2 instance of an SAP registration could not be described"
                );
                verdict
            }
        };
        verdicts.push(verdict);
    }
    walk_verdict(verdicts)
}

/// What the WALK answers, from the verdict each instance of it reached.
///
/// A hop nobody answered leaves the WHOLE walk unanswered, however the other instances were
/// answered for and wherever in the walk it stands: a discovery is carried out on every
/// instance the registration named or on none of them, so a walk holding an instance this
/// service observed nothing about has observed no outcome for the registration either — and
/// reporting the refusal another instance earned would state, as the owner's answer about a
/// discovery that never happened, something it never said
/// ([`DocumentRun::refusal`]).
///
/// Otherwise the owner answered about every instance: the walk is refused where it answered
/// that one of them could take no document, carrying the refusal worded for the FIRST such
/// instance, and is a discovery that can be carried out where every instance was reported
/// ready — as is the empty list the model does not admit (`InstanceList` is
/// `@length(min: 1, max: 1)`), which names no instance no document could be run on.
fn walk_verdict(verdicts: impl IntoIterator<Item = DocumentRun>) -> DocumentRun {
    let mut unanswered = false;
    let mut refusal: Option<String> = None;
    for verdict in verdicts {
        match verdict {
            DocumentRun::Ran => {}
            DocumentRun::NotRun(worded) => {
                if refusal.is_none() {
                    refusal = Some(worded);
                }
            }
            DocumentRun::Unanswered => unanswered = true,
        }
    }
    if unanswered {
        DocumentRun::Unanswered
    } else if let Some(refusal) = refusal {
        DocumentRun::NotRun(refusal)
    } else {
        DocumentRun::Ran
    }
}

/// What EC2's REPLY about `instance_id` says the discovery could do on it.
///
/// A document reaches an instance through the agent running ON it, so only an instance EC2
/// reports as `running` can run one. Every other reply is EC2's answer that no document
/// reached that instance: a reply reporting it in another state, one reporting it in no
/// state, and one reporting nothing about it at all are alike in that — a describe of ONE
/// instance either reports that instance or refuses the id, so a reply that does not report
/// it running is the owner's answer that it is not an instance a document can be carried
/// to, and nothing is left for this service to observe about it later.
fn reply_verdict(
    region: &str,
    described: &::aws_sdk_ec2::operation::describe_instances::DescribeInstancesOutput,
    instance_id: &str,
) -> DocumentRun {
    let state = reported_state(described, instance_id);
    if state == Some(::aws_sdk_ec2::types::InstanceStateName::Running) {
        return DocumentRun::Ran;
    }
    ::tracing::warn!(
        %region,
        %instance_id,
        state = state
            .as_ref()
            .map_or(NO_STATE_REPORTED, ::aws_sdk_ec2::types::InstanceStateName::as_str),
        "the Amazon EC2 instance of an SAP registration is in no state to run the \
         discovery document"
    );
    DocumentRun::NotRun(document_refusal(region, instance_id))
}

/// What a hop that FAILED says the discovery could do on `instance_id`, from the error
/// `code` it failed with.
///
/// A refusal EC2 itself worded carries an error code of its own, whichever class it belongs
/// to — `InvalidInstanceID.NotFound` for a well-formed id it holds nothing for,
/// `InvalidInstanceID.Malformed` for a value it does not read as an instance id at all, and
/// every refusal it answers a hop it will not carry out with — and each of them is EC2
/// answering that no document reached the instance. A failure carrying no code of the
/// service at all is a hop that reached no service that could answer (no EC2 mounted beside
/// this service among them), so nothing was observed about the instance and the discovery
/// is not judged by it; a code that names nothing is no refusal either.
fn refusal_verdict(region: &str, code: Option<&str>, instance_id: &str) -> DocumentRun {
    match code {
        Some(code) if !code.is_empty() => DocumentRun::NotRun(document_refusal(region, instance_id)),
        _ => DocumentRun::Unanswered,
    }
}

/// The `InstanceState$Name` `described` reports for `instance_id`, and `None` when it
/// reports no state for it at all.
///
/// The state is read out of EC2's own reply rather than from anything this service holds,
/// so what a registration concludes about an instance is backed by the service that owns
/// it.
fn reported_state(
    described: &::aws_sdk_ec2::operation::describe_instances::DescribeInstancesOutput,
    instance_id: &str,
) -> Option<::aws_sdk_ec2::types::InstanceStateName> {
    described
        .reservations()
        .iter()
        .flat_map(::aws_sdk_ec2::types::Reservation::instances)
        .filter(|instance| instance.instance_id() == Some(instance_id))
        .find_map(|instance| {
            instance
                .state()
                .and_then(::aws_sdk_ec2::types::InstanceState::name)
                .cloned()
        })
}

/// How a failed registration explains itself: the refusal the inner Systems Manager call
/// that carries the discovery document to `instance_id` answered with, relayed as this
/// service relays it.
///
/// This is what the registration's own operation record reports in `StatusMessage`
/// ([`crate::state::StoredOperation::terminal_status_message`]), and it is the service's
/// own wording for this class of failure verbatim, as the `ssm-sap` registration
/// recordings show it: the identity the service discovers an application as, the action it
/// needs on the instance and the instance's own ARN, around the inner service's error.
/// The account and the Region come from the signing context the call was made in and the
/// instance from the request; the request id is the inner call's own, so it is per-run
/// information a client must not depend on, exactly as the attempt count is.
pub fn document_refusal(region: &str, instance_id: &str) -> String {
    let identity = ::engine::emulator_arn(STS_ARN_SERVICE, "", DISCOVERY_IDENTITY);
    format!(
        "Error executing SSM document - AccessDeniedException User: {identity} is not \
         authorized to perform: {DISCOVERY_ACTION} on resource: {} because no \
         identity-based policy allows the {DISCOVERY_ACTION} action (Service: Ssm, Status \
         Code: 400, Request ID: {}) (SDK Attempt Count: {DISCOVERY_ATTEMPT_COUNT})",
        ec2_instance_arn(region, instance_id),
        new_operation_id(),
    )
}

#[cfg(test)]
mod tests;
