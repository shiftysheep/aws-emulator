Issue-Source: trace-sweep-divergence
Issue-Trace: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitorData|2xx->2xx|$.Events[*]
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: d04184312a1180e3fd0bef8acc497e331c88c61c

# rum GetAppMonitorData returns server ingestion time instead of the client-supplied RumEvent timestamp

> _Note: this issue was identified against the code base at commit `d04184312a1180e3fd0bef8acc497e331c88c61c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitorData

## Description
Cause 1 of 1: the `event_timestamp` field of the event document returned by GetAppMonitorData is not the timestamp the client supplied for that RUM event; the emulator substitutes its own clock reading at ingestion time.

AWS: Smithy (com.amazonaws.rum) — PutRumEvents input member `RumEvents` targets `RumEventList`, whose member shape `RumEvent` has a required `timestamp` member of type `Timestamp` documented as "The exact time that this event occurred". GetAppMonitorData (POST /appmonitor/{Name}/data, 200) returns `Events`, a list of `EventData` strings, each a JSON serialization of a stored RUM event. The event JSON carries the per-event `event_timestamp` (epoch milliseconds). AWS persists and echoes the `timestamp` the producer put on each RumEvent — it is the time the event occurred on the client, not the time RUM received it — so the value read back from GetAppMonitorData equals the value written by PutRumEvents for the event with that `event_id`. The recording confirms this: the fixture's PutRumEvents step supplies an event whose timestamp corresponds to `event_timestamp` 1793914958000, and the recorded GetAppMonitorData response returns that same value for the event, while the separate server-side `log_stream` field (the receive time) holds a different, later value — i.e. AWS keeps occurrence time and ingestion time as two distinct fields.

Emulator: the replayed GetAppMonitorData step returned HTTP 200 with an event whose `event_timestamp` was the emulator's own ingestion clock value (in this replay 1798273680000, equal to the wall-clock second at which PutRumEvents was handled) rather than the timestamp carried by the submitted RumEvent. Every other normative field of the event document matched (`event_id`, `event_type`, `event_version`, `application_id`, `application_name`, `application_version`, `userId`/`sessionId`, `metadata`, `metadata_keys`, `metadata_values`, `event_details`, `user_details`, `account_id`). Replay diff: `$.Events[0]: value_mismatch` — expected `"event_timestamp":1793914958000`, got `"event_timestamp":1798273680000`. (The `batch_id` and `log_stream.seconds` differences in the same diff are per-run values — a generated batch id and a clock reading — and are NOT claimed as the defect here.)

Why: a client relying on AWS behavior gets wrong event times. Consumers query GetAppMonitorData over a TimeRange and plot/aggregate by `event_timestamp` to reconstruct what happened in the user session; RUM web clients routinely buffer and batch events, so occurrence time and ingestion time legitimately differ by seconds to minutes. Against the emulator every event in a batch collapses onto the moment the batch was received, so session reconstruction, event ordering within a batch, latency/performance analytics and any assertion that a known event timestamp round-trips all produce incorrect results. Events whose true timestamp falls inside the requested TimeRange can also be filtered in or out incorrectly, since the stored time is the wrong one.

Fix: in the rum service, the PutRumEvents handler/state layer must persist each RumEvent's client-supplied `timestamp` on the stored event record and use it as `event_timestamp` when GetAppMonitorData serializes the event document, instead of stamping the record with the server's current time; the server receive time belongs only in the separate `log_stream` field. Both the storage of the event in state and the GetAppMonitorData event serializer are implicated.

Traces: rum-page-view-event-is-returned-by-get-app-monitor-data#task#3 (GetAppMonitorData, HTTP 200 vs 200, body mismatch at $.Events[0]).

## Evidence
Fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3, operation GetAppMonitorData, verdict mismatch.
Expected status 200, actual status 200 — the divergence is in the response body.

Expected $.Events[0] (recorded, abridged to the diverging member):
  {"userId":"...","sessionId":"...","application_id":"...","application_name":"...",
   "event_id":"ad261997-d0f7-2b5f-2755-6e94ae69fd62",
   "event_timestamp":1793914958000,
   "event_type":"com.amazon.rum.page_view_event",
   "log_stream":{"seconds":1798273680,"nanos":0}, ...}

Actual $.Events[0] from the emulator:
  {... "event_id":"ad261997-d0f7-2b5f-2755-6e94ae69fd62",
   "event_timestamp":1798273680000,
   "event_type":"com.amazon.rum.page_view_event",
   "log_stream":{"seconds":1798273685,"nanos":0}, ...}

Same event_id, different event_timestamp: the emulator's value is its ingestion wall clock, not the timestamp carried by the RumEvent that PutRumEvents accepted. The literal numbers above are this recording's values; the requirement is the invariant that the event_timestamp read back equals the RumEvent.timestamp written for that event_id, whatever that value is.

Model citations: RumEvent.timestamp — required, target Timestamp, doc "The exact time that this event occurred"; PutRumEvents POST /appmonitors/{Id}/ (hostPrefix dataplane.); GetAppMonitorData POST /appmonitor/{Name}/data, output member Events: EventDataList of EventData (string).

Not claimed as defects in this issue (per-run values): batch_id and log_stream.seconds.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay fixture `rum-page-view-event-is-returned-by-get-app-monitor-data`; the divergence appears at step `task#3`.
   Equivalently, by hand:
   a. CreateAppMonitor for an app monitor (the fixture uses one named like sim2real-probe-rum-mon-<suffix>) and note its Id.
   b. POST /appmonitors/{Id}/ (PutRumEvents) with a BatchId, AppMonitorDetails, UserDetails and one RumEvent of type com.amazon.rum.page_view_event whose `timestamp` is a value clearly in the past relative to now (e.g. an hour earlier), and note the RumEvent `id`.
   c. POST /appmonitor/{Name}/data (GetAppMonitorData) with a TimeRange covering that timestamp.
3. Parse the returned Events[0] JSON and compare `event_timestamp` against the `timestamp` submitted in step (b) for the matching `event_id`.
Observed: `event_timestamp` equals the moment PutRumEvents was handled (server ingestion time).
Expected: `event_timestamp` equals the client-supplied RumEvent `timestamp`; the server receive time appears only in `log_stream`.
