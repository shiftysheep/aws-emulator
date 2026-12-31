Issue-Source: trace-sweep-divergence
Issue-Trace: mediatailor-source-location-vod-and-live-sources
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediatailor-source-location-vod-and-live-sources mediatailor-channel-policy-and-output-update mediatailor-function-mapping-blocks-function-delete mediatailor-function-sequential-executor-runtime
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor|DeleteSourceLocation|4xx->2xx|$
Issue-Key: mediatailor|DeleteSourceLocation|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mediatailor|DeleteSourceLocation|4xx->2xx|status
Issue-Key: mediatailor|DescribeChannel|2xx->2xx|$.CreationTime
Issue-Key: mediatailor|DescribeChannel|2xx->2xx|$.LastModifiedTime
Issue-Key: mediatailor|DescribeChannel|2xx->2xx|$.Outputs[*].HlsPlaylistSettings.ManifestWindowSeconds
Issue-Key: mediatailor|DeleteFunction|4xx->4xx|$.message
Issue-Key: mediatailor|DeleteFunction|4xx->4xx|status
Issue-Key: mediatailor|CreateSourceLocation|2xx->2xx|$.CreationTime
Issue-Key: mediatailor|CreateSourceLocation|2xx->2xx|$.LastModifiedTime
Issue-Key: mediatailor|DescribeSourceLocation|2xx->2xx|$.CreationTime
Issue-Key: mediatailor|DescribeSourceLocation|2xx->2xx|$.HttpConfiguration.BaseUrl
Issue-Key: mediatailor|DescribeSourceLocation|2xx->2xx|$.LastModifiedTime
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# mediatailor: resource state diverges - referential-integrity delete guards missing or misworded, updates not persisted, timestamps mis-shaped (5 causes)

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSourceLocation

## Description
MediaTailor's stored resource state diverges from AWS in three ways the corpus exercises: a delete that AWS refuses because the resource is still referenced succeeds (and the one delete guard that does fire answers the wrong status and sentence), accepted updates are not written back, and timestamp members are serialized in a shape the recordings do not hold. 5 causes.

Cause 1 of 5: DeleteSourceLocation destroys a source location that still has VOD sources.
AWS: Smithy: DeleteSourceLocation DELETE /sourceLocation/{SourceLocationName}. A source location with at least one VOD source attached cannot be deleted; the recorded response is 400 with an `x-amzn-errortype` header and a body carrying `requestId` and `message` = "SourceLocation: <sourceLocationName> delete failed. There is at least one Vod-source referring this SourceLocation. Please delete any such Vod-sources and try again." Fixed text: "SourceLocation: ", " delete failed. There is at least one Vod-source referring this SourceLocation. Please delete any such Vod-sources and try again."; the one variable part is the source-location name from the request URI.
Emulator: 200 with an EMPTY body and no x-amzn-errortype header - the delete is accepted.
Why: the referential-integrity guard is absent, so the emulator lets a client orphan its VOD sources; a client that relies on the refusal to detect "children still exist" proceeds as if the estate were clean, and the subsequent VOD-source reads diverge from AWS.
Fix: DeleteSourceLocation's handler - refuse while any VOD source (and likewise any live source) references the location, before touching state.
Traces: mediatailor-source-location-vod-and-live-sources#task#12.

Cause 2 of 5: DeleteFunction's in-use refusal answers 400 instead of 409 and rewords the message.
AWS: Smithy: DeleteFunction DELETE /function/{FunctionId}. When the function is referenced by a playback configuration's FunctionMapping, the recorded response is 409 with `message` = "Cannot delete function '<functionId>' because it is used by playback configurations: <names>". Fixed text: "Cannot delete function '", "' because it is used by playback configurations: "; variable parts: the FunctionId from the request URI (single-quoted) and the comma-separated names of the referencing playback configurations, taken from state.
Emulator: 400 with its own sentence "Function <functionId> is still referenced by playback configuration <name>. Remove all references before deleting."
Why: the status is the load-bearing part - a client retrying on 409 (conflict) but failing fast on 400 (bad request) takes the wrong branch, and the message shares no fixed text with AWS's, so message-matching also fails.
Fix: DeleteFunction's handler - raise the conflict error class (HTTP 409) and emit AWS's sentence, listing every referencing configuration.
Traces: mediatailor-function-mapping-blocks-function-delete#task#4; mediatailor-function-sequential-executor-runtime#task#6.

Cause 3 of 5: UpdateChannel's output settings are not persisted - DescribeChannel reads back the pre-update value.
AWS: Smithy: UpdateChannel PUT /channel/{ChannelName} takes Outputs (@required) and DescribeChannel GET /channel/{ChannelName} returns Outputs with HlsPlaylistSettings.ManifestWindowSeconds. An accepted update is durable: the subsequent describe returns the submitted ManifestWindowSeconds.
Emulator: the update is accepted with 200, but the following DescribeChannel returns the value the channel was CREATED with, not the updated one (replay: Outputs[0].HlsPlaylistSettings.ManifestWindowSeconds expected 60, got 30).
Why: every write-then-read client sees a stale channel; an operator who widens the manifest window observes the change silently reverted.
Fix: UpdateChannel's state write - replace the stored Outputs (and the rest of the updatable members) on the channel record rather than leaving the create-time projection in place.
Traces: mediatailor-channel-policy-and-output-update#task#9.

