// SPDX-License-Identifier: CC0-1.0

//! The outputs MEDIALIVE owns on this service's flows: the ones it adds when an input of
//! that service names a flow, and takes away again when that input goes.
//!
//! `Output$MediaLiveInputArn` is "the input ARN of the MediaLive channel. This parameter is
//! relevant only for outputs that were added by creating a MediaLive input"
//! (`smithy_query(query="shape",shape="Output",member="MediaLiveInputArn")`), and no request
//! shape of this model carries that member: `AddOutputRequest` has no MediaLive member at
//! all. So an output of this kind is not a resource a caller of THIS service configures — it
//! is the one MediaLive adds to the flow while it creates an input that names it, and the one
//! it removes again when that input is deleted or stops naming the flow.
//!
//! The output is a fact of THIS store, exactly like the output a bridge source asks for
//! ([`ComAmazonawsMediaconnectMediaconnectState::sync_bridge_source_flow_outputs`]): a flow's
//! `Outputs` is what reports it, its ARN is minted the way every other output ARN of this
//! service is, and it counts towards the flow the same way. What travels from the other
//! service is therefore the WRITE — which input names which flows — rather than the output,
//! and [`reconcile_media_live_managed_outputs`] is the one place that write lands.
//!
//! Each reconciliation takes this store's lock and nothing else, and is made with no other
//! service's lock held.
//!
//! The set is BOUNDED without a ceiling of its own: a flow gains at most one of these outputs
//! per MediaLive input that names it, and that service's input store is itself bounded, so the
//! outputs a flow can accumulate this way cannot outgrow the inputs the account may hold. The
//! per-request ceiling on outputs a REQUEST adds ([`MAX_FLOW_OUTPUTS`]) is a different rule and
//! is left to the operations it governs.

use super::*;

/// The outputs the MediaLive input `media_live_input_arn` owns, made exactly the ones the
/// flows `flow_arns` name: one per flow of this store that the input names, and none on any
/// other flow.
///
/// This is the `ManagedAddOutput` / `ManagedRemoveOutput` pair in one function, which is why
/// the create side and the delete side cannot disagree about which outputs an input owns:
/// a create passes the flows the input names, an update passes the flows it names afterwards,
/// and a delete passes none.
///
/// IDEMPOTENT: an output already materialised for this input on a flow keeps the name and the
/// ARN it was materialised under, so a repeated call neither duplicates, renames nor remints
/// one. An output a request configured is left alone, and so is one belonging to another
/// MediaLive input.
///
/// A flow this store does not hold takes no output: there is nothing to add one to. `engine`
/// is the SHARED engine both services are mounted on; one carrying no MediaConnect store at
/// all reconciles nothing, which is the truth for it.
///
/// Answers the ARNs of the outputs this input owns afterwards, in flow order.
pub fn reconcile_media_live_managed_outputs<Eng: Send + Sync + 'static>(
    engine: &Eng,
    media_live_input_arn: &str,
    flow_arns: &[String],
) -> Vec<String> {
    let Some(state) = service_state(engine) else {
        return Vec::new();
    };
    let now = SystemTime::now();
    let mut store = state.lock();
    // The status changes the clock already owes are materialised before the flows are
    // rewritten, the way every operation of this service that writes one does it.
    store.settle_due_transitions(now);
    store.reconcile_media_live_managed_outputs(media_live_input_arn, flow_arns, now)
}

