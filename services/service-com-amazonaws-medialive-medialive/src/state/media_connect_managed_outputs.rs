// SPDX-License-Identifier: CC0-1.0

//! The MANAGED OUTPUT this service owns on a MediaConnect flow an input of this service
//! names, and the right the role the input assumes must carry for it to be added.
//!
//! `CreateInput`'s `MediaConnectFlows` is "a list of the MediaConnect Flows that you want to
//! use in this input" (`smithy_query(query="operation",operation="CreateInput")`), and
//! `RoleArn` is "the Amazon Resource Name (ARN) of the role this input assumes during and
//! after creation". Taking a flow as an input's ingest path is a WRITE on that flow: the flow
//! gains an output owned by this service, which MediaConnect reports back on the flow as
//! `Output$MediaLiveInputArn` — "the input ARN of the MediaLive channel. This parameter is
//! relevant only for outputs that were added by creating a MediaLive input"
//! (`smithy_query(query="shape",shape="Output",member="MediaLiveInputArn",
//! model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json")`).
//! The write is made UNDER the supplied role, so it happens only where that role's
//! permissions allow the managed-output action on the flow.
//!
//! Both halves live here because both are about one relation:
//!
//! * [`reconcile_managed_flow_outputs`] makes the outputs an input owns equal to the flows it
//!   names, which is what every operation that WRITES an input's `MediaConnectFlows` — or
//!   takes the input out of the account — calls as part of that same write. The output itself
//!   is MediaConnect's resource, stored and reported there
//!   (`::service_com_amazonaws_mediaconnect_mediaconnect::state::reconcile_media_live_managed_outputs`),
//!   so no copy of it is kept in this store and a read of the flow cannot disagree with a read
//!   of the input.
//! * [`flow_withholding_managed_add_output`] is the question the create puts to IAM before it
//!   writes anything: may this input's role add that output? The permissions in force on a
//!   role are IAM's to decide, asked through this tree's one reading of them
//!   (`::service_common::iam_role::role_withholds_action`).
//!
//! Every call here is made with THIS store's lock released: one takes MediaConnect's lock for
//! as long as the reconciliation takes, the other makes an in-process call to IAM.

use std::collections::BTreeSet;

use crate::ops::types::MediaConnectFlowRequest;

/// The MediaConnect action that adds the output a MediaLive input ingests a flow through.
///
/// The service-prefixed action name, as an IAM policy statement names it and as the refusal
/// below names it.
const MANAGED_ADD_OUTPUT_ACTION: &str = "mediaconnect:ManagedAddOutput";

/// The flow ARNs an input's `MediaConnectFlows` names, in the order the list carries them and
/// without the repeats and the empty entries.
///
/// `MediaConnectFlowRequest$FlowArn` is "the ARN of the MediaConnect Flow you want to use as a
/// source" (`smithy_query(query="shape",shape="MediaConnectFlowRequest")`): an entry that
/// names none names no flow at all, and two entries naming one flow ask for one output on it,
/// not two.
///
/// BOUNDED by this module rather than by what a request carried: the member is a per-pipeline
/// list — "you can specify as few as one Flow and presently, as many as two" — so at most
/// [`crate::state::PIPELINES_PER_STANDARD_CLASS`] entries are walked, whatever arrived. Every
/// per-flow cost below (one IAM hop each in [`flow_withholding_managed_add_output`], one
/// managed output each in [`reconcile_managed_flow_outputs`]) is therefore bounded by a
/// constant, and a request that carried MORE than that is refused outright by the rule that
/// owns the count (`crate::state::media_connect_flow_count_error`) rather than silently losing
/// a flow here. The de-duplication is a seen-set rather than a scan of what was kept, so the
/// walk stays linear in the entries it reads.
pub fn named_flow_arns(flows: &[MediaConnectFlowRequest]) -> Vec<String> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut named: Vec<String> = Vec::new();
    for flow in flows
        .iter()
        .take(crate::state::PIPELINES_PER_STANDARD_CLASS)
    {
        let Some(arn) = flow.flow_arn.as_deref().filter(|arn| !arn.is_empty()) else {
            continue;
        };
        if seen.insert(arn) {
            named.push(arn.to_string());
        }
    }
    named
}

/// Make the managed outputs the input `input_arn` owns exactly the ones the flows
/// `flow_arns` name — the add side when a write names flows, the remove side when it names
/// fewer or none.
///
/// Called with this store's lock RELEASED, by every operation that writes an input's
/// `MediaConnectFlows` (`CreateInput`, `UpdateInput`) and by every one that takes an input out
/// of the account (`DeleteInput`, `BatchDelete`), so one function decides which outputs an
/// input owns and a delete cannot leave one behind.
///
/// `engine` is the SHARED engine: an emulator assembled without MediaConnect holds no flow to
/// put an output on, and reconciles nothing.
pub fn reconcile_managed_flow_outputs<Eng: Send + Sync + 'static>(
    engine: &Eng,
    input_arn: &str,
    flow_arns: &[String],
) {
    ::service_com_amazonaws_mediaconnect_mediaconnect::state::
        reconcile_media_live_managed_outputs(engine, input_arn, flow_arns);
}

/// The first flow of `flow_arns` whose managed output the role `role_arn` may NOT add, or
/// `None` when the role is allowed to add every one of them.
///
/// The create makes the MediaConnect call under the role the input assumes, so a role whose
/// permissions do not allow that action on the flow cannot make it and this service must not
/// make it either. What decides it is IAM's own answer about the documents in force on the
/// role — the attached policies, the inline ones and the ceiling a permissions boundary sets —
/// asked through this tree's one reading of them
/// (`::service_common::iam_role::role_withholds_action`).
///
/// `None` for everything that is NOT such an answer, exactly as that reading takes it: an
/// input that names no flow or no role, a value that names no role of this account, a role
/// this account's IAM holds nothing under, an answer this emulator could not read, and any
/// failure of the hop at all, including an emulator with no IAM mounted. A role provisioned
/// out of band is the routine case, and its absence here is evidence about this store rather
/// than about the role's permissions.
///
/// One hop per flow, so the fan-out is bounded by the number of flows an input may name
/// ([`named_flow_arns`], which is what every caller passes `flow_arns` from) and not by the
/// length of the list a request carried.
pub async fn flow_withholding_managed_add_output(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: Option<&str>,
    flow_arns: &[String],
) -> Option<String> {
    let role_arn = role_arn.filter(|arn| !arn.is_empty())?;
    for flow_arn in flow_arns {
        if ::service_common::iam_role::role_withholds_action(
            ctx,
            region,
            role_arn,
            MANAGED_ADD_OUTPUT_ACTION,
            flow_arn,
        )
        .await
        {
            return Some(flow_arn.clone());
        }
    }
    None
}

/// The message a create refused for a role that may not add the managed output carries.
///
/// Fixed text for that refusal class, with one variable part: the MediaConnect flow the
/// output would have been added to, taken from the request's `MediaConnectFlows`.
pub fn managed_add_output_denied_message(flow_arn: &str) -> String {
    format!("{flow_arn} does not have the rights to ManagedAddOutput on your MediaConnect flows.")
}
