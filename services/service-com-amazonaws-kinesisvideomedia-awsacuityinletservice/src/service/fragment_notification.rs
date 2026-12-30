// SPDX-License-Identifier: CC0-1.0

//! Announcing the fragments an ingest session PERSISTED, on the destination the stream's
//! `NotificationConfiguration` names.
//!
//! A Kinesis video stream is configured for "Amazon Simple Notification Service (Amazon SNS)
//! notifications for when fragments become available in a stream"
//! (`UpdateNotificationConfiguration` on the control plane), and this plane's ingest write is
//! what makes a fragment available: it persists the fragment, so it is what owes the
//! announcement. The notification is the only signal a consumer that is not polling has that
//! a fragment was persisted, so a configured stream whose fragments are never announced
//! leaves that consumer waiting.
//!
//! WHAT is owed is the control plane's own rule, read through its one seam for it
//! ([`control_plane::persisted_fragment_notification`]): the configuration lives on the
//! stream record that service holds, together with the retention that decides whether a
//! fragment is persisted at all, so this plane keeps no copy of either and asks that store
//! per fragment — a configuration written, disabled or deleted while a producer is connected
//! therefore decides the fragments taken after it.
//!
//! WHEN it is owed is here: every fragment the session really persisted, in the order it
//! took them, asked and published once the session's own write is finished and this
//! service's store is unlocked. What one session can owe is bounded by what one session can
//! persist — a request is read only as far as this plane's own ceiling of Clusters
//! ([`crate::service::matroska::MAX_CLUSTERS_PER_REQUEST`]) — so a producer cannot make one
//! request publish without bound. Best effort, like every notification this tree publishes:
//! a fragment stays persisted and the producer's acknowledgement stream stays as it was
//! whatever becomes of the publication, which is also what happens when the topic a
//! configuration names has been deleted.

use ::service_com_amazonaws_kinesisvideo_kinesisvideo_20170930::state as control_plane;
use ::smithy_server_runtime::EmbeddedEmulator;

/// One fragment an ingest persisted, as the announcing of it describes it — the control
/// plane's own value, so the ingest plane and the configuration read one description of a
/// persisted fragment.
pub use control_plane::PersistedFragment;

/// Announce every fragment of one session on its stream's notification destination.
///
/// Call it with NO store of this service locked: each fragment is asked about in the control
/// plane's store and then published through the in-process callback, and a publish reaches
/// another emulated service of this process.
///
/// A fragment whose stream owes nothing — no configuration, a `DISABLED` one, a destination
/// that is no Amazon SNS topic, or a stream that retains nothing — is passed over, which is
/// the common case: a stream is created carrying no configuration at all.
pub async fn announce_persisted_fragments<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    region: &str,
    fragments: &[PersistedFragment],
) {
    for fragment in fragments {
        let Some(notification) =
            control_plane::persisted_fragment_notification(engine, region, fragment)
        else {
            continue;
        };
        notification.publish(callback).await;
    }
}
