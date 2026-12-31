// SPDX-License-Identifier: CC0-1.0

//! The connections this service's router outputs hold to MEDIALIVE INPUTS, read by the
//! service that owns those inputs.
//!
//! A router output whose configuration carries both `mediaLiveInputArn` and
//! `mediaLivePipelineId` IS connected to that pipeline of that input: "to connect the router
//! output to the MediaLive input, provide both `mediaLiveInputArn` and `mediaLivePipelineId`.
//! To disconnect it, call the update operation and omit both fields while keeping this
//! configuration object"
//! (`smithy_query(query="shape",shape="MediaLiveInputRouterOutputConfiguration")`). The
//! connection is therefore a fact of THIS store, and the one place it is written is a router
//! output's configuration — the create that stores one and the update that replaces it.
//!
//! MediaLive reports the other end of that same connection (`RouterDestination$RouterOutputArn`
//! is "ARN of the output from MediaConnect Router currently connected to this input"), and its
//! own API cannot set it: `CreateInput`'s `RouterDestinationSettings` carries only an
//! Availability Zone. So what travels to that service is this READING of the live store,
//! asked per call, rather than a copy left in its records: a copy can be older than the read
//! it answers — an output disconnected or deleted a moment earlier would still be named — and
//! this cannot be.
//!
//! The reading takes this store's lock and nothing else, and it is made with no other
//! service's lock held.

use super::*;

/// The ARN of the router output currently connected to the pipeline `pipeline_id` of the
/// MediaLive input `media_live_input_arn`, or `None` while none is.
///
/// `engine` is the SHARED engine both services are mounted on; an engine carrying no
/// MediaConnect store at all (a MediaLive test binary mounting that service alone) answers
/// `None`, which is the truth for it: nothing has connected a router output to anything.
///
/// A router output whose deletion has been accepted is on its way out of the account, so it
/// is not reported as feeding anything.
pub fn router_output_connected_to_media_live_input<Eng: Send + Sync + 'static>(
    engine: &Eng,
    media_live_input_arn: &str,
    pipeline_id: &str,
) -> Option<String> {
    let state = service_state(engine)?;
    let mut store = state.lock();
    // The removals the clock already owes are materialised before anything is read, the way
    // every reporting operation of this service reads it, so an output whose deletion has
    // completed is gone rather than still named here.
    store.settle_due_transitions(SystemTime::now());
    store
        .router_outputs
        .values()
        .filter(|output| !output.is_deleting())
        .find(|output| {
            media_live_input_connection(&output.configuration)
                == Some((media_live_input_arn, pipeline_id))
        })
        .map(|output| output.arn.clone())
}

/// The (MediaLive input ARN, pipeline id) pair the configuration `configuration` is CONNECTED
/// to, or `None` for a configuration that names no MediaLive input or only one half of the
/// pair.
///
/// Both members together are what connects the output ([`router_output_connected_destination`]
/// quotes the sentence), so a configuration carrying one of them is connected to nothing.
pub fn media_live_input_connection(
    configuration: &RouterOutputConfiguration,
) -> Option<(&str, &str)> {
    let RouterOutputConfiguration::MediaLiveInput(media_live) = configuration else {
        return None;
    };
    Some((
        media_live.media_live_input_arn.as_deref()?,
        media_live.media_live_pipeline_id.as_deref()?,
    ))
}

/// Why the router output `configuration` configures may not be DELETED, as the detail its
/// refusal carries, or `None` for an output that is connected to nothing.
///
/// A connected router output is feeding the resource at the other end of the connection, and
/// that connection is broken by an UPDATE of this output ("to disconnect it, call the update
/// operation and omit both fields while keeping this configuration object"), not by deleting
/// it — so the delete is refused while the connection stands and the caller is told which
/// call breaks it. The resource type is named as the service names it, the way
/// [`router_output_connected_destination`] names the same two connections for the update-side
/// refusal.
pub fn router_output_delete_connection_rejection(
    configuration: &RouterOutputConfiguration,
) -> Option<String> {
    let destination = match configuration {
        RouterOutputConfiguration::MediaConnectFlow(flow) => {
            (flow.flow_arn.is_some() && flow.flow_source_arn.is_some()).then_some("Flow Source")
        }
        RouterOutputConfiguration::MediaLiveInput(_) => {
            media_live_input_connection(configuration).map(|_| "MediaLive Input")
        }
        RouterOutputConfiguration::Standard(_) | RouterOutputConfiguration::SourceEndpoint(_) => {
            None
        }
    }?;
    Some(format!(
        "Cannot delete a Router Output while it is connected to a {destination}. First update \
         the Router Output to break the connection and then try again."
    ))
}
