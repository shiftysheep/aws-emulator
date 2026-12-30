// SPDX-License-Identifier: CC0-1.0

//! The `RestorationDescriptionType` summary a listing of a user pool's
//! point-in-time recoveries answers with, as AWS carries it on the wire.
//!
//! Every listed recovery reports the END of the period of changes it reverts
//! (`TriggerTimestamp`): "the recovery reverts changes to user data that occurred
//! between `RestoreTimestamp` and `TriggerTimestamp`"
//! (`RestorationType.TriggerTimestamp`), so a summary carrying only the recovery
//! point names one end of that period and not the other, and a client cannot say
//! what window a recovery covers. The published model snapshot in this crate's
//! `smithy-model/` declares the summary without that member, so it is declared
//! HERE rather than beside the shapes the listing's own module renders from the
//! snapshot — generated, like every modelled shape in this crate, from the small
//! overlay model `smithy-model/local-additions.json`, which restates
//! `RestorationDescriptionType` with the member AWS answers with and with its
//! other three members against the snapshot's own targets, so every length,
//! pattern and value set is captured exactly as the snapshot spells it (see
//! `smithy-model/LOCAL-ADDITIONS.md`). Nothing about the wire is hand-written:
//! the member names, the shape ids and the constraints all come from that file.
//!
//! What the member CARRIES is not decided here: it is the instant the recovery
//! was initiated, stored on the recovery record
//! ([`crate::state::Restoration::trigger_timestamp`]) and rendered by the same
//! reader that renders the rest of the summary
//! ([`crate::state::Restoration::to_restoration_description_type`]), so the
//! window a listing reports and the window the describe of that recovery reports
//! are one window.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// A summary of one point-in-time recovery of a user pool, as a listing of them
/// answers it.
#[smithy_macros::smithy(shape = "com.amazonaws.cognitoidentityprovider#RestorationDescriptionType")]
#[derive(Debug, Clone, Default)]
pub struct RestorationDescriptionType {
    pub restore_id: Option<String>,
    pub restore_status: Option<String>,
    pub restore_timestamp: Option<::aws_smithy_types::DateTime>,
    /// The member the snapshot does not declare: the end of the period of
    /// changes the recovery reverts, which is shortly after the recovery was
    /// initiated.
    pub trigger_timestamp: Option<::aws_smithy_types::DateTime>,
}
