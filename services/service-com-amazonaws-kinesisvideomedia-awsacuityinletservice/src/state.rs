// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-kinesisvideomedia-awsacuityinletservice service.
//!
//! The service's whole surface is one operation, `GetMedia`, which READS the chunks a
//! producer previously wrote to a Kinesis video stream. So the durable thing this
//! service owns is the per-stream fragment log, plus the continuation cursors a
//! `GetMedia` response hands back so the next call resumes exactly where the last one
//! stopped.
//!
//! The STREAM itself is not this service's resource: a Kinesis video stream is created
//! by the Kinesis Video Streams control plane (`CreateStream`), reported by it
//! (`DescribeStream`) and removed by it (`DeleteStream`), and a data plane reached
//! through `GetDataEndpoint` reads THAT stream. So a request's `StreamName` /
//! `StreamARN` is resolved in that service's registry in the shared engine
//! ([`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::resolve_stream`]), whose
//! record decides the stream's identity — which is what makes a just-created stream
//! readable here (with an empty payload until something is produced to it), a removed
//! one a missing resource, and a stream created again under a removed one's name a
//! stream with no media of its own.
//!
//! The producer side of the media is this service's ingest plane
//! ([`crate::service::put_media`], `POST /putMedia`), and it writes through
//! [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::ingest_fragment`] — the
//! one entry point of a produced fragment. That entry point records the fragment on
//! BOTH read planes of the stream: this service's media log, which `GetMedia` streams,
//! and the Kinesis Video Archived Media archive, which `ListFragments` /
//! `GetMediaForFragmentList` report; one write, one fragment number and one set of
//! timestamps, so the two planes cannot disagree about what was ingested.
//! [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment`] is the
//! media-log half of it, which a test seeding only this plane calls; both entry points
//! store the fragment through the store's ONE media-log write, which states what a write
//! of each kind gets ([`MediaLogWrite`]) rather than leaving each entry point to grow the
//! log its own way. `GetMedia` itself
//! never appends a fragment and never creates a stream.
//!
//! Two concerns of that state live in their own files beside this one, because each is a rule
//! of its own rather than a thing produced to a stream: the per-stream rate a `GetMedia`
//! caller is served at, which this operation publishes for itself ([`read_rate`]), and the
//! continuation token a session hands back — what it says about itself and the window it may
//! be presented in ([`continuation_token`]).

mod continuation_token;
mod read_rate;

pub use continuation_token::*;
pub use read_rate::*;

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant, SystemTime};

use ::service_com_amazonaws_kinesisvideo_kinesisvideo_20170930::state as control_plane;
use ::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state as archive;
use ::service_common::page_tokens::PageTokenKey;

/// The content type `GetMedia` reports for the media it serves, for EVERY stream.
///
/// It describes the container the read hands back, not the media inside it: Kinesis Video
/// Streams stores producer fragments as Matroska and a read plane serves them as
/// `video/webm` — the same container type this stream's archive read plane reports for the
/// payload it assembles ([`archive::ARCHIVE_CONTENT_TYPE`]).
///
/// So it is NOT the stream's configured `MediaType`, which the control plane holds and
/// `DescribeStream` reports: that value names the codecs of the media a producer writes
/// INSIDE those fragments and may name several of them at once (its documented example
/// values are "video/h264" and "video/h264,audio/aac",
/// `smithy_query(query="doc", shape="CreateStreamInput", member="MediaType")` of the
/// control plane's model), so it is no content type of the chunk stream this operation
/// returns. A stream's configured `MediaType` is reported where the model binds it, on
/// the control plane's own read; what the read plane reports is the container it serves,
/// which is this.
pub const MEDIA_CONTENT_TYPE: &str = "video/webm";

/// One persisted fragment — what the service documentation calls a "chunk": the media
/// bytes the producer wrote plus the metadata Kinesis Video Streams records alongside
/// them.
#[derive(Debug, Clone)]
pub struct Fragment {
    /// The stream-scoped fragment number, a decimal string (the modelled
    /// `FragmentNumberString` is `^[0-9]+$`, 1..128), increasing with write order.
    pub fragment_number: String,
    /// When the producer says the fragment was captured.
    pub producer_timestamp: SystemTime,
    /// When this service accepted the fragment.
    pub server_timestamp: SystemTime,
    /// The opaque media bytes of the chunk, exactly as the producer wrote them.
    pub chunk: Vec<u8>,
}

/// One continuation cursor a stream's media log has handed out.
///
/// The position is the log's own ([`MediaStream::dropped`] plus an index), so a mutation of
/// the log moves it; what the token states is kept beside it rather than the token's text,
/// because the text IS that value, the log's id and the stamp over them
/// ([`MintedCursor::text`]) — so a cursor costs two numbers and an id, and the text a client
/// presents cannot drift from the cursor the log holds.
#[derive(Debug, Clone, Copy)]
struct HeldCursor {
    /// The absolute position (see [`MediaStream::dropped`]) of the first fragment the cursor
    /// resumes with.
    position: u64,
    /// What the token a client holds for this cursor says about itself: the cursor id this
    /// log minted it under and the instant it was minted at.
    minted: MintedCursor,
}

/// A stream's persisted media log.
#[derive(Debug, Clone)]
pub struct MediaStream {
    /// The `StreamARN` of the stream whose media this is, and the key the log is held
    /// under: the identity the control plane minted for THIS incarnation of the stream.
    pub arn: String,
    /// The `StreamName` that stream is registered under. Carried for attribution only;
    /// a request is resolved through the registry, never through this field.
    pub name: String,
    /// The fragments this log still holds, oldest first. `GetMedia` emits a contiguous
    /// run of these, so the index of a fragment in this vector IS the stream cursor —
    /// WHICH chunks a read delivers. The order they are written into that read's payload
    /// is the one `GetMedia` documents for the stream it returns, by fragment number
    /// ([`crate::ops::get_media`]), which this order is not whenever a session named
    /// instants an earlier one already covered.
    ///
    /// The ingest plane ([`crate::service::put_media`]) keeps it so within one session —
    /// a Cluster captured before the one that connection submitted ahead of it is refused
    /// rather than appended — while a fragment of a NEW session, whose timecodes may name
    /// instants an earlier session already covered, takes its place in this order where it
    /// is written, which is what a produced write does ([`MediaLogWrite::Produced`]).
    ///
    /// Capture order is the only order this vector has, so the other stamp a fragment
    /// carries — the instant this service RECEIVED it — does not run with the index, and
    /// neither does the fragment NUMBER, which is minted in that same receive order: the
    /// fragment received last sits wherever its capture instant puts it. A reader
    /// resolving a cursor from either of those takes the LOWEST index of the fragments it
    /// has to deliver, so the contiguous run it emits leaves none of them behind
    /// ([`crate::ops::get_media`]).
    pub fragments: Vec<Fragment>,
    /// The number the next fragment written to this stream gets: the stream's minting
    /// high-water mark, which counts over the stream's whole lifetime and not over what
    /// this log currently holds — dropping fragments off either end does not lower it, so
    /// no number ever names two chunks of one stream.
    pub next_fragment_number: u64,
    /// A short, stable id used to build this stream's continuation tokens. The stream
    /// NAME cannot be used for that: a name is up to 256 characters while a
    /// `ContinuationToken` is at most 128.
    pub id: u64,
    /// How many fragments this log has dropped off its oldest end (a produced write bounds
    /// what one stream holds, [`MediaLogWrite::Produced`]). It is what makes a cursor
    /// OUTLIVE a drop: a
    /// position in this log is `dropped` plus an index into [`Self::fragments`], and a
    /// drop off the oldest end raises this count by exactly as much as it lowers every
    /// held fragment's index, so a cursor keeps naming the fragment it was minted for.
    pub dropped: u64,
    /// The continuation cursors this log has handed out, keyed by the cursor id the token
    /// that names each one states ([`MintedCursor`]).
    ///
    /// Held WITH the media they index, because every mutation of [`Self::fragments`] moves
    /// them: a fragment INSERTED in capture order, and a fragment evicted from inside the
    /// log, both renumber the fragments behind them, as any mutation of a position-indexed
    /// log does. Each of those moves these cursors too ([`Self::insert_fragment`],
    /// [`Self::remove_fragment`]), so a cursor keeps naming the first fragment the session
    /// it resumes has not been handed, and that session skips none of the media it still
    /// has to deliver.
    ///
    /// Keyed by the cursor id rather than by the position, because several cursors can name
    /// ONE position: an insert behind two cursors leaves both resuming at the fragment it
    /// stored, which is the first fragment neither of their sessions has been handed. What
    /// each entry holds is the position and what the token says about itself, so the text a
    /// client presents is this log's id and that value and is never stored twice. How many
    /// entries one log holds is bounded by [`MAX_CURSORS_PER_STREAM_LOG`], enforced where
    /// they grow ([`Self::cursor_at`]), and the id is minted upwards and never reused, so the
    /// first entry is always the cursor handed out longest ago.
    cursors: BTreeMap<u64, HeldCursor>,
    /// The last cursor id handed out over this log; the next one is one higher. It is the
    /// number a continuation token's text carries
    /// ([`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::record_continuation`]).
    ///
    /// Minted from `1` upwards and never reused, so a token's text names the cursor it was
    /// minted for whatever the positions in this log have done since. What recognises a
    /// cursor of this log's OWN, whether or not it still holds that cursor
    /// ([`Self::minted_cursor_of_this_log`]), is the STAMP the token carries over every field
    /// it states ([`Self::token_key`]): the token also states its own mint instant, so a
    /// cursor whose window has closed is told from one whose fragment has gone
    /// ([`Self::minted_cursor_has_expired`], [`Self::minted_cursor_is_gone`]).
    next_cursor_id: u64,
    /// The key this log stamps the continuation tokens it mints under: the workspace's one
    /// way of telling a continuation token a service ISSUED from one a caller built, whose
    /// secret is drawn from the system's randomness when the log is created and never
    /// reported ([`::service_common::page_tokens::PageTokenKey`]).
    ///
    /// Per LOG, because a token names a cursor of one log: the stamp authenticates the log's
    /// own id, the cursor id and the mint instant together, so recognising a token is
    /// verifying it here — which is what tells the texts this log really handed out from a
    /// value a client composed, including one naming a cursor id this log has minted while
    /// stating any other mint instant.
    token_key: PageTokenKey,
    /// When this log was last written, as a sequence number this store hands out: higher
    /// is more recent. It is what picks the log to drop when the store is holding as many
    /// as it may ([`MAX_STORED_STREAM_LOGS`]).
    pub written_at: u64,
}

