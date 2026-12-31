Issue-Source: trace-sweep-divergence
Issue-Trace: mediatailor-source-location-vod-and-live-sources
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediatailor-source-location-vod-and-live-sources mediatailor-channel-policy-and-output-update
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor|DescribeVodSource|4xx->4xx|$.message
Issue-Key: mediatailor|DescribeLiveSource|4xx->4xx|$.message
Issue-Key: mediatailor|UpdateChannel|2xx->2xx|$.CreationTime
Issue-Key: mediatailor|UpdateChannel|2xx->2xx|$.LastModifiedTime
Issue-Key: mediatailor|UpdateChannel|2xx->2xx|$.LogConfiguration
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 10e736b29ec62dbd64b9cd4784a13421b4b71436

# mediatailor: source-location child not-found messages and UpdateChannel response body diverge from AWS

> _Note: this issue was identified against the code base at commit `10e736b29ec62dbd64b9cd4784a13421b4b71436`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVodSource

## Description
Three MediaTailor responses replay with the correct HTTP status but a response BODY that is not AWS's: two source-location child-resource not-found sentences are re-worded by the emulator, and UpdateChannel's success body drops a member and restamps its timestamps. 3 causes.

Cause 1 of 3: DescribeVodSource - unknown VOD source under an existing source location.
AWS: Smithy: DescribeVodSource GET /sourceLocation/{SourceLocationName}/vodSource/{VodSourceName}, both labels @required; the model declares no named error for this, so recorded behavior only. Recorded response: 404 with body member `message` = "Your request can't be completed because the specified VodSource does not exist for SourceLocation: <sourceLocationName>. Create a VodSource with this name or correct the name and resubmit your request." Fixed text: "Your request can't be completed because the specified VodSource does not exist for SourceLocation: ", then ". Create a VodSource with this name or correct the name and resubmit your request." The ONLY variable part is the SourceLocationName taken from the request URI; AWS does not name the VodSourceName here.
Emulator: 404 (status correct) with message "Your request can't be completed because the specified VodSource does not exist for SourceLocation: <sourceLocationName>. Create a VodSource with this name or correct the name in your request and try again." - the closing clause is the emulator's own wording ("correct the name in your request and try again" instead of AWS's "correct the name and resubmit your request").
Why: the message is part of the error class. A client that matches, logs or asserts on MediaTailor's documented sentence does not match the emulator's tail clause, so refusal-specific handling and log scraping silently stop firing even though the status looks right.
Fix: DescribeVodSource's not-found message builder in the mediatailor crate's handler - use AWS's fixed sentence with only the source-location name substituted.
Traces: mediatailor-source-location-vod-and-live-sources#task#14.

Cause 2 of 3: DescribeLiveSource - unknown live source under an existing source location.
AWS: Smithy: DescribeLiveSource GET /sourceLocation/{SourceLocationName}/liveSource/{LiveSourceName}, both labels @required; no modeled error, so recorded behavior only. Recorded response: 404 with message "Your request can't be completed because the specified LiveSource does not exist for SourceLocation <sourceLocationName>. Create a LiveSource with this name or correct the name and resubmit your request." Fixed text: "Your request can't be completed because the specified LiveSource does not exist for SourceLocation " - note there is NO colon after "SourceLocation" in this variant, unlike the VodSource variant in cause 1 - then ". Create a LiveSource with this name or correct the name and resubmit your request." The only variable part is the SourceLocationName from the request URI.
Emulator: 404 with message "Your request can't be completed because the specified LiveSource does not exist for SourceLocation: <sourceLocationName>. Create a LiveSource with this name or correct the name in your request and try again." - it inserts a colon after "SourceLocation" and again substitutes its own closing clause.
Why: same as cause 1, plus the punctuation difference means even a client normalising the tail clause cannot match the prefix. The two sentences are deliberately punctuated differently by AWS, so a single shared template cannot serve both operations.
Fix: DescribeLiveSource's not-found message builder - it must not share the colon-bearing VodSource template.
Traces: mediatailor-source-location-vod-and-live-sources#task#16.

