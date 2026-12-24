Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 3cc807519e061a85f1a2d8a2faa31b2ceb92b79f

# DeleteStream only marks the record: the stream's media stays readable for the whole STREAM_DELETION_SPAN, though the operation's own doc says the data becomes inaccessible immediately

_Filed: 2026-12-23T05:50:59Z_
_Operation: DeleteStream | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3cc807519e061a85f1a2d8a2faa31b2ceb92b79f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteStream`'s modeled documentation states TWO effects: the record is marked for deletion AND "the data in the stream [is made] inaccessible immediately". The handler implements only the first. It writes `status = DELETING`, clears `activates_at` and sets `deletes_at = now + STREAM_DELETION_SPAN` (3 s), and does nothing else; the record stays in both of the region's indexes and `RegionStore::resolve` reads no status at all, so every resolver of this store keeps finding the stream for the whole span. The stream's media therefore keeps being served after the delete has been accepted with a 200, and only becomes inaccessible once the clock removes the record — i.e. about three seconds later, not "immediately".

The handler's own module header quotes the full sentence as the statement of what this operation does, and the `## Behaviour` list underneath it then describes only the marking half; nothing in the handler, in `settle_clock`, or in any helper this crate owns makes the stream's data unreachable at accept time.

This is not behaviour the crate never attempts: the sibling delete on the channel surface does exactly this propagation at accept time, with a comment naming precisely this hazard (a data plane that "goes on serving a channel the control plane has accepted the delete of"). The media plane that serves a stream's fragments resolves it through this very store and explicitly defers the decision back here, saying in so many words that a read of a stream "already marked for deletion" is the control plane's business and not its own. So neither side acts, and the accepted delete leaves the data readable.

## Evidence

MODEL — `smithy_query(query="doc", shape="DeleteStream")`:
  "This method marks the stream for deletion, and makes the data in the stream inaccessible immediately."

THE HANDLER QUOTES THAT SENTENCE AS ITS OWN — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/delete_stream.rs:4-5:
  "//! Marks the stored stream a `StreamARN` names for deletion: \"This method marks the stream for deletion, and makes the data in the stream inaccessible immediately.\""
and the `## Behaviour` list under it (lines 9-28) covers only the marking, the status gate, the mapping interlock and the version guard — the data is never mentioned again.

WHAT THE CODE ACTUALLY DOES — src/ops/delete_stream.rs:286-289:
  "stream.status = crate::state::STATUS_DELETING.to_string();
   stream.activates_at = None;
   stream.deletes_at = Some(::std::time::Instant::now() + crate::state::STREAM_DELETION_SPAN);"
and nothing more before `Ok(DeleteStreamOutput {})` (line 291).

THE RECORD STAYS FULLY RESOLVABLE — src/state.rs:1454-1471 (`RegionStore::resolve`) matches on the identifier pair and ends with `self.streams.get(&name).ok_or(LookupError::NotFound)`; no status is read. The window is src/state.rs:324: "pub const STREAM_DELETION_SPAN: Duration = Duration::from_secs(3);"

THE SIBLING DELETE IN THIS SAME CRATE DOES PROPAGATE — src/ops/delete_signaling_channel.rs:281-294:
  "// The channel's DATA plane stops serving as this call accepts the delete, rather than when the clock finishes removing the record: ... a channel being deleted is not one of them — otherwise `GetIceServerConfig` goes on serving a channel the control plane has accepted the delete of."
  followed by `forget_channel_of(&*self.engine, &input.channel_arn)`.

THE DOWNSTREAM READER DEFERS THE DECISION BACK HERE — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/state.rs:1220-1223:
  "/// The record's `Status` is not read: a stream is resolved whatever status the control plane holds it in, so whether a read of a stream that is still creating (or already marked for deletion) should be refused belongs with the stream-state work on the control plane, not here."
  (its resolver, same file lines 1288-1300, calls `registry.region(region).resolve(stream_name, stream_arn)` and returns the record.)

TEST COVERAGE — nothing pins readability during the window: the media suite deliberately jumps past it before asserting 404. services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/tests/all/control_plane_stream_reads.rs:247-261 (`expire_deletion`: "this only moves that instant to now, so the test reads the state a caller arriving after the span would have seen, without sleeping through it"), called at line 597 before the `a_missing_resource_is_only_a_stream_the_registry_does_not_hold` rows assert 404. This crate's own tests/all/stream_deletion_state.rs contains no assertion about the stream's data at all (no match for `GetMedia`/`inaccessible`/`DataEndpoint`).

## Steps to Reproduce

1. POST /createStream with {"StreamName":"probe","DataRetentionInHours":24} and poll /describeStream until StreamInfo.Status is ACTIVE.
2. POST /getDataEndpoint with {"StreamName":"probe","APIName":"PUT_MEDIA"} and produce one fragment to the announced endpoint, then discover the GET_MEDIA endpoint the same way.
3. POST /deleteStream with {"StreamARN":"<the ARN the create returned>"} — answered HTTP 200, and /describeStream now reports Status DELETING.
4. Immediately (inside crate::state::STREAM_DELETION_SPAN, 3 s) call GetMedia for the same stream on its discovered endpoint: the media plane resolves the record through this store (its resolver reads no status), so the fragment is still served instead of the data being inaccessible.
5. Wait past the span and repeat the GetMedia call: now the record is gone from the store and the read is ResourceNotFoundException (404) — so the data became inaccessible after the span rather than "immediately", as DeleteStream's own quoted documentation states.
