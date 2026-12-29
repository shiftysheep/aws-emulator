// SPDX-License-Identifier: CC0-1.0

//! The CLOCK this service decides a date-dependent fact against.
//!
//! One fact this service reports depends on the current instant rather than on a
//! stored value: whether an outstanding invoice is still within its term or past it
//! ([`super::records::RecordDetails::due_status`]). The instant that comparison is
//! made at is read HERE, from the emulator's own clock
//! ([`::service_common::clock`]), never from the process clock directly, so an
//! emulator whose clock is held still reports the same answer however long it runs,
//! and an emulator whose clock is moved on reports the answer that instant deserves.
//!
//! By default that clock follows the process clock, so a served emulator's dates pass
//! exactly as the calendar does; nothing a REQUEST carries can move it.

/// The wall-clock instant this process anchors the emulator's monotonic clock to,
/// beside the reading of that monotonic clock taken with it.
///
/// Read once and then kept, so [`clock_now`] is a pure function of the emulator's own
/// clock: a clock standing still reads the same timestamp every time rather than one
/// that wobbles by however far the two system clocks happen to be read apart.
static ANCHOR: ::std::sync::OnceLock<(::std::time::SystemTime, ::std::time::Instant)> =
    ::std::sync::OnceLock::new();

/// The instant the emulator's clock reads, in the modelled timestamp type.
///
/// The emulator's clock is monotonic, so what it reads is projected onto the wall
/// clock by the span it stands from the anchor above: a running clock answers the
/// wall clock as it advances, and a clock standing still answers the wall-clock
/// instant it stands at, however long the process has been running since.
pub fn clock_now<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
) -> ::aws_smithy_types::DateTime {
    let (anchored_at, anchor) =
        *ANCHOR.get_or_init(|| (::std::time::SystemTime::now(), ::std::time::Instant::now()));
    let standing = ::service_common::clock::now(engine);
    let reads = if standing >= anchor {
        anchored_at.checked_add(standing.duration_since(anchor))
    } else {
        anchored_at.checked_sub(anchor.duration_since(standing))
    }
    // A span past the end of the wall clock's range, which no span this service
    // measures comes near, leaves the reading at the anchor rather than failing.
    .unwrap_or(anchored_at);
    let since_epoch = reads
        .duration_since(::std::time::UNIX_EPOCH)
        .unwrap_or_default();
    ::aws_smithy_types::DateTime::from_secs_and_nanos(
        i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX),
        since_epoch.subsec_nanos(),
    )
}
