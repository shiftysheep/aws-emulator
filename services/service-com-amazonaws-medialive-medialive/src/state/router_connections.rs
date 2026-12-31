// SPDX-License-Identifier: CC0-1.0

//! The MediaConnect ROUTER OUTPUT currently connected to a router input of this service.
//!
//! `RouterDestination$RouterOutputArn` is "ARN of the output from MediaConnect Router
//! currently connected to this input"
//! (`smithy_query(query="shape",shape="RouterDestination")`), and no request of this service
//! can set it: `CreateInput`'s `RouterSettings` carries `RouterDestinationSettings`, whose
//! only member is an Availability Zone. The connection is made on the MediaConnect side, by
//! the router output whose configuration names this input and one of its pipelines, and
//! broken by the update that drops that pair — so the value reported here is READ from that
//! service per call rather than written into this store when a connection is made. A copy
//! would go stale the moment the output is updated or deleted; a reading cannot.
//!
//! The same reading decides the one refusal this service owes the connection: an input a
//! router output still feeds is in use, so its delete is refused while the output is
//! connected and the input survives the refusal.
//!
//! Every read is made with THIS store's lock released, and it takes MediaConnect's own lock
//! for as long as the reading takes.

use crate::ops::types::Input;

/// The pipeline each entry of a router input's `Destinations` feeds, in the order the list
/// carries them.
///
/// "Destinations for the input from MediaConnect Router. Provide one for a single-pipeline
/// input and two for a standard input"
/// (`smithy_query(query="shape",shape="RouterSettings",member="Destinations")`), so the list
/// is indexed by pipeline; a connection names the pipeline it feeds as a
/// `MediaLiveInputPipelineId`, whose values are `PIPELINE_0` and `PIPELINE_1`
/// (`smithy_query(query="shape",shape="MediaLiveInputPipelineId",
/// model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json")`),
/// in pipeline order.
const ROUTER_PIPELINE_IDS: [&str; 2] = ["PIPELINE_0", "PIPELINE_1"];

/// The description `input` with the connected router output reported on each destination of
/// its router settings.
///
/// Every projection of an input goes through this on its way out of a handler, so a router
/// input reports the same connection whichever operation answered — and an input that is not
/// a router input, or whose settings carry no destination, is answered unchanged.
///
/// `engine` is the SHARED engine: an emulator assembled without MediaConnect has no router
/// output to name, and reports none.
pub fn with_connected_router_outputs<Eng: Send + Sync + 'static>(
    engine: &Eng,
    mut input: Input,
) -> Input {
    let Some(arn) = input.arn.clone() else {
        return input;
    };
    let Some(destinations) = input
        .router_settings
        .as_mut()
        .and_then(|settings| settings.destinations.as_mut())
    else {
        return input;
    };
    for (index, destination) in destinations.iter_mut().enumerate() {
        let Some(pipeline_id) = ROUTER_PIPELINE_IDS.get(index) else {
            break;
        };
        destination.router_output_arn = connected_router_output(engine, &arn, pipeline_id);
    }
    input
}

/// The ARN of the router output connected to the pipeline `pipeline_id` of the input `arn`,
/// read from the service that owns the connection
/// (`::service_com_amazonaws_mediaconnect_mediaconnect::state::router_output_connected_to_media_live_input`)
/// rather than from a copy of it in this store.
fn connected_router_output<Eng: Send + Sync + 'static>(
    engine: &Eng,
    arn: &str,
    pipeline_id: &str,
) -> Option<String> {
    ::service_com_amazonaws_mediaconnect_mediaconnect::state::
        router_output_connected_to_media_live_input(engine, arn, pipeline_id)
}

/// The ARN of a router output still connected to the input `arn`, whichever of its pipelines
/// that output feeds, or `None` while none is.
///
/// What `DeleteInput` asks before it accepts a delete: an input a router output still feeds
/// is in use.
pub fn router_output_still_connected<Eng: Send + Sync + 'static>(
    engine: &Eng,
    arn: &str,
) -> Option<String> {
    ROUTER_PIPELINE_IDS
        .iter()
        .find_map(|pipeline_id| connected_router_output(engine, arn, pipeline_id))
}

/// The message `DeleteInput` refuses a still-connected input with: the router output's ARN,
/// read out of state, and what the caller must do first.
///
/// The only variable part is the ARN of the output that is connected, which this service
/// reads from MediaConnect rather than from the request.
pub fn connected_router_output_message(router_output_arn: &str) -> String {
    format!(
        "The MediaConnect Router output {router_output_arn} is still connected to this input. \
         Disconnect the output and try again."
    )
}
