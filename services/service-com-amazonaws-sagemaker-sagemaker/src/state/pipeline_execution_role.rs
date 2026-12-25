// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION IDENTITY slice of a pipeline run: whose role a run of a pipeline is
//! performed as, and therefore whether a start may name one of its own.
//!
//! `StartPipelineExecutionRequest$RoleArn` is "the Amazon Resource Name (ARN) of the IAM
//! role that the execution uses. You must specify this parameter when you start an
//! execution of a pipeline that Amazon Web Services manages. You can't specify it for a
//! pipeline that you create, because its executions use the pipeline's role."
//! (`smithy_query(query="doc",shape="StartPipelineExecutionRequest",member="RoleArn")`).
//!
//! So the member is honoured for exactly one kind of pipeline — one ANOTHER account owns,
//! which the caller only reaches by ARN — and a run of a pipeline the caller's own account
//! holds takes its role from the pipeline record instead
//! ([`crate::state::Pipeline::role_arn`], resolved where a step would be performed as it).
//! A start that names a role for such a pipeline states an identity the run would not be
//! performed as, so it is refused and no run is recorded for it: a client that supplies the
//! member to pick an execution mode is told the mode does not apply here rather than handed
//! a run under an identity assumption that never held.
//!
//! Every name is re-exported from [`super`], so a handler keeps naming `crate::state::…`.

/// How SageMaker refuses a start that named a `RoleArn` for a run whose role it takes from
/// the pipeline rather than from the request.
///
/// FIXED text, carrying nothing of the request: the member is not supported for this
/// execution at all, so there is no value to quote back — the recorded refusal of such a
/// start states exactly this sentence.
pub const EXECUTION_ROLE_ARN_NOT_SUPPORTED: &str =
    "RoleArn parameter is not supported for this pipeline execution.";

/// Whether a start of the pipeline `pipeline_arn` takes the identity its steps are performed
/// as FROM THE REQUEST, i.e. whether `RoleArn` is a member this execution supports.
///
/// Only a pipeline ANOTHER account owns: its runs cannot use a role of the owning account,
/// so the caller names the role they are performed as. A pipeline whose ARN carries the
/// account this emulator serves is one the caller created — its runs use the pipeline's own
/// role — and so is a value no ARN can be read out of at all, which names nothing beyond the
/// local record it resolved.
#[must_use]
pub fn start_may_name_execution_role(pipeline_arn: &str) -> bool {
    ::service_common::arn::parse(pipeline_arn)
        .is_some_and(|arn| arn.account != ::emulator_server::EMULATOR_ACCOUNT_ID)
}

/// Why a start that named `role_arn` for a run of the pipeline `pipeline_arn` is refused, or
/// `None` when the start names no role or names one for a pipeline whose runs take it from
/// the request ([`start_may_name_execution_role`]).
///
/// The one reading of the member, so the refusal cannot be worded or placed two ways.
#[must_use]
pub fn execution_role_arn_refusal(
    pipeline_arn: &str,
    role_arn: Option<&str>,
) -> Option<&'static str> {
    role_arn
        .filter(|_| !start_may_name_execution_role(pipeline_arn))
        .map(|_| EXECUTION_ROLE_ARN_NOT_SUPPORTED)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pipeline ARN of `account`, in the form `crate::state::resource_arn` mints.
    fn pipeline_arn(account: &str) -> String {
        format!("arn:aws:sagemaker:us-west-2:{account}:pipeline/a-pipeline")
    }

    /// A role ARN a start may carry, inside `RoleArn`'s modelled pattern
    /// (`smithy_query(query="shape",shape="RoleArn")`).
    fn role_arn() -> String {
        format!(
            "arn:aws:iam::{}:role/service-role/a-role",
            ::emulator_server::EMULATOR_ACCOUNT_ID
        )
    }

    /// RULE: the execution role is the request's to name only for a pipeline another
    /// account owns; for one this account holds, and for a value naming no ARN at all, a
    /// start that names a role is refused with the fixed sentence.
    #[test]
    fn only_another_accounts_pipeline_takes_its_execution_role_from_the_request() {
        let managed = "aws";
        let other_account = "210987654321";
        // Rows differ along whose pipeline the start names: this account's, another
        // account's, the one AWS itself manages (`PipelineNameOrArn`'s pattern admits the
        // literal `aws` where the account goes), and a value no ARN is readable from.
        let cases: Vec<(&str, String, bool)> = vec![
            (
                "this-accounts-pipeline",
                pipeline_arn(::emulator_server::EMULATOR_ACCOUNT_ID),
                false,
            ),
            ("another-accounts-pipeline", pipeline_arn(other_account), true),
            ("an-aws-managed-pipeline", pipeline_arn(managed), true),
            ("not-an-arn-at-all", "a-pipeline".to_string(), false),
            ("an-arn-missing-its-fields", "arn:aws:sagemaker".to_string(), false),
        ];

        for (case, arn, supported) in cases {
            let may_name = start_may_name_execution_role(&arn);
            assert_eq!(
                may_name, supported,
                "case {case:?}: expected RoleArn support {supported}, got {may_name} for {arn}"
            );
            let refusal = execution_role_arn_refusal(&arn, Some(role_arn().as_str()));
            assert_eq!(
                refusal,
                (!supported).then_some(EXECUTION_ROLE_ARN_NOT_SUPPORTED),
                "case {case:?}: a start naming a role is refused exactly where the member is \
                 unsupported, got {refusal:?}"
            );
            assert_eq!(
                execution_role_arn_refusal(&arn, None),
                None,
                "case {case:?}: a start naming no role is refused for nothing"
            );
        }
    }
}
