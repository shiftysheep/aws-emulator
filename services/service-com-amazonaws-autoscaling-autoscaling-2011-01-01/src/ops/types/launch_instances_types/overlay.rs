// SPDX-License-Identifier: CC0-1.0

//! `InstanceCollection`, declared from this crate's overlay model.
//!
//! Every collection of instances a successful `LaunchInstances` answers with carries, beside
//! the type, the market and the placement of the instances in it, WHERE those instances came
//! from (`Origin`): a client that branches on the capacity a launch was satisfied from reads
//! it off the collection rather than inferring it. The published model snapshot in this
//! crate's `smithy-model/` declares the shape without that member, so the shape is declared
//! HERE rather than beside the rest of the operation's shapes — generated, like every
//! modelled shape in this crate, from the small overlay model
//! `smithy-model/local-additions.json`, which restates it with the member AWS answers with
//! and with every other member against the snapshot's own targets (see
//! `smithy-model/LOCAL-ADDITIONS.md`). Nothing about the wire is hand-written: the member
//! names, the shape ids and the targets all come from that file.
//!
//! What the member CARRIES is not decided here: it is the place each instance of the
//! collection came from, read off that instance's own record
//! ([`crate::state::StoredInstance::arrived_from`]) and named as this service names the two
//! ends of an instance's move ([`crate::state::LifecycleEndpoint::name`]), so the launch's
//! answer and the lifecycle event the same move publishes cannot disagree.
#![allow(unused_imports)]

use super::super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// One collection of instances a launch placed: what they are, where they were placed, where
/// they came from, and their ids.
#[smithy_macros::smithy(shape = "com.amazonaws.autoscaling#InstanceCollection")]
#[derive(Debug, Clone, Default)]
pub struct InstanceCollection {
    pub instance_type: Option<String>,
    pub market_type: Option<String>,
    pub subnet_id: Option<String>,
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub instance_ids: Option<Vec<String>>,
    pub origin: Option<String>,
}