impl MediaStream {
    /// Store `fragment` at `index`, keeping every cursor already handed out naming the
    /// first fragment the session it resumes has not been handed.
    ///
    /// A cursor names the LOWEST index of the fragments its session still has to deliver
    /// ([`crate::ops::get_media`] states that rule for every cursor this operation resolves),
    /// and the fragment stored here has been handed to nobody. So a cursor sitting PAST
    /// `index` — one the insert put a fragment BEHIND — resumes at `index` from now on: the
    /// fragment just stored is the lowest index it has to deliver, and the session it resumes
    /// delivers that fragment and the contiguous run after it, repeating the chunks in
    /// between rather than skipping media no read of that cursor chain would ever hand over.
    ///
    /// A cursor at or before `index` already names a fragment at or behind the insert, so it
    /// stays where it is. That is every cursor of a plain append — the ingest an in-order
    /// producer makes, where the fragment lands at the end of the log, at the position where
    /// a session that delivered everything stopped — so such a session is handed the new
    /// fragment and repeats nothing.
    fn insert_fragment(&mut self, index: usize, fragment: Fragment) {
        self.fragments.insert(index, fragment);
        let resumes_at = self.position_of(index);
        self.move_cursors_past(index, move |_| resumes_at);
    }

    /// Drop the fragment at `index`, together with the cursors that named it, and answer it.
    ///
    /// Every cursor AT that fragment goes with the media it named: the session each would
    /// have resumed can no longer be served from where it stopped, which a live log still
    /// recognises as a cursor of its own that has fallen behind what it holds
    /// ([`Self::minted_cursor_is_gone`]). Every cursor behind it keeps naming its own
    /// fragment — off the oldest end by the count [`Self::dropped`] absorbs, from inside
    /// the log by renumbering the cursors past the gap the removal closed.
    fn remove_fragment(&mut self, index: usize) -> Fragment {
        let gone = self.fragments.remove(index);
        let named = self.position_of(index);
        self.cursors.retain(|_, held| held.position != named);
        if index == 0 {
            // The log's oldest end moved: every held fragment is one index closer to it,
            // which is exactly what this count absorbs, so no cursor is renumbered.
            self.dropped = self.dropped.saturating_add(1);
        } else {
            self.move_cursors_past(index, |position| position.saturating_sub(1));
        }
        gone
    }

    /// Move with `moved` every cursor PAST the position `index` names — the cursors of
    /// the fragments a mutation at `index` shifted, and only those: a cursor at or before
    /// that position names a fragment the mutation left where it was.
    ///
    /// Cursors that land on one position are each KEPT: an insert hands every cursor it moved
    /// the one fragment it stored, so more than one of them resumes there, and a cursor this
    /// log stopped holding would be read as one whose fragment has gone
    /// ([`Self::minted_cursor_is_gone`]) rather than as the live cursor its client holds. The
    /// pass is in place over the cursors this log holds — bounded by
    /// [`MAX_CURSORS_PER_STREAM_LOG`] — so a write costs one walk of them and rebuilds
    /// nothing; a plain append, the ingest an in-order producer makes, moves none of them.
    fn move_cursors_past(&mut self, index: usize, moved: impl Fn(u64) -> u64) {
        let pivot = self.position_of(index);
        for held in self.cursors.values_mut() {
            if held.position > pivot {
                held.position = moved(held.position);
            }
        }
    }

    /// The absolute position (see [`Self::dropped`]) the index `index` into this log names.
    fn position_of(&self, index: usize) -> u64 {
        self.dropped.saturating_add(index as u64)
    }

    /// The token that resumes this log at `index`, MINTED at `now`: a cursor of this log's
    /// own, stating that instant, whatever cursors the log already holds at that position.
    ///
    /// A token's window runs from the instant it states it was minted
    /// ([`MintedCursor::is_live_at`]), so the whole of [`CONTINUATION_TOKEN_LIFETIME`] is
    /// left of it only while it states the instant it was handed out at. A cursor minted by
    /// an EARLIER call is therefore never handed out a second time: however much of its own
    /// window is still open — it may be a millisecond — that remainder is all its holder
    /// could present it for, so handing it to this caller would give a resumption credential
    /// worth less than the window, which is the same thing as handing out one past its
    /// window. Each call mints its own, and the earlier text stays live for the client it was
    /// handed to, for the rest of the window it states.
    ///
    /// A cursor's text stays readable as the cursor of this log it was once its window has
    /// closed ([`Self::minted_cursor_has_expired`]), because it states its own mint instant,
    /// so a client presenting a credential that is no longer current is told that rather than
    /// resumed.
    ///
    /// A cursor past the end of the log names no chunk, so `index` is clamped to the log:
    /// the caller resolved it against this same log, and the clamp keeps a future caller
    /// from minting a token that resumes nowhere.
    fn cursor_at(&mut self, index: usize, now: SystemTime) -> String {
        let position = self.position_of(index.min(self.fragments.len()));
        let cursor_id = self.next_cursor_id;
        self.next_cursor_id = cursor_id.saturating_add(1);
        let minted = MintedCursor::minted_at(cursor_id, now);
        // One more cursor, so the ceiling on them is enforced here — the one place their
        // number grows.
        self.make_room_for_a_cursor(now);
        self.cursors.insert(cursor_id, HeldCursor { position, minted });
        self.token_text(minted)
    }

    /// The text a client holds for `cursor` of this log: this log's id, what the cursor
    /// states about itself and the stamp this log takes over them.
    fn token_text(&self, cursor: MintedCursor) -> String {
        cursor.text(self.id, &self.token_key)
    }

    /// Make room for one more cursor on this log: while it holds as many as
    /// [`MAX_CURSORS_PER_STREAM_LOG`] allows, forget the cursors whose own window has closed,
    /// and then the one handed out longest ago.
    ///
    /// A cursor past its window resumes nothing — a read presenting it is refused from the
    /// token's own text, before the cursor is placed on the log
    /// ([`Self::minted_cursor_has_expired`]) — so forgetting one costs a client nothing.
    /// Past that the cursor with the lowest id goes, which is the one handed out longest ago
    /// and so the likeliest to belong to a session that is over; a client that does present
    /// it is answered as it is for a cursor whose fragment has gone, the condition this
    /// store's other ceilings already produce.
    fn make_room_for_a_cursor(&mut self, now: SystemTime) {
        if self.cursors.len() < MAX_CURSORS_PER_STREAM_LOG {
            return;
        }
        self.cursors.retain(|_, held| held.minted.is_live_at(now));
        while self.cursors.len() >= MAX_CURSORS_PER_STREAM_LOG {
            if self.cursors.pop_first().is_none() {
                return;
            }
        }
    }

    /// The INDEX into this log the cursor `token` resumes at, or `None` when no cursor this
    /// log holds is named by that text.
    ///
    /// A cursor exactly at the end of the log is live — it is where the next fragment will
    /// land, so it resumes with an empty payload.
    fn cursor_index(&self, token: &str) -> Option<usize> {
        let position = self.held_cursor(token)?.position;
        let index = usize::try_from(position.saturating_sub(self.dropped)).unwrap_or(usize::MAX);
        (index <= self.fragments.len()).then_some(index)
    }

    /// The cursor this log holds that `token` is the text of, or `None` when it holds none.
    ///
    /// The text has to be that cursor's OWN: a token naming a cursor id this log holds while
    /// stating another mint instant is not the text that cursor was handed out as, so it names
    /// no cursor here — which is what a token resolves by, since a cursor's record and its
    /// text are the same value ([`MintedCursor`]).
    fn held_cursor(&self, token: &str) -> Option<&HeldCursor> {
        let cursor = self.minted_cursor_of_this_log(token)?;
        self.cursors
            .get(&cursor.cursor_id)
            .filter(|held| held.minted == cursor)
    }

    /// Whether `token` is a cursor THIS log handed out that it no longer holds — a cursor
    /// whose fragment has gone ([`Self::remove_fragment`] forgets a cursor with the media it
    /// named) or one the ceiling on the cursors a log keeps has forgotten
    /// ([`Self::make_room_for_a_cursor`]) — as against text no cursor of this log was ever
    /// minted under, which names nothing at all.
    fn minted_cursor_is_gone(&self, token: &str) -> bool {
        self.minted_cursor_of_this_log(token).is_some() && self.held_cursor(token).is_none()
    }

