// SPDX-License-Identifier: CC0-1.0

//! `GetPredictiveScalingForecastOutput`, declared from this crate's overlay model.
//!
//! `UpdateTime` is "the time the forecast was made"
//! (`smithy_query(query="doc",shape="GetPredictiveScalingForecastAnswer",member="UpdateTime")`),
//! so a policy no forecast has been made for yet is answered WITHOUT it — the member's
//! presence is how a client tells "no forecast has been produced for this policy" from "a
//! forecast exists and was last made at T". The published model snapshot in this crate's
//! `smithy-model/` marks the member required, which leaves a shape that cannot report that
//! difference, so the shape is declared HERE — generated, like every modelled shape in this
//! crate, from the small overlay model `smithy-model/local-additions.json`, which restates
//! it with that member optional and with the other two against the snapshot's own targets
//! and traits (see `smithy-model/LOCAL-ADDITIONS.md`). Nothing about the wire is
//! hand-written: the member names, the shape ids and the targets all come from that file.
//!
//! WHEN the member is filled is not decided here: the handler fills it for a policy whose
//! forecast was actually computed ([`crate::state::predictive_forecast::Forecast::computed`]),
//! which is a policy whose load series the account holds the documented minimum of history
//! for.
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The forecast a predictive scaling policy publishes: the load forecast of each of its
/// metric specifications, the capacity forecast they imply, and — once a forecast has been
/// made for the policy — the time it was made.
#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#GetPredictiveScalingForecastAnswer")]
#[derive(Debug, Clone)]
pub struct GetPredictiveScalingForecastOutput {
    pub load_forecast: Vec<LoadForecast>,
    pub capacity_forecast: CapacityForecast,
    pub update_time: Option<::aws_smithy_types::DateTime>,
}