Cause 4 of 5: UpdateSourceLocation's HttpConfiguration is not persisted either.
AWS: Smithy: UpdateSourceLocation PUT /sourceLocation/{SourceLocationName} takes HttpConfiguration (@required); DescribeSourceLocation returns HttpConfiguration.BaseUrl. The accepted update is durable.
Emulator: DescribeSourceLocation after the update returns the create-time BaseUrl, not the updated one (replay: expected 'https://example.org', got 'https://example.com').
Why: same class of defect as cause 3, on a different resource - the source location keeps pointing at the old origin, so content requests would be served from the wrong base URL.
Fix: UpdateSourceLocation's state write.
Traces: mediatailor-source-location-vod-and-live-sources#task#3.

Cause 5 of 5: CreationTime / LastModifiedTime are serialized with sub-second float precision the recordings do not hold.
AWS: Smithy: CreateSourceLocationResponse / DescribeSourceLocationResponse / DescribeChannelResponse model CreationTime and LastModifiedTime as __timestampUnix with @timestampFormat epoch-seconds. The replay asserts the SHAPE of these members (value not asserted) and the emulator's rendering does not match it.
Emulator: emits a float carrying microseconds, e.g. 1798577528.183023 / 1798577538.0708787, on CreateSourceLocation, DescribeSourceLocation and DescribeChannel.
Why: a client deserializing MediaTailor timestamps against the recorded shape mis-parses or loses the value; the concrete instant is per-run and is NOT the requirement - the serialized shape of an epoch-seconds timestamp is.
Fix: the mediatailor timestamp serializer for __timestampUnix members, applied to every operation that returns CreationTime/LastModifiedTime.
Traces: mediatailor-source-location-vod-and-live-sources#task#1 and #task#3; mediatailor-channel-policy-and-output-update#task#9.

## Evidence
1) DeleteSourceLocation, mediatailor-source-location-vod-and-live-sources#task#12:
   status: expected 400, got 200
   $: empty_body (expected {'requestId': <per-run>, 'message': 'SourceLocation: <name> delete failed. There is at least one Vod-source referring this SourceLocation. Please delete any such Vod-sources and try again.'}, got {})
   $headers.x-amzn-errortype: missing (expected present, got None)

2) DeleteFunction, mediatailor-function-mapping-blocks-function-delete#task#4 (2 steps affected):
   status: expected 409, got 400
   expected $.message = "Cannot delete function '<functionId>' because it is used by playback configurations: <configName>"
   actual   $.message = 'Function <functionId> is still referenced by playback configuration <configName>. Remove all references before deleting.'

3) DescribeChannel, mediatailor-channel-policy-and-output-update#task#9 (200->200):
   $.Outputs[0].HlsPlaylistSettings.ManifestWindowSeconds: expected 60, got 30 (the value UpdateChannel submitted vs the create-time value)

4) DescribeSourceLocation, mediatailor-source-location-vod-and-live-sources#task#3 (200->200):
   $.HttpConfiguration.BaseUrl: expected 'https://example.org', got 'https://example.com' (the value UpdateSourceLocation submitted vs the create-time value)

5) Timestamp shape, 200->200 on three operations:
   CreateSourceLocation (mediatailor-source-location-vod-and-live-sources#task#1): $.CreationTime / $.LastModifiedTime value_mismatch, got 1798577528.183023
   DescribeSourceLocation (#task#3): same members, got 1798577528.183023
   DescribeChannel (mediatailor-channel-policy-and-output-update#task#9): got 1798577538.0708787
   The instants themselves are per-run and not asserted; the shape is.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a source location, attach a VOD source to it, then DELETE /sourceLocation/{name} -> fixture mediatailor-source-location-vod-and-live-sources, step task#12. The emulator answers 200 with an empty body instead of the 400 refusal naming the referring VOD sources.
3. Cause 2: PUT a function, reference it from a playback configuration's FunctionMapping, then DELETE /function/{functionId} -> mediatailor-function-mapping-blocks-function-delete#task#4. Observe 400 with the emulator's own sentence instead of 409 with AWS's.
4. Cause 3: create a channel with HlsPlaylistSettings.ManifestWindowSeconds = 30, PUT /channel/{name} with 60, then GET /channel/{name} -> mediatailor-channel-policy-and-output-update#task#9. The describe still reports 30.
5. Cause 4: create a source location with HttpConfiguration.BaseUrl https://example.com, PUT /sourceLocation/{name} with https://example.org, then GET /sourceLocation/{name} -> mediatailor-source-location-vod-and-live-sources#task#3. The describe still reports https://example.com.
6. Cause 5: inspect CreationTime / LastModifiedTime in the 200 bodies of mediatailor-source-location-vod-and-live-sources#task#1 and #task#3 and of mediatailor-channel-policy-and-output-update#task#9 - each is an epoch float carrying microseconds.