    /// Whether `token` is a cursor THIS log handed out whose window has closed by `now`: a
    /// resumption credential of this stream that is no longer current, as against text no
    /// cursor of this log was ever minted under.
    ///
    /// Decided from the token alone, because a token states the instant it was minted
    /// ([`continuation_token`]): it holds for a cursor this log still holds and for one it has
    /// re-minted or dropped since, so a window that has closed stays closed however the log's
    /// own cursors have moved.
    fn minted_cursor_has_expired(&self, token: &str, now: SystemTime) -> bool {
        self.minted_cursor_of_this_log(token)
            .is_some_and(|cursor| !cursor.is_live_at(now))
    }

    /// What `token` says about itself, when it is one THIS log really handed out.
    ///
    /// A token is minted from the log's own id, a cursor id that log never reuses
    /// ([`Self::cursor_at`]) and the instant it was handed out at, and it carries a stamp
    /// over all three taken under this log's own key ([`Self::token_key`]) — so a live
    /// log tells a cursor of its own from text that was never minted here, including text
    /// shaped like one of its tokens that names an id it has not handed out or states any
    /// other mint instant for one it has, which names nothing.
    ///
    /// It holds for a cursor this log no longer has any record of, because the stamp is
    /// recomputed from the text rather than looked up: that is what lets a cursor whose media
    /// has gone ([`Self::minted_cursor_is_gone`]) and one whose window has closed
    /// ([`Self::minted_cursor_has_expired`]) still be recognised as this log's own.
    fn minted_cursor_of_this_log(&self, token: &str) -> Option<MintedCursor> {
        minted_cursor(token, self.id, &self.token_key)
            .filter(|cursor| (1..self.next_cursor_id).contains(&cursor.cursor_id))
    }
}

/// The most fragments one stream's media log holds.
///
/// A ceiling on the STORE, not an AWS limit: this emulator holds a stream's media in the
/// process's memory, and a producer may keep ingesting for as long as the emulator runs,
/// so a log that only ever grew would consume the host. It is the same count one ingest
/// request may submit ([`crate::service::matroska::MAX_CLUSTERS_PER_REQUEST`]), so a
/// stream always holds at least a whole session's worth of media.
pub const MAX_STORED_FRAGMENTS_PER_STREAM: usize = 1024;

/// The most media bytes one stream's media log holds, for the same reason.
///
/// One second of the media rate `GetMedia`'s documentation states ("up to 25 megabytes
/// per second"), which is also what bounds one read session and one ingest request — so
/// a stream's whole retained log can still be read back in one session.
pub const MAX_STORED_MEDIA_BYTES_PER_STREAM: usize = 25_000_000;

/// The most continuation cursors one stream's media log holds at once.
///
/// A cursor is two numbers and an id rather than any media ([`HeldCursor`]), so this ceiling
/// sits well above the positions a full log has, as the fragment-number marks' ceiling sits
/// above the number of logs: one read of a full log hands out a cursor per position, a stream
/// is read by as many clients at once as it answers sessions for
/// ([`MAX_OPEN_READ_SESSIONS`]), and a cursor outlives the read that minted it for
/// [`CONTINUATION_TOKEN_LIFETIME`] — so the cursors outstanding at one instant are a multiple
/// of a log's positions rather than one per position. It is what bounds them at all, because
/// nothing about a log's own positions does: a capture-order insert leaves several cursors
/// resuming at ONE position ([`MediaStream::insert_fragment`]), and every call mints the
/// credentials it hands out rather than handing an earlier call's out again
/// ([`MediaStream::cursor_at`]), so a client re-reading one log mints a set per call.
///
/// At the ceiling the cursors whose window has closed go first, then the one handed out
/// longest ago ([`MediaStream::make_room_for_a_cursor`]).
pub const MAX_CURSORS_PER_STREAM_LOG: usize =
    MAX_OPEN_READ_SESSIONS * (MAX_STORED_FRAGMENTS_PER_STREAM + 1);

/// The most stream media logs this store holds at once.
///
/// A ceiling on the STORE for the same reason as the two above, and their global
/// counterpart: those bound what ONE stream holds, while a producer may keep addressing new
/// streams for as long as the emulator runs — and because a log is keyed by the stream's ARN
/// (see [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::streams`]), a stream
/// deleted and created again under one name leaves the previous incarnation's log behind,
/// which no identifier resolves to any more but which would stay resident. Retained media is
/// therefore bounded by this count times [`MAX_STORED_MEDIA_BYTES_PER_STREAM`] rather than
/// by how many streams have been written to.
///
/// When a new log would take the store past it, the log written longest ago goes, together
/// with the cursors that named it: its stream then reads as a stream nothing has been
/// produced to, which is a state every client already handles (a created stream reads empty)
/// and never a missing resource — the stream itself is the control plane's record, which
/// this store neither holds nor removes.
///
/// What goes is the MEDIA. Where the stream's fragment numbering had got to is kept
/// ([`MAX_REMEMBERED_FRAGMENT_NUMBER_MARKS`]), because that number identifies media the
/// stream's other read plane still holds.
pub const MAX_STORED_STREAM_LOGS: usize = 64;

/// The most dropped logs' fragment-number marks this store remembers at once.
///
/// A mark is a stream's ARN and two integers rather than any of its media, so this ceiling
/// sits far above [`MAX_STORED_STREAM_LOGS`]: it is the most streams the Kinesis Video
/// Streams control plane holds at once (that service's own `MAX_STREAMS`), hence the most
/// streams a producer can still be addressing, so every stream that can be produced to
/// again keeps its numbering. Past it the mark whose log was dropped longest ago goes,
/// which is the one likeliest to belong to a stream the control plane no longer holds — a
/// stream nothing can address any more, since its ARN carries the creation instant of an
/// incarnation that is gone.
pub const MAX_REMEMBERED_FRAGMENT_NUMBER_MARKS: usize = control_plane::MAX_STREAMS;

/// The most streams this store meters a `GetMedia` read rate for at once
/// ([`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::read_rates`]).
///
/// A budget is a stream's ARN, a capacity and a count rather than any of its media, so this
/// ceiling sits where [`MAX_REMEMBERED_FRAGMENT_NUMBER_MARKS`] does and for the same reason:
/// it is the most streams the Kinesis Video Streams control plane holds at once, hence the
/// most streams a client can be reading, so every stream that can be read keeps its own rate.
/// At the ceiling the budgets that decide nothing go first — a stream whose capacity has
/// refilled whole and which holds no open session is in exactly the position a stream nothing
/// has read is ([`MediaReadRate::is_idle`]).
pub const MAX_METERED_READ_STREAMS: usize = control_plane::MAX_STREAMS;

/// One fragment as a producer submitted it: the bytes and the facts an ingest records
/// about them, which the two read planes then report.
///
/// Carried as one value because a fragment's bytes and its timestamps are one fact about
/// one fragment: splitting them across an argument list is how a plane ends up recording
/// media under another fragment's instant.
#[derive(Debug, Clone)]
pub struct ProducedFragment {
    /// The media bytes of the fragment, exactly as the producer wrote them.
    pub chunk: Vec<u8>,
    /// When the producer says the fragment was captured.
    pub producer_timestamp: SystemTime,
    /// When this service accepted the fragment.
    pub server_timestamp: SystemTime,
    /// The playback span the fragment covers, which only the archive read plane reports
    /// (`Fragment$FragmentLengthInMilliseconds`).
    pub duration_millis: u64,
}

/// What one media-log write IS: the two rules that differ between a fragment a PRODUCER
/// submitted and a fragment written onto a log exactly as it is given.
///
/// Every fragment this service holds is stored by one writer
/// ([`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment`] and
/// [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::ingest_fragment`] both go
/// through it), so these two rules are stated here, once, instead of once per entry point:
/// a write says which kind it is and the writer does the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaLogWrite {
    /// A fragment a producer submitted to the ingest plane.
    ///
    /// It takes its place in the log at the instant it was captured at, and what the log
    /// keeps is bounded.
    Produced,
    /// A fragment written onto the log exactly as it is given.
    ///
    /// It goes at the END of the log, where a cursor that delivered everything sits, so
    /// the write is the chunk such a cursor resumes with, and the log keeps every fragment
    /// written this way: the writer bounds nothing and reorders nothing, so what the log
    /// holds afterwards is what the caller wrote. That is what makes this the write a log
    /// is SEEDED by — including a log a producer could not have written, which is the only
    /// way to exercise a read of a log whose index order and the order of the stamps a
    /// selector reads disagree.
    AsGiven,
}

impl MediaLogWrite {
    /// The index of `fragments` this write stores a fragment captured at
    /// `producer_timestamp` at.
    ///
    /// A PRODUCED fragment is placed by its capture instant, because that is the order the
    /// log is held in and the order its readers resolve a cursor in
    /// ([`MediaStream::fragments`]): a producer may open a new session whose timecodes name
    /// instants an earlier session already covered — a RELATIVE session restarts its
    /// offsets at 0 — so the fragment takes its place in that order rather than at the end
    /// of the vector, AFTER every fragment captured at the same instant, so fragments of
    /// one instant stay in the order they were received. For an in-order producer, which is
    /// every producer that does not reconnect, that place IS the end of the log.
    fn position(self, fragments: &[Fragment], producer_timestamp: SystemTime) -> usize {
        match self {
            Self::Produced => fragments
                .iter()
                .rposition(|held| held.producer_timestamp <= producer_timestamp)
                .map_or(0, |last| last + 1),
            Self::AsGiven => fragments.len(),
        }
    }