Cause 3 of 3: UpdateChannel success body omits LogConfiguration and returns freshly-stamped CreationTime/LastModifiedTime.
AWS: Smithy: UpdateChannel PUT /channel/{ChannelName} -> 200 UpdateChannelResponse, whose CreationTime and LastModifiedTime target __timestampUnix with timestampFormat epoch-seconds. The checked-in model does NOT declare a LogConfiguration member on UpdateChannelResponse, but the recording does carry one, so recorded behavior only: AWS's 200 body includes `LogConfiguration` as an object (empty when the channel has no logging configured), alongside the channel's timestamps.
Emulator: 200 (status correct) but the body has no LogConfiguration member at all (replay reports it missing: expected {}, got None), and CreationTime/LastModifiedTime do not compare equal to the recorded epoch-seconds timestamps - the emulator emits bare integer second counts stamped at request-handling time (two consecutive values one second apart in the replay) where the recording carries the canonical epoch-seconds form. Hypothesis: the handler re-derives both timestamps on update rather than echoing the stored creation time, and serialises them as integers instead of the epoch-seconds number form the rest of the corpus matches.
Why: a client reading the UpdateChannel result to learn the channel's log configuration gets nothing back and must issue a second DescribeChannel, and one that tracks CreationTime across an update sees the creation time move - so change-detection and "created at" bookkeeping built on the update response are wrong. Members absent from a modelled response also break SDK round-tripping of the returned channel object.
Fix: UpdateChannel's handler and response serializer in the mediatailor crate - populate LogConfiguration from channel state (empty object when unset), preserve the stored CreationTime, set LastModifiedTime only, and serialise both in the epoch-seconds timestamp form used elsewhere.
Traces: mediatailor-channel-policy-and-output-update#task#8.

Related but NOT covering any of these: the open issue 20261229T205659Z-mediatailor-refusal-messages-are-emulator-authored-smithy-constraint.md bundles eight other mediatailor message divergences (CreateChannel, PutFunction, ConfigureLogsForPlaybackConfiguration, PutPlaybackConfiguration, CreatePrefetchSchedule, GetFunction, GetPlaybackConfiguration, DescribeSourceLocation). DescribeVodSource, DescribeLiveSource and UpdateChannel are not among its causes or its replay keys.

## Evidence
All three causes replayed with the EXPECTED HTTP status and a diverging body.

1) DescribeVodSource (mediatailor-source-location-vod-and-live-sources#task#14), 404->404, $.message value_mismatch:
   expected "Your request can't be completed because the specified VodSource does not exist for SourceLocation: sim2real-probe-mt-sl-38e71459. Create a VodSource with this name or correct the name and resubmit your request."
   actual   "Your request can't be completed because the specified VodSource does not exist for SourceLocation: sim2real-probe-mt-sl-38e71459. Create a VodSource with this name or correct the name in your request and try again."
   (diverging fixed text: "...correct the name and resubmit your request." vs "...correct the name in your request and try again.")

2) DescribeLiveSource (mediatailor-source-location-vod-and-live-sources#task#16), 404->404, $.message value_mismatch:
   expected "Your request can't be completed because the specified LiveSource does not exist for SourceLocation sim2real-probe-mt-sl-38e71459. Create a LiveSource with this name or correct the name and resubmit your request."
   actual   "Your request can't be completed because the specified LiveSource does not exist for SourceLocation: sim2real-probe-mt-sl-38e71459. Create a LiveSource with this name or correct the name in your request and try again."
   (diverging fixed text: "SourceLocation " vs "SourceLocation: ", and the same tail clause as above)

3) UpdateChannel (mediatailor-channel-policy-and-output-update#task#8), 200->200:
   $.LogConfiguration: missing (expected {}, got None)
   $.CreationTime: value_mismatch (expected 0.0, got 1798637921)
   $.LastModifiedTime: value_mismatch (expected 0.0, got 1798637922)
   The two integers are this run's wall-clock seconds, one apart - the requirement is the canonical epoch-seconds form carrying the channel's stored creation time, not these literal values.

The source-location name, channel name and timestamps above are this recording's values; the requirement is each sentence's fixed text with the request/state-derived parts substituted, and the presence/shape of the UpdateChannel members.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a source location, then GET /sourceLocation/{sourceLocationName}/vodSource/{name} for a VOD source that was never created -> fixture mediatailor-source-location-vod-and-live-sources, step task#14. Status is 404; compare $.message against the recorded sentence.
3. Cause 2: GET /sourceLocation/{sourceLocationName}/liveSource/{name} for a live source that was never created -> mediatailor-source-location-vod-and-live-sources#task#16. Status is 404; compare $.message, including the absence of a colon after "SourceLocation".
4. Cause 3: create a channel, then PUT /channel/{ChannelName} to update its outputs -> mediatailor-channel-policy-and-output-update#task#8. Status is 200; the body has no LogConfiguration member, and CreationTime/LastModifiedTime are re-stamped integers rather than the channel's stored epoch-seconds creation time.