impl ComAmazonawsMediaconnectMediaconnectState {
    /// [`reconcile_media_live_managed_outputs`] against a store already locked, so this
    /// service's own tests and callers reach the same write.
    pub fn reconcile_media_live_managed_outputs(
        &mut self,
        media_live_input_arn: &str,
        flow_arns: &[String],
        now: SystemTime,
    ) -> Vec<String> {
        // What the input names, indexed FIRST: deciding one stored output then costs a lookup
        // rather than a walk of the list the caller sent, so the work this does under the
        // store's lock is bounded by what the STORE holds and not by that list's length.
        let named: BTreeSet<&str> = flow_arns.iter().map(String::as_str).collect();

        // An output on a flow this input no longer names goes with that naming: nothing else
        // records why it exists, so an output that outlived it would report an ingest path the
        // flow no longer feeds.
        let mut dropped = false;
        for (flow_arn, flow) in self.flows.iter_mut() {
            let before = flow.outputs.len();
            flow.outputs.retain(|output| {
                output.media_live_input_arn.as_deref() != Some(media_live_input_arn)
                    || named.contains(flow_arn.as_str())
            });
            dropped |= flow.outputs.len() != before;
        }

        // And a flow this input names that has not got its output yet is given one, named
        // after the input and against the names the flow already addresses its outputs by
        // ("the name of the output … must be unique within the current flow"). The region is
        // the flow's OWN, read off the ARN that addresses it, so the output is minted in the
        // region the flow lives in.
        let mut owned = Vec::with_capacity(named.len());
        for flow_arn in named.iter().copied() {
            if let Some(held) = self.flows.get(flow_arn).and_then(|flow| {
                flow.outputs
                    .iter()
                    .find(|output| {
                        output.media_live_input_arn.as_deref() == Some(media_live_input_arn)
                    })
                    .map(|output| output.output_arn.clone())
            }) {
                owned.push(held);
                continue;
            }
            if !self.flows.contains_key(flow_arn) {
                continue;
            }
            let region = ::service_common::arn::region_of(flow_arn, SERVICE_NAMESPACE)
                .unwrap_or_default()
                .to_string();
            let suffix = self.next_suffix();
            let Some(flow) = self.flows.get_mut(flow_arn) else {
                continue;
            };
            let name = next_free_name(
                &media_live_managed_output_name(media_live_input_arn),
                &flow.output_names(),
            );
            let output = StoredOutput::for_media_live_input(
                media_live_input_arn.to_string(),
                name,
                &region,
                suffix,
            );
            owned.push(output.output_arn.clone());
            flow.outputs.push(output);
        }

        // A reference held elsewhere in the store to an output this call dropped goes with
        // that output, the one repair every write that takes a flow output out of the store
        // performs.
        if dropped {
            self.clear_unresolvable_flow_references(now);
        }
        owned
    }

    /// Why the output `output_arn` of the flow `flow_arn` cannot be removed by a request of
    /// THIS service, or `None` when it can — including when the flow holds no output by that
    /// ARN, which is a resource the caller is told does not exist instead.
    ///
    /// The same reading as [`Self::flow_bridge_output_removal_rejection`]: an output carrying
    /// a MediaLive input's ARN is the one that service added while it created that input
    /// ([`reconcile_media_live_managed_outputs`]), and no request shape of this model
    /// configures one — so a caller that removed it could not ask for it back, and the input
    /// that asked for it would still be naming the flow. The removal is refused and the caller
    /// clears the MediaLive input instead. An output a request DID configure is removable by
    /// the request that addresses it.
    pub fn flow_media_live_output_removal_rejection(
        &self,
        flow_arn: &str,
        output_arn: &str,
    ) -> Option<String> {
        let flow = self.flows.get(flow_arn)?;
        let output = flow
            .outputs
            .iter()
            .find(|output| output.output_arn == output_arn)?;
        let input_arn = output.media_live_input_arn.as_deref()?;
        Some(format!(
            "Output {:?} is the output this flow was given when the MediaLive input \
             {input_arn} named it. A request configures no such output: delete that input, or \
             update it to stop naming this flow.",
            output.name
        ))
    }
}

/// The base name the output materialised for the MediaLive input `media_live_input_arn`
/// takes: `medialive-<the input's own id>`, the last segment of the input ARN
/// (`arn:<partition>:medialive:<region>:<account>:input:<id>`).
///
/// No documentation states the name AWS gives such an output, so it is the service's own,
/// derived from the resource it exists for the way the output materialised for a bridge
/// source is named after that source. The name is made unique within its flow by
/// [`next_free_name`], the one encoding of how this service names a record it materialises
/// after another one it holds.
fn media_live_managed_output_name(media_live_input_arn: &str) -> String {
    let id = media_live_input_arn
        .rsplit(':')
        .next()
        .filter(|id| !id.is_empty())
        .unwrap_or("input");
    format!("medialive-{id}")
}