    /// Whether the ceilings on what ONE stream holds bound the log after this write.
    ///
    /// They bound what a PRODUCER grows: this emulator keeps a stream's media in memory and
    /// a producer may ingest for as long as the emulator runs, so once a log is at
    /// [`MAX_STORED_FRAGMENTS_PER_STREAM`] or [`MAX_STORED_MEDIA_BYTES_PER_STREAM`] the
    /// oldest fragments are dropped to make room for the newest. The read planes then
    /// report the fragments the stream still holds, which is what they already do for a
    /// stream nothing has been produced to; a cursor a reader holds survives the drop
    /// ([`MediaStream::dropped`]).
    fn bounds_the_log(self) -> bool {
        matches!(self, Self::Produced)
    }
}

/// Where a stream's fragment numbering had got to when this store dropped its media log.
///
/// A fragment number is STREAM-scoped and increases with write order over the stream's
/// whole lifetime, so a number minted for a stream must never be minted for it again: the
/// stream is the control plane's record, which a dropped log neither removes nor
/// re-creates, and the stream's archive read plane still holds the fragments that took the
/// earlier numbers. Dropping a log therefore gives up the media — what the ceiling is for
/// — and keeps these two numbers.
#[derive(Debug, Clone)]
struct RetiredLog {
    /// The number the next fragment written to the stream gets: the dropped log's
    /// [`MediaStream::next_fragment_number`].
    next_fragment_number: u64,
    /// The write sequence the dropped log carried, so the mark whose log was dropped
    /// longest ago is the first to be forgotten when the store is remembering as many as
    /// [`MAX_REMEMBERED_FRAGMENT_NUMBER_MARKS`] allows.
    retired_at: u64,
}

/// Per-service state for com-amazonaws-kinesisvideomedia-awsacuityinletservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsKinesisvideomediaAwsacuityinletserviceState {
    /// Per-stream fragment logs, keyed by the `StreamARN` the control plane minted for
    /// the stream. NOT a stream registry: an entry here is the media this service holds
    /// for a stream, and a stream with no entry is one nothing has been produced to —
    /// not a stream that does not exist.
    ///
    /// Keyed by the ARN rather than by the `StreamName`, because a name is reusable
    /// while the ARN carries the stream's creation instant: a stream deleted and
    /// created again under one name is a different stream, and must not inherit the
    /// previous incarnation's media or its cursors.
    ///
    /// How many entries this map holds is bounded by [`MAX_STORED_STREAM_LOGS`], as what
    /// one entry holds is bounded by [`MAX_STORED_FRAGMENTS_PER_STREAM`] and
    /// [`MAX_STORED_MEDIA_BYTES_PER_STREAM`] — so the media this store retains is bounded
    /// however many streams a producer addresses.
    pub streams: HashMap<String, MediaStream>,
    /// The fragment-number mark of every stream whose media log this store has dropped
    /// ([`MAX_STORED_STREAM_LOGS`]), keyed by the `StreamARN` that log was held under: the
    /// numbering a log of that stream created again resumes from, so a dropped log costs
    /// the stream its media and never its numbering ([`RetiredLog`]).
    ///
    /// Bounded by [`MAX_REMEMBERED_FRAGMENT_NUMBER_MARKS`], as every other thing this
    /// store grows per stream is bounded.
    retired_logs: HashMap<String, RetiredLog>,
    /// The last log id handed out; `0` means none has been, so an id is always at least
    /// `1` and never collides with the "no log yet" id a log-less stream reports.
    next_stream_id: u64,
    /// The last write sequence number handed out ([`MediaStream::written_at`]), which
    /// orders the logs by how recently each was written.
    next_write_sequence: u64,
    /// What each stream has left of the rate its `GetMedia` calls are served at, keyed by the
    /// `StreamARN` the control plane minted for the stream — the identity this operation's
    /// published rate is stated per ([`MediaReadRate`]).
    ///
    /// Held beside the media logs rather than on one, because a rate is metered for every
    /// registered stream a client reads and a log exists only for a stream something has been
    /// produced to: a read of a stream with no media is metered like any other, and a read
    /// never creates a log.
    ///
    /// Bounded by [`MAX_METERED_READ_STREAMS`], as every other thing this store grows per
    /// stream is bounded.
    read_rates: HashMap<String, MediaReadRate>,
}

impl ComAmazonawsKinesisvideomediaAwsacuityinletserviceState {
    /// The media log of the registered stream `stream_arn` identifies, created empty
    /// when this is the first time it is named.
    ///
    /// Private: a log is not a stream. A stream EXISTS because the control plane
    /// registered it, so nothing outside this store creates a log — the one writer is
    /// [`store_fragment`](Self::store_fragment), which its callers resolve the registered
    /// stream for first.
    fn log_mut(&mut self, stream_arn: &str, stream_name: &str) -> &mut MediaStream {
        // Ids are handed out from 1, so the `0` a stream with no log reports can never
        // be a live log's id, and two streams never share a continuation-token prefix.
        let fresh_id = self.next_stream_id.saturating_add(1);
        // The numbering a log created here starts from. A live log carries its own, so the
        // mark is read only where one is being created, which is also the only place a
        // mark can be held: a log this store dropped gave up the stream's MEDIA, never the
        // point its numbering had reached, so the next fragment of a stream whose log went
        // carries the number AFTER the last one minted for that stream and one number
        // never names two of its chunks. A stream no mark is held for has had nothing
        // produced to it, and its numbering starts at 1.
        let mut next_fragment_number = 1;
        if !self.streams.contains_key(stream_arn) {
            self.next_stream_id = fresh_id;
            // A log this store does not hold yet is one more log, so the global ceiling is
            // enforced here — the one place the number of logs grows.
            self.drop_logs_beyond_the_ceiling();
            // Spent as the log is created, since that log carries the numbering from here.
            next_fragment_number = self
                .retired_logs
                .remove(stream_arn)
                .map_or(1, |retired| retired.next_fragment_number);
        }
        // Stamped on every write, so the log dropped when the ceiling is reached is the one
        // whose producer stopped writing longest ago.
        self.next_write_sequence = self.next_write_sequence.saturating_add(1);
        let written_at = self.next_write_sequence;
        let log = self
            .streams
            .entry(stream_arn.to_string())
            .or_insert_with(|| MediaStream {
                arn: stream_arn.to_string(),
                name: stream_name.to_string(),
                fragments: Vec::new(),
                next_fragment_number,
                id: fresh_id,
                dropped: 0,
                cursors: BTreeMap::new(),
                next_cursor_id: 1,
                token_key: PageTokenKey::new(),
                written_at,
            });
        log.written_at = written_at;
        log
    }

    /// Make room for one more media log: while the store holds as many as
    /// [`MAX_STORED_STREAM_LOGS`] allows, drop the one written longest ago and the cursors
    /// that named it.
    ///
    /// A loop rather than a single removal, so a ceiling lowered between builds settles on
    /// the first write instead of leaving the store over it forever. The log's cursors go
    /// with it, because they are held on the log itself ([`MediaStream::cursors`]): a cursor
    /// into media that is gone resolves to no position, and with the log gone nothing is
    /// left to recognise such a cursor as one minted for this stream
    /// ([`cursor_names_a_dropped_fragment`](Self::cursor_names_a_dropped_fragment)), so the
    /// next call presenting it is answered as the bad argument a token this service cannot
    /// place is.
    ///
    /// The dropped log's fragment NUMBERING is kept
    /// ([`remember_fragment_numbering`](Self::remember_fragment_numbering)): the media goes,
    /// but the numbers it used already name media, so the stream's next fragment takes the
    /// number after them.
    fn drop_logs_beyond_the_ceiling(&mut self) {
        while self.streams.len() >= MAX_STORED_STREAM_LOGS {
            let Some(oldest) = self
                .streams
                .values()
                .min_by_key(|stream| stream.written_at)
                .map(|stream| stream.arn.clone())
            else {
                return;
            };
            let Some(dropped) = self.streams.remove(&oldest) else {
                return;
            };
            self.remember_fragment_numbering(&dropped);
        }
    }

    /// Remember where `dropped`'s fragment numbering had got to, so a producer addressing
    /// that stream again is minted the number after the last one the stream used instead of
    /// one that already names a chunk of it.
    fn remember_fragment_numbering(&mut self, dropped: &MediaStream) {
        self.retired_logs.insert(
            dropped.arn.clone(),
            RetiredLog {
                next_fragment_number: dropped.next_fragment_number,
                retired_at: dropped.written_at,
            },
        );
        // One more remembered mark, so the ceiling on them is enforced here — the one place
        // their number grows.
        while self.retired_logs.len() > MAX_REMEMBERED_FRAGMENT_NUMBER_MARKS {
            let Some(stalest) = self
                .retired_logs
                .iter()
                .min_by_key(|(_, retired)| retired.retired_at)
                .map(|(arn, _)| arn.clone())
            else {
                return;
            };
            self.retired_logs.remove(&stalest);
        }
    }

