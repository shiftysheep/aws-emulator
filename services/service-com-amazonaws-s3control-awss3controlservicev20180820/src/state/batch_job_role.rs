// SPDX-License-Identifier: CC0-1.0

//! Whether S3 Batch Operations can ASSUME the role a submitted job runs as.
//!
//! A job's tasks do not run as whoever created the job: Batch Operations carries
//! them out ACTING AS the job's own role — "the Identity and Access Management
//! (IAM) role that Batch Operations uses to run this job's operation on every
//! object in the manifest" (`JobDescriptor$RoleArn`) — so a role the service
//! cannot assume is a job with nothing to run under, which settles failed with
//! that reason instead of mutating a single object of its list.
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **who** — the job's own stored `RoleArn`, read off the record the run is
//!    about to carry out, so a job is judged by the role it carries;
//! 2. **what the role trusts** — the `AssumeRolePolicyDocument` the IAM store
//!    holds for it, read out of IAM's OWN state in the SAME shared engine, so
//!    this service sees exactly what `CreateRole` and `UpdateAssumeRolePolicy`
//!    wrote rather than a second copy of it;
//! 3. **the decision** — [`::service_common::iam_trust_policy`], the tree's ONE
//!    reading of a trust document, so this service and every other one handed the
//!    same document answer alike.
//!
//! A role the account's IAM holds NO record of cannot be assumed either: there
//! is no identity to act as and no document that admits anybody to one, which is
//! the commonest way a job's role turns out to be unassumable. That reading is
//! confined to the account whose records this IAM store IS ([`own_account_role`]):
//! a role ARN naming ANOTHER account is outside its authority, so its absence
//! here shows nothing about the role.
//!
//! Nothing else is refused on evidence this emulator does not have. Each of
//! these shows nothing about the role and lets the job run: an engine carrying
//! no IAM store, a role of another account, a role carrying no trust document at
//! all, and a document that cannot be read as a policy. What a stored document
//! DOES state is decided in IAM's own order — an explicit `Deny` wins, a grant
//! admits, a document that says nothing about this principal withholds the
//! assume — because the trust document is the authority on who may assume the
//! role.

/// The IAM store a job's `RoleArn` is resolved against.
///
/// It is the IAM service's OWN state struct, reached through the SAME shared
/// engine this service's store lives in, so a job reads the very records IAM's
/// handlers wrote.
pub type IamState =
    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State;

/// The service principal a job's role has to trust for S3 Batch Operations to
/// run that job's tasks under it, as a trust document names a principal.
pub const BATCH_OPERATIONS_PRINCIPAL: &str = "batchoperations.s3.amazonaws.com";

/// Why S3 Batch Operations cannot assume the role `role_arn` AT ALL, or `None`
/// when nothing of the kind can be shown (see the module docs for the cases that
/// show nothing).
///
/// The sentence states that the assume did not happen, names the role — the one
/// variable part — and states what that role's trust policy has to allow; it is
/// what the failed job reports in `JobDescriptor$FailureReasons`.
pub fn assume_refusal(role_arn: &str, iam: &IamState) -> Option<String> {
    let Some(role) = iam.roles.values().find(|role| role.arn == role_arn) else {
        // No role of this account exists under that ARN: there is no identity
        // to act as, and no trust document that could admit this service to
        // one, so the assume cannot succeed however the job is resubmitted.
        return own_account_role(role_arn).then(|| assume_failure_reason(role_arn));
    };
    let trust = role.assume_role_policy_document.as_deref()?;
    match ::service_common::iam_trust_policy::admits_service_principal(
        trust,
        BATCH_OPERATIONS_PRINCIPAL,
    ) {
        Some(false) => Some(assume_failure_reason(role_arn)),
        _ => None,
    }
}

/// Whether `role_arn` names a role of the account whose IAM records this
/// emulator's IAM store holds, which is the account whose roles that store is
/// the authority on.
///
/// A well-formed `IAMRoleArn` of any other account is a role this store knows
/// nothing about, so its absence from the store is evidence about the store
/// rather than about the role.
fn own_account_role(role_arn: &str) -> bool {
    ::service_common::arn::parse(role_arn)
        .is_some_and(|arn| arn.account == ::engine::emulator_account_id())
}

/// [`assume_refusal`] against the IAM store of the shared engine this service
/// runs in, for a caller that holds the engine rather than a locked IAM state.
pub fn engine_assume_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
) -> Option<String> {
    let iam =
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(engine)?;
    let held = iam.lock();
    assume_refusal(role_arn, &held)
}

/// The reason a job reports when its role cannot be assumed: the sentence S3
/// Batch Operations words this failure class in, whose only variable part is the
/// role ARN the create named. The fixed text states that the assume did not
/// happen and what the role's trust policy has to allow —
/// [`BATCH_OPERATIONS_PRINCIPAL`] assuming it.
///
/// The sentence that names the role comes first; the sentence that states what
/// the trust policy must allow follows whenever both fit inside
/// [`FAILURE_REASON_LENGTH_MAX`], the `@length` of `JobFailureReason`. A role
/// ARN is `@length(max: 2048)` while the reason is bounded at 256, so for a long
/// ARN the explanation is left out rather than cut mid-sentence — what cannot be
/// dropped is the failure and the role it is about.
pub fn assume_failure_reason(role_arn: &str) -> String {
    let named = format!("{ASSUME_FAILURE_PREFIX}{role_arn}");
    let because = format!(
        ", Please ensure that a trust policy is attached to the role that allows \
         {BATCH_OPERATIONS_PRINCIPAL} to assume the role"
    );
    let bound = super::batch_job_worker::FAILURE_REASON_LENGTH_MAX;
    if named.chars().count() + because.chars().count() <= bound {
        return format!("{named}{because}");
    }
    super::batch_job_worker::within(&named, bound)
}

/// The fixed text every [`assume_failure_reason`] opens with, ahead of the role
/// ARN it names.
pub const ASSUME_FAILURE_PREFIX: &str = "Could not assume the IAM role: ";