    /// Store one fragment on the media log of the registered stream `arn`/`name` as the
    /// write `write` is, and answer the fragment number it was minted under.
    ///
    /// The ONE writer of a stream's media log: every fragment this service holds was stored
    /// here, whichever entry point took it
    /// ([`put_fragment`](Self::put_fragment), [`ingest_fragment`](Self::ingest_fragment)).
    /// The write is the same four steps either way — take the stream's log, mint the
    /// stream's next fragment number, build the fragment and store it on the log through
    /// the log's own insert — so a fragment is one chunk of the stream under one number
    /// whoever wrote it, and the two rules the writes differ on are stated once, by
    /// [`MediaLogWrite`], instead of once per entry point.
    ///
    /// The NUMBER comes from the log's own mark, which counts over the stream's whole
    /// lifetime, so one number never names two chunks of one stream however the fragment is
    /// placed. The insert is the log's own, which moves the cursors the write put a fragment
    /// behind: a cursor the insert left where it was would resume past a fragment the session
    /// it names has not been handed ([`MediaStream::insert_fragment`]).
    ///
    /// Private, and resolving nothing: a log is not a stream, so the caller has already
    /// resolved the stream this media belongs to in the control-plane registry
    /// ([`registered_stream_record`]) and hands over the identity that stream is
    /// registered with.
    fn store_fragment(
        &mut self,
        arn: &str,
        name: &str,
        write: MediaLogWrite,
        chunk: Vec<u8>,
        producer_timestamp: SystemTime,
        server_timestamp: SystemTime,
    ) -> String {
        let stream = self.log_mut(arn, name);
        let fragment_number = stream.next_fragment_number.to_string();
        stream.next_fragment_number += 1;
        let position = write.position(&stream.fragments, producer_timestamp);
        stream.insert_fragment(
            position,
            Fragment {
                fragment_number: fragment_number.clone(),
                producer_timestamp,
                server_timestamp,
                chunk,
            },
        );
        if write.bounds_the_log() {
            // Told where the fragment just stored sits: the eviction makes room for THAT
            // write, so that fragment is never what it takes. The cursors that named the
            // fragments which just went are dropped with them, and the rest renumbered, by
            // the log's own removal: a continuation store that outlived the media would be
            // the one piece of per-fragment bookkeeping this ceiling did not bound.
            drop_oldest_beyond_the_ceiling(stream, position);
        }
        fragment_number
    }

    /// Store `chunk` at the END of the media log of the stream `stream_name`/`stream_arn`
    /// names, exactly as it is given, and answer the fragment number it was stored under.
    ///
    /// The media-log half of a produced fragment, written as [`MediaLogWrite::AsGiven`]:
    /// the chunk run `GetMedia` streams, with none of the rules a PRODUCED fragment
    /// carries, so a caller decides for itself what the log ends up holding. The stream it
    /// addresses is resolved in the control-plane registry exactly as a read resolves it,
    /// so media is only ever written to a stream that EXISTS, under the identity that
    /// stream is registered with. `None` when the registry holds no such stream — the
    /// producer side of `ResourceNotFoundException`.
    ///
    /// The write itself is this store's one media-log write, so the fragment is one chunk
    /// of the stream under one minted number exactly as an ingested one is. The ingest
    /// plane writes through [`ingest_fragment`](Self::ingest_fragment) instead, which
    /// records the same fragment on the archive read plane as well.
    ///
    /// The stream is resolved in the region the call is scoped to, since that registry
    /// holds a stream as a per-account, per-region record, so `None` is also what an
    /// identifier names in a region that holds no such stream.
    // Every argument is one value of the fragment this writes or of the stream it
    // addresses, and the two timestamps a produced fragment carries are distinct
    // instants: there is no grouping of them that is not just this list under a name.
    #[allow(clippy::too_many_arguments)]
    pub fn put_fragment<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        region: &str,
        stream_name: Option<&str>,
        stream_arn: Option<&str>,
        chunk: Vec<u8>,
        producer_timestamp: SystemTime,
        server_timestamp: SystemTime,
    ) -> Option<String> {
        let (name, arn) = registered_stream(engine, region, stream_name, stream_arn)?;
        Some(self.store_fragment(
            &arn,
            &name,
            MediaLogWrite::AsGiven,
            chunk,
            producer_timestamp,
            server_timestamp,
        ))
    }

    /// Record one produced fragment on every read plane of the stream
    /// `stream_name`/`stream_arn` names, and answer the fragment number it was stored
    /// under.
    ///
    /// This is the ingest plane's one write. A fragment a producer submits is readable
    /// two ways — as a chunk of the live stream (`GetMedia`, this service's own log) and
    /// as an archived fragment (`ListFragments`, `GetMediaForFragmentList`, the Kinesis
    /// Video Archived Media archive) — and those are two VIEWS of one ingested fragment,
    /// not two fragments: both are written here, from the same bytes, under the same
    /// minted fragment number and the same producer and server timestamps. A read plane
    /// that reported a fragment the other did not would be reporting media nothing
    /// produced.
    ///
    /// The ARCHIVED view is written only while the stream RETAINS data: media is
    /// persisted for later reading for as long as the control plane's
    /// `DataRetentionInHours` says, and a stream at `0` persists none of it, so its
    /// fragments are the live stream's alone ([`archive_fragment`]).
    ///
    /// The fragment number the ingest minted, or `None` when the control-plane registry
    /// holds no such stream — the producer side of `ResourceNotFoundException`.
    ///
    /// WHERE the fragment lands on this service's own log and how much of that log the
    /// stream keeps are what makes this write a PRODUCED one
    /// ([`MediaLogWrite::Produced`]), stated with the write itself rather than here. What
    /// the ARCHIVE holds is bounded by the archive crate itself ([`archive_fragment`]).
    pub fn ingest_fragment<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        region: &str,
        stream_name: Option<&str>,
        stream_arn: Option<&str>,
        produced: ProducedFragment,
    ) -> Option<String> {
        let registered = registered_stream_record(engine, region, stream_name, stream_arn)?;
        // The live-stream view: this store's one media-log write, which mints the number
        // both views carry.
        let fragment_number = self.store_fragment(
            &registered.arn,
            &registered.name,
            MediaLogWrite::Produced,
            produced.chunk.clone(),
            produced.producer_timestamp,
            produced.server_timestamp,
        );
        archive_fragment(
            engine,
            &registered,
            archive::StoredFragment::new(
                fragment_number.clone(),
                produced.producer_timestamp,
                produced.server_timestamp,
                produced.duration_millis,
                produced.chunk,
            ),
        );
        Some(fragment_number)
    }

    /// The fragment number the NEXT fragment received on the stream
    /// `stream_name`/`stream_arn` names will carry.
    ///
    /// A fragment number is minted when the service RECEIVES the fragment, which is why
    /// the acknowledgement stream reports one for a fragment it has not stored yet —
    /// including the acknowledgement of a FAULT found in that fragment, which names the
    /// fragment it was found in. Reading it mints nothing and consumes nothing: the next
    /// fragment stored still takes this number, and a stream nothing has been produced to
    /// yet is not created by the read.
    ///
    /// A stream whose log this store dropped reports the numbering that log had reached,
    /// not `1`: the drop took the media, and the numbers it used still name media on the
    /// stream's archive read plane.
    pub fn received_fragment_number<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        region: &str,
        stream_name: Option<&str>,
        stream_arn: Option<&str>,
    ) -> Option<String> {
        let registered = registered_stream_record(engine, region, stream_name, stream_arn)?;
        Some(self.next_fragment_number(&registered.arn).to_string())
    }

    /// The number the next fragment of the stream `stream_arn` names will be minted under:
    /// its live log's mark, the mark kept for a log this store dropped, or `1` for a stream
    /// nothing has been produced to.
    fn next_fragment_number(&self, stream_arn: &str) -> u64 {
        self.streams
            .get(stream_arn)
            .map(|stream| stream.next_fragment_number)
            .or_else(|| {
                self.retired_logs
                    .get(stream_arn)
                    .map(|retired| retired.next_fragment_number)
            })
            .unwrap_or(1)
    }

    /// The media log held for the stream `arn` identifies, or `None` when nothing has
    /// been produced to that stream.
    pub fn log_by_arn(&self, arn: &str) -> Option<&MediaStream> {
        self.streams.get(arn)
    }

    /// The one stream a `GetMedia` request addresses.
    ///
    /// A stream EXISTS because the Kinesis Video Streams control plane created it, so
    /// the identifier is resolved in that service's registry in the shared engine, and
    /// its record is what the stream's name and ARN are read from — so both planes
    /// answer to the one identity, a stream created a moment ago is readable here, and
    /// a stream the control plane no longer holds is not. The FRAGMENTS are this
    /// service's own log for that stream, empty for a registered stream nothing has
    /// been produced to, and that emptiness is what an empty payload is computed from.
    ///
    /// `None` when the registry holds no stream for this identifier — the one condition
    /// `ResourceNotFoundException` documents ("The stream with the given name does not
    /// exist").
    ///
    /// The control-plane store is locked while this service's own store is already
    /// locked (the caller holds that guard); the control plane never reads this
    /// service's state, so there is no cycle between the two.
    pub fn resolve_stream<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        region: &str,
        stream_name: Option<&str>,
        stream_arn: Option<&str>,
    ) -> Option<ResolvedStream<'_>> {
        let (name, arn) = registered_stream(engine, region, stream_name, stream_arn)?;
        let log = self.streams.get(&arn);
        Some(ResolvedStream {
            id: log.map_or(0, |held| held.id),
            fragments: log.map_or(&[][..], |held| held.fragments.as_slice()),
            next_fragment_number: self.next_fragment_number(&arn),
            name,
            arn,
        })
    }

    /// Whether `token` is a cursor this service MINTED for the stream `stream_arn`
    /// identifies that names a fragment the log has since dropped.
    ///
    /// A token is minted from the log's own id and a cursor id that log never reuses
    /// ([`record_continuation`](Self::record_continuation)), so a live log can still tell a
    /// cursor of its own that has fallen behind what it holds from a token that was never
    /// minted here: the first names a fragment of this stream that is gone, the second names
    /// nothing at all. The cursor itself is no longer held: it went with the fragment it
    /// named ([`MediaStream::remove_fragment`]), which is what keeps the cursors bounded by
    /// the media they describe.
    ///
    /// `false` for a stream this store holds no log for: with no log there is no id to
    /// recognise a token of this stream by, so such a token is indistinguishable from one
    /// this service never minted.
    pub fn cursor_names_a_dropped_fragment(&self, token: &str, stream_arn: &str) -> bool {
        self.streams
            .get(stream_arn)
            .is_some_and(|stream| stream.minted_cursor_is_gone(token))
    }

    /// The token that resumes the stream `stream_arn` identifies at
    /// `next_fragment_index`, minted at `now` and recorded on that stream's log so the next
    /// request resolves it from state.
    ///
    /// Recorded at the POSITION the index names, and MINTED at `now`: a cursor an earlier
    /// call minted at that position is not handed out again, so the token this call hands
    /// back carries the whole of [`CONTINUATION_TOKEN_LIFETIME`] rather than what is left of
    /// an earlier call's window ([`MediaStream::cursor_at`]). The text satisfies the modelled
    /// `ContinuationToken` (`^[a-zA-Z0-9_\.\-]+$`, 1..128).
    ///
    /// `next_fragment_index` is an index into the log AS IT IS NOW. What the log records is
    /// the absolute position that index names, and every mutation of the log moves the
    /// cursors the fragments it shifted carry ([`MediaStream::cursors`]), so the token keeps
    /// naming the first fragment the session it resumes has not been handed — after older
    /// fragments are dropped, and after an earlier-captured fragment is taken into the log
    /// behind it, which is a fragment that session still has to deliver
    /// ([`MediaStream::insert_fragment`]).
    ///
    /// A stream this store holds no log for has no chunk to hand a token out with, so
    /// nothing is recorded for it and the text answered carries a cursor id no log mints,
    /// stamped under a key no log holds: presenting it is the undecodable token it is.
    /// Unreachable from a read, which mints one token per chunk it emits and so always has a
    /// log.
    pub fn record_continuation(
        &mut self,
        stream_arn: &str,
        stream_id: u64,
        next_fragment_index: usize,
        now: SystemTime,
    ) -> String {
        self.streams.get_mut(stream_arn).map_or_else(
            || continuation_token_text(stream_id, 0, now, &PageTokenKey::new()),
            |stream| stream.cursor_at(next_fragment_index, now),
        )
    }

    /// Whether `token` is a cursor this service minted for the stream `stream_arn`
    /// identifies whose window has closed by `now`.
    ///
    /// A continuation token may be presented for [`CONTINUATION_TOKEN_LIFETIME`] from the
    /// instant it was minted, and the token states that instant
    /// ([`continuation_token`]), so this holds whether or not the log still holds the cursor
    /// — which is what lets a read refuse an expired credential with the class the model
    /// declares for it instead of resuming, reporting a fragment that has gone, or reading it
    /// as text this service cannot decode.
    ///
    /// `false` for a stream this store holds no log for: with no log there is no id to
    /// recognise a token of this stream by, so such a token is indistinguishable from one
    /// this service never minted.
    pub fn continuation_token_has_expired(
        &self,
        token: &str,
        stream_arn: &str,
        now: SystemTime,
    ) -> bool {
        self.streams
            .get(stream_arn)
            .is_some_and(|stream| stream.minted_cursor_has_expired(token, now))
    }

    /// The cursor `token` names on the log of the stream `stream_arn` identifies, re-minted as
    /// though it had been handed out `by` earlier, and the text a client holding it would
    /// present; `None` when that log holds no such cursor.
    ///
    /// A token's window runs from the instant it was minted and nothing here sleeps for it, so
    /// this is the state a client that paused between two reads would have found, reached
    /// without pausing — the same reason this store refills a stream's read capacity on
    /// demand ([`refill_read_rates`](Self::refill_read_rates)). It serves nothing and resolves
    /// nothing: the cursor keeps naming the position it was minted for, and only the instant
    /// it says it was minted at moves.
    pub fn aged_continuation_cursor(
        &mut self,
        token: &str,
        stream_arn: &str,
        by: Duration,
    ) -> Option<String> {
        let stream = self.streams.get_mut(stream_arn)?;
        let cursor = stream.held_cursor(token)?.minted;
        let aged = cursor.aged_by(by);
        stream.cursors.get_mut(&cursor.cursor_id)?.minted = aged;
        Some(stream.token_text(aged))
    }

    /// The INDEX a previously minted token resumes at in the log of the stream
    /// `stream_arn` identifies.
    ///
    /// `None` when the token was never minted here, was minted for another stream, or
    /// names a position past that stream's log: a cursor names a position in one
    /// stream's fragment log, so both bindings are enforced here rather than left to
    /// each caller. A cursor exactly at the end of the log is live — it is where the
    /// next fragment will land, so it resumes with an empty payload.
    ///
    /// A token whose own fragment has since been DROPPED is no longer held at all
    /// ([`MediaStream::remove_fragment`]), so it resolves to nothing here rather than
    /// silently resuming somewhere else; that it named a fragment of this stream which is
    /// gone is what
    /// [`cursor_names_a_dropped_fragment`](Self::cursor_names_a_dropped_fragment) answers.
    pub fn continuation(&self, token: &str, stream_arn: &str) -> Option<usize> {
        self.streams.get(stream_arn)?.cursor_index(token)
    }

    /// Meter one `GetMedia` call of the stream `stream_arn` identifies, arriving at `at`:
    /// whether that stream serves it, taking the connection and the call's capacity for it
    /// when it does ([`MediaReadRate::arriving`]).
    ///
    /// Keyed by the stream's ARN, which is what this operation's published rate is stated per
    /// ("per stream"), and resolved in the registry before it is metered — so the rate is
    /// accounted on the stream's one identity whichever identifier the request named, and a
    /// read of a stream nothing has been produced to is metered like any other.
    ///
    /// Every call this ADMITS must give its connection back with
    /// [`finished_read`](Self::finished_read) once the session has been answered, or the
    /// stream is held to be serving it for ever.
    pub fn arriving_read(&mut self, stream_arn: &str, at: Instant) -> ReadAdmission {
        if let Some(metered) = self.read_rates.get_mut(stream_arn) {
            return metered.arriving(at);
        }
        if self.read_rates.len() >= MAX_METERED_READ_STREAMS {
            // Only the budgets still being spent decide anything; see
            // [`MAX_METERED_READ_STREAMS`].
            self.read_rates.retain(|_, metered| !metered.is_idle(at));
        }
        let mut metered = MediaReadRate::fresh(at);
        let admission = metered.arriving(at);
        if self.read_rates.len() < MAX_METERED_READ_STREAMS {
            self.read_rates.insert(stream_arn.to_string(), metered);
        }
        admission
    }

    /// Give back the connection an admitted read held on the stream `stream_arn` identifies:
    /// its session has been answered, so it is no longer one of the sessions a later read is
    /// served beside ([`MediaReadRate::finished`]).
    ///
    /// A stream whose budget the ceiling has since dropped holds no connection to give back,
    /// which is the position a stream nothing has read is in.
    pub fn finished_read(&mut self, stream_arn: &str) {
        if let Some(metered) = self.read_rates.get_mut(stream_arn) {
            metered.finished();
        }
    }

    /// Refill every metered stream's read capacity as of `at`, as the published rate refills
    /// it on the clock ([`MediaReadRate::refilled`]).
    ///
    /// The capacity a stream has is computed from the time since its last admitted read and
    /// nothing here sleeps for it, so this is the state a client that paused between two
    /// reads would have found, reached without pausing — which is what lets a case walk a
    /// TABLE of reads against one stream as that client would, instead of sleeping through
    /// the rate. It spends nothing and serves nothing: a read is metered by
    /// [`arriving_read`](Self::arriving_read) alone, and the sessions each stream is
    /// answering stay where they are.
    pub fn refill_read_rates(&mut self, at: Instant) {
        for metered in self.read_rates.values_mut() {
            metered.refilled(at);
        }
    }
}

/// The one stream a `GetMedia` request addresses: its IDENTITY as the Kinesis Video
/// Streams control plane holds it, with the fragments this service owns for it.
///
/// Read through
/// [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::resolve_stream`] on every
/// call, so a stream the control plane created or removed since the last read is
/// observed by the next one rather than by a copy taken earlier.
#[derive(Debug)]
pub struct ResolvedStream<'a> {
    /// The stream's `StreamName`.
    pub name: String,
    /// The stream's `StreamARN`, which is also the key its media log is held under.
    pub arn: String,
    /// The short, stable id this stream's continuation tokens are built from; `0` for a
    /// stream with no log yet, which carries no fragment and so mints no token (a live
    /// log's id is always at least `1`).
    pub id: u64,
    /// This stream's fragment log, oldest first; empty for a registered stream nothing
    /// has been produced to.
    pub fragments: &'a [Fragment],
    /// The number the stream's NEXT fragment will be minted under, over the stream's whole
    /// lifetime: every number below it has already named a fragment of this stream, whether
    /// or not [`Self::fragments`] still holds that fragment. `1` for a stream nothing has
    /// been produced to.
    pub next_fragment_number: u64,
}

impl ResolvedStream<'_> {
    /// Whether `fragment_number` names a fragment this stream MINTED whose media the log
    /// no longer holds — as against a number no fragment of this stream was ever stored
    /// under, which names nothing on the stream at all.
    ///
    /// A fragment number is minted in write order from `1`
    /// ([`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment`]), so the
    /// numbers this stream has used are exactly the decimal spellings below
    /// [`Self::next_fragment_number`]; one of those the log does not hold is a fragment
    /// that has been dropped off its oldest end. The spelling must be the canonical one
    /// the service mints, since a differently written value is a value no fragment of any
    /// stream answers to.
    #[must_use]
    pub fn names_a_dropped_fragment(&self, fragment_number: &str) -> bool {
        let Ok(number) = fragment_number.parse::<u64>() else {
            return false;
        };
        number >= 1
            && number < self.next_fragment_number
            && number.to_string() == fragment_number
            && !self
                .fragments
                .iter()
                .any(|fragment| fragment.fragment_number == fragment_number)
    }
}

/// The `StreamName` and `StreamARN` the Kinesis Video Streams control plane registry
/// holds for this identifier pair, or `None` when it holds no such stream.
///
/// The registry is that service's state in the SHARED engine, so a stream a client
/// created through `CreateStream` is the very record read here — no copy of it is kept
/// on this side.
///
/// The registry's clock is settled first, so a stream whose removal the control plane
/// already owed (`DeleteStream` fixes that instant) is gone here too: that removal was
/// due at the same instant whether or not anybody called, so it changes nothing a later
/// caller would not have seen anyway.
///
/// A stream whose delete the control plane has ACCEPTED is resolved by nothing here:
/// "This method marks the stream for deletion, and makes the data in the stream
/// inaccessible immediately" (`DeleteStream`), so the media of a record the registry holds
/// as marked for deletion stops being served at the instant the delete was accepted rather
/// than at the instant the clock gets round to removing the record
/// ([`registered_stream_record`]). Any other status is resolved as it stands: a stream the
/// control plane is still creating carries no accepted delete, and its readability is that
/// plane's own question, not this one.
fn registered_stream<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    stream_name: Option<&str>,
    stream_arn: Option<&str>,
) -> Option<(String, String)> {
    let stream = registered_stream_record(engine, region, stream_name, stream_arn)?;
    Some((stream.name, stream.arn))
}

/// The region this request is scoped to, from its SigV4 credential scope.
///
/// Every resolution of a stream on this plane is read in it: the Kinesis Video Streams
/// control plane holds a stream as a per-account, per-region record, so an identifier a
/// media call carries names a stream of the region the call was scoped to and of no
/// other. Read through the control plane's own reader, so the two services read one
/// credential scope the one way.
pub fn request_region(parts: &::http::request::Parts) -> String {
    control_plane::request_region(parts)
}

/// The resource an IAM decision about a media call is taken on: the `StreamARN` of the
/// stream the request addresses.
///
/// The control-plane registry holds the one ARN both planes address a stream by, so that
/// ARN is what a policy's `Resource` element is matched against whenever the identifier
/// resolves. For an identifier the registry does not hold there is no ARN to state — a
/// stream's ARN carries the creation instant the control plane assigned it, which an
/// unregistered name has none of — so the decision is taken on the identifier the request
/// carried, which is everything the request said about the resource. Either way the
/// decision is taken before anything about the stream is reported, so a caller IAM refuses
/// learns nothing about whether the stream is there.
pub fn addressed_stream_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    stream_name: Option<&str>,
    stream_arn: Option<&str>,
) -> String {
    registered_stream(engine, region, stream_name, stream_arn)
        .map(|(_, arn)| arn)
        .or_else(|| stream_arn.or(stream_name).map(str::to_string))
        .unwrap_or_default()
}

/// What the Kinesis Video Streams control plane holds for one stream: its identity, and
/// the two configured values this service's planes carry about the stream itself rather
/// than about the media produced to it — the media type a consumer of the stream reads
/// off the control plane's own report, and the retention that decides whether the media
/// is archived at all.
///
/// Read on every call, never cached, for the reason [`registered_stream`] gives.
#[derive(Debug, Clone)]
struct RegisteredStream {
    /// The registered `StreamName`.
    name: String,
    /// The registered `StreamARN`.
    arn: String,
    /// The stream's `MediaType`, empty when the stream was created without one.
    media_type: String,
    /// The stream's retention AS OF THIS CALL, in hours.
    data_retention_in_hours: u32,
}

/// The stream the control-plane registry holds for this identifier pair, or `None` when
/// it holds none. The one resolver behind every read and every write here — see
/// [`registered_stream`] for why the registry, and not a copy of it, decides.
fn registered_stream_record<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    stream_name: Option<&str>,
    stream_arn: Option<&str>,
) -> Option<RegisteredStream> {
    let registry = control_plane::service_state(engine)?;
    let mut registry = registry.lock();
    registry.settle_clock();
    let stream = registry
        .region(region)
        .resolve(stream_name, stream_arn)
        .ok()?;
    // The data plane stops serving a stream as the CONTROL plane accepts its delete, not
    // when the clock finishes removing the record: a delete "makes the data in the stream
    // inaccessible immediately", and the record stays in the registry for the whole span
    // the removal is owed over, so a read or a write that resolved it there would go on
    // serving the media of a stream whose delete has already been accepted with a 200. The
    // mark is the control plane's own
    // ([`control_plane::Stream::marked_for_deletion`]), and a stream that carries it is
    // resolved here exactly as one the registry no longer holds at all: both are the
    // missing resource `ResourceNotFoundException` names, on the read side and on the
    // producer side alike.
    if stream.marked_for_deletion() {
        return None;
    }
    Some(RegisteredStream {
        name: stream.stream_name.clone(),
        arn: stream.stream_arn.clone(),
        media_type: stream.media_type.clone().unwrap_or_default(),
        data_retention_in_hours: u32::try_from(stream.data_retention_in_hours).unwrap_or_default(),
    })
}

/// Record one ingested fragment in the Kinesis Video Archived Media archive of
/// `registered`, so the archive read plane reports the fragment this service's media log
/// just took.
///
/// The archive entry is created on first ingest and re-created whenever the stream's
/// registered ARN has changed, because an ARN carries the stream's creation instant: a
/// stream deleted and created again under one name is a different stream and must not
/// inherit the previous incarnation's fragments. The stream's `MediaType` and retention
/// are re-read from the registry on every ingest, so the archive reports what the
/// control plane holds now.
///
/// NOTHING is archived for a stream the registry holds with a `DataRetentionInHours` of
/// `0`: media is persisted for later reading only while a stream retains data, so such a
/// stream's fragments live on this service's own log alone — which still takes them, and
/// still serves them to a real-time `GetMedia` read — and in no archive.
///
/// The archive store is locked while this service's own store is already locked (the
/// caller holds that guard); the archive read plane never reads this service's state, so
/// there is no cycle between the two. A missing archive store is not an error here: the
/// fragment is still on this service's own log, and an emulator assembled without the
/// archive plane has no reader for it.
///
/// What the archive HOLDS is bounded by the archive crate itself, inside its
/// `append_fragment` — the one site that grows it — so the two planes' ceilings are each
/// stated by the store they bound rather than by this writer.
fn archive_fragment<Eng: Send + Sync + 'static>(
    engine: &Eng,
    registered: &RegisteredStream,
    fragment: archive::StoredFragment,
) {
    if registered.data_retention_in_hours == 0 {
        return;
    }
    let Some(store) = archive::service_state(engine) else {
        return;
    };
    let mut store = store.lock();
    let held = store
        .streams
        .get(&registered.name)
        .is_some_and(|held| held.arn == registered.arn);
    if held {
        if let Some(stream) = store.streams.get_mut(&registered.name) {
            stream.media_type = registered.media_type.clone();
            stream.data_retention_in_hours = registered.data_retention_in_hours;
        }
    } else {
        store.put_stream(archive::ArchivedStream {
            name: registered.name.clone(),
            arn: registered.arn.clone(),
            data_retention_in_hours: registered.data_retention_in_hours,
            media_type: registered.media_type.clone(),
            archive_content_type: archive::ARCHIVE_CONTENT_TYPE.to_string(),
            codec_private_data: None,
            fragments: Vec::new(),
        });
    }
    store.append_fragment(&registered.name, fragment);
}

/// Drop the oldest fragments of `stream` until the log is inside the ceilings
/// [`MAX_STORED_FRAGMENTS_PER_STREAM`] and [`MAX_STORED_MEDIA_BYTES_PER_STREAM`] set,
/// counting what went in [`MediaStream::dropped`] so a cursor still names the fragment it
/// was minted for.
///
/// The fragment the write just stored, which `just_stored` is the index of, is never
/// dropped, however large it is: the eviction is what makes ROOM for that write, and a
/// stream that holds nothing a producer just wrote would report media it never took —
/// the ingest plane acknowledges it `PERSISTED` and the stream's archive read plane
/// reports it, so `GetMedia` must serve it too. The log is ordered by capture instant,
/// not by write order, so that fragment is not always the LAST element: a reconnecting
/// session names instants an earlier session already covered, and its fragment can take
/// any position, the oldest end included. One fragment of its own is therefore the floor,
/// and the per-request ceiling
/// ([`crate::service::matroska::MAX_INGESTED_BYTES_PER_REQUEST`]) is what bounds that one.
///
/// What goes is the oldest fragment that is not that one: while it sits at the oldest end
/// itself, the fragment BEHIND it goes instead, and that removal does not move the oldest
/// end — so [`MediaStream::dropped`] counts only what left the front. Either way the
/// removal is the log's own ([`MediaStream::remove_fragment`]), so the cursor that named
/// the fragment which went goes with it and every other cursor keeps naming its own
/// fragment.
fn drop_oldest_beyond_the_ceiling(stream: &mut MediaStream, mut just_stored: usize) {
    let mut bytes: usize = stream
        .fragments
        .iter()
        .map(|fragment| fragment.chunk.len())
        .sum();
    while stream.fragments.len() > MAX_STORED_FRAGMENTS_PER_STREAM
        || (bytes > MAX_STORED_MEDIA_BYTES_PER_STREAM && stream.fragments.len() > 1)
    {
        // Both ceilings above leave at least two fragments held whenever they bind, so
        // there is always one to drop that the write did not just store. A ceiling low
        // enough to leave only that one is the floor, and the loop stops there rather
        // than dropping it.
        let at = usize::from(just_stored == 0);
        if at >= stream.fragments.len() {
            break;
        }
        let dropped = stream.remove_fragment(at);
        bytes = bytes.saturating_sub(dropped.chunk.len());
        if at == 0 {
            // The log's oldest end moved: one fragment left the front, so every held
            // fragment is one index closer to it, the just-stored one included.
            just_stored = just_stored.saturating_sub(1);
        }
    }
}

/// `t` as milliseconds since the Unix epoch (negative before it), the unit Kinesis
/// Video Streams reports its `AWS_KINESISVIDEO_*_TIMESTAMP` MKV tags in.
///
/// One ingest records one fragment on BOTH read planes of a stream
/// ([`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::ingest_fragment`]), and both
/// report that fragment's instants in this unit, so the reading is stated ONCE — by the
/// sibling read plane's [`archive::epoch_millis`], which is also the inverse of the
/// [`archive::from_epoch_millis`] this crate's ingest builds those instants with — rather
/// than by a second conversion here that could drift from it.
#[must_use]
pub fn epoch_millis(t: SystemTime) -> i64 {
    archive::epoch_millis(t)
}

/// The ONE sentence this service answers a `None` from [`service_state`] with, for either
/// route of this endpoint.
///
/// An emulator assembled without this service's store cannot serve a read or take an
/// ingest, and that is a fault of the emulator itself: it is neither a limit the caller
/// reached nor anything wrong with the request, so both routes state it as this service's
/// own internal failure — the modelled read through
/// [`crate::scaffolded::Scaffolded::internal_failure`], the ingest front end through its
/// own error envelope ([`crate::service::put_media`]) — and neither claims the operation
/// is unimplemented.
pub const STORE_UNAVAILABLE_MESSAGE: &str = "The media store is unavailable.";

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a server error carrying [`STORE_UNAVAILABLE_MESSAGE`], never with a
/// fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsKinesisvideomediaAwsacuityinletserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsKinesisvideomediaAwsacuityinletserviceState>)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant the cases below are built around: a fixed point on the epoch clock, so no
    /// case depends on when it ran.
    const NOW_MILLIS: u64 = 1_761_000_000_000;

    fn at(millis: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
    }

    /// A media log holding nothing, as [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::log_mut`]
    /// creates one.
    fn empty_log() -> MediaStream {
        MediaStream {
            arn: "arn:aws:kinesisvideo:us-east-1:000000000000:stream/probe/1".to_string(),
            name: "probe".to_string(),
            fragments: Vec::new(),
            next_fragment_number: 1,
            id: 1,
            dropped: 0,
            cursors: BTreeMap::new(),
            next_cursor_id: 1,
            token_key: PageTokenKey::new(),
            written_at: 1,
        }
    }

    /// One fragment carrying no media: these cases are about the cursors a log keeps, not
    /// about what it serves.
    fn fragment(number: u64, captured_at: SystemTime) -> Fragment {
        Fragment {
            fragment_number: number.to_string(),
            producer_timestamp: captured_at,
            server_timestamp: captured_at,
            chunk: Vec::new(),
        }
    }

    /// RULE: what one log KEEPS of the cursors it has handed out is bounded by
    /// [`MAX_CURSORS_PER_STREAM_LOG`], however many are minted and wherever a producer's
    /// capture instants place its fragments — the positions of the log do not bound them,
    /// because an insert leaves every cursor it moved resuming at the one fragment it stored.
    /// At the ceiling the cursor handed out longest ago is what goes, and the newest keeps
    /// resuming where it was minted.
    #[test]
    fn the_cursors_one_log_keeps_are_bounded_however_many_are_minted() {
        let now = at(NOW_MILLIS);
        let mut log = empty_log();
        // Each round stores one fragment at the OLDEST end — the capture-order insert that
        // leaves every cursor already handed out resuming at that fragment — and then hands
        // one more cursor out at the end of the log, a position no cursor names any more. So
        // every round mints a cursor while the log's own positions hold at most one.
        let rounds = MAX_CURSORS_PER_STREAM_LOG + 64;
        let mut handed: Vec<String> = Vec::with_capacity(rounds);
        for round in 0..rounds {
            log.insert_fragment(0, fragment(round as u64 + 1, now));
            let end = log.fragments.len();
            handed.push(log.cursor_at(end, now));
            assert!(
                log.cursors.len() <= MAX_CURSORS_PER_STREAM_LOG,
                "round {round}: a log must keep at most {MAX_CURSORS_PER_STREAM_LOG} cursors, \
                 got {}",
                log.cursors.len()
            );
        }
        let newest = handed.last().cloned().unwrap_or_default();
        assert_eq!(
            log.cursor_index(&newest),
            Some(log.fragments.len()),
            "case \"past the ceiling\": the cursor handed out last must still resume where it \
             was minted, the end of the log"
        );
        let oldest = handed.first().cloned().unwrap_or_default();
        assert!(
            log.minted_cursor_is_gone(&oldest),
            "case \"past the ceiling\": the cursor handed out longest ago must be forgotten, \
             and read as a cursor of this log whose media it can no longer resume"
        );
    }

    /// RULE: a cursor whose own window has closed is forgotten before a live one is, since a
    /// read presenting it is refused from the token's own text and it resumes nothing.
    #[test]
    fn a_closed_window_cursor_goes_before_a_live_one() {
        let mut log = empty_log();
        // Every cursor but the last is handed out a whole window before the mint that finds
        // the log at its ceiling, so each of them is past its own window by then.
        let stale = at(NOW_MILLIS);
        let now = stale + CONTINUATION_TOKEN_LIFETIME;
        let mut handed: Vec<String> = Vec::new();
        for round in 0..MAX_CURSORS_PER_STREAM_LOG {
            log.insert_fragment(0, fragment(round as u64 + 1, stale));
            let end = log.fragments.len();
            handed.push(log.cursor_at(end, stale));
        }
        assert_eq!(
            log.cursors.len(),
            MAX_CURSORS_PER_STREAM_LOG,
            "setup: the log must be at its cursor ceiling"
        );
        let end = log.fragments.len();
        let live = log.cursor_at(end, now);
        assert_eq!(
            log.cursors.len(),
            1,
            "case \"a window closed\": every cursor past its window must go, got {} held",
            log.cursors.len()
        );
        assert_eq!(
            log.cursor_index(&live),
            Some(end),
            "case \"a window closed\": the cursor just handed out must resume at the end of \
             the log"
        );
        for (round, token) in handed.iter().enumerate() {
            assert!(
                log.minted_cursor_is_gone(token),
                "case \"a window closed\": the cursor of round {round} was past its window, so \
                 the log must no longer hold it"
            );
        }
    }

    /// RULE: the token a call is handed states THAT call's instant, so the whole of
    /// [`CONTINUATION_TOKEN_LIFETIME`] is left of it — a cursor an earlier call minted at the
    /// same position is not handed out a second time, however much of its own window is still
    /// open, and the earlier text keeps resuming where it was minted for the client it went
    /// to.
    #[test]
    fn a_token_handed_out_states_the_instant_the_call_handing_it_out_read() {
        let lifetime = CONTINUATION_TOKEN_LIFETIME;
        let millisecond = Duration::from_millis(1);
        // Rows differ along how long after the first call the second one resolves to the same
        // position: the same instant, the next millisecond, half the window, its last
        // millisecond — where the earlier cursor has almost none of its window left — the
        // instant that window closes, and well past it.
        let gaps = [
            Duration::ZERO,
            millisecond,
            lifetime / 2,
            lifetime - millisecond,
            lifetime,
            lifetime * 2,
        ];
        for gap in gaps {
            let case = format!("a second read {gap:?} later");
            let mut log = empty_log();
            log.insert_fragment(0, fragment(1, at(NOW_MILLIS)));
            let first_at = at(NOW_MILLIS);
            let second_at = first_at + gap;
            let end = log.fragments.len();
            let first = log.cursor_at(end, first_at);
            let second = log.cursor_at(end, second_at);
            assert_ne!(
                second, first,
                "case {case:?}: the second call must be handed a token of its own, got the one \
                 the first call minted"
            );
            let handed = minted_cursor(&second, log.id, &log.token_key).unwrap_or_else(|| {
                panic!("case {case:?}: {second:?} must be a token of this log")
            });
            assert!(
                handed.is_live_at(second_at + lifetime - millisecond),
                "case {case:?}: the token handed out must still be presentable a millisecond \
                 before a whole window after the call that handed it out, and it states \
                 {handed:?}"
            );
            assert!(
                !handed.is_live_at(second_at + lifetime),
                "case {case:?}: the token handed out must be presentable for the window and no \
                 longer, and it states {handed:?}"
            );
            assert_eq!(
                log.cursor_index(&second),
                Some(end),
                "case {case:?}: the token handed out must resume at the position it was minted \
                 for"
            );
            assert_eq!(
                log.cursor_index(&first),
                Some(end),
                "case {case:?}: the first call's own token must still resume where it was \
                 minted — minting here takes nothing from the client holding it"
            );
        }
    }
}
