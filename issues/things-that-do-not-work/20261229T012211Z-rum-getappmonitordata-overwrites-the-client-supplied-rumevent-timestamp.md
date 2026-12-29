Issue-Source: trace-sweep-divergence
Issue-Trace: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitorData|2xx->2xx|$.Events[*]
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: 77963a982db5658190dae7f6a2cb4779b86b38db

# rum GetAppMonitorData overwrites the client-supplied RumEvent timestamp with ingest time

> _Note: this issue was identified against the code base at commit `77963a982db5658190dae7f6a2cb4779b86b38db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitorData

## Description
Cause 1 of 1: GetAppMonitorData returns a stored RUM event whose `event_timestamp` is the emulator's own ingest clock instead of the `timestamp` the client supplied for that event in PutRumEvents.

AWS: Smithy (com.amazonaws.rum): PutRumEvents.RumEvents targets RumEventList of RumEvent; RumEvent.timestamp is a required Timestamp documented as "The exact time that this event occurred", and RumEvent.id/type/metadata/details are likewise carried from the client. GetAppMonitorData returns Events as a list of EventData (a JSON string per event). In the recorded response the event JSON echoes the request's event fields verbatim: `event_id` equals the submitted RumEvent.id, `event_type` equals the submitted type, the `metadata`/`metadata_keys`/`metadata_values`/`event_details` blocks are derived from the submitted metadata and details, and `event_timestamp` equals the submitted RumEvent.timestamp in epoch milliseconds (recorded value 1793914958000, a time well before the run). The server-generated `log_stream` field is separately set to the ingest time in the recording (recorded seconds 1798507241), so AWS plainly keeps the two distinct: event time comes from the request, ingest time from the server.

Emulator: the replayed event JSON carries `event_timestamp` = 1798507241000, which is the emulator's ingest instant (the same second it stamped into `log_stream`) rather than the RumEvent.timestamp submitted on the PutRumEvents step of the same fixture. Status is 200 on both sides and every other echoed field matches; the divergence is confined to `$.Events[0]` and specifically to the event-time value. (Recorded-vs-replay differences in `log_stream.seconds` and `batch_id` in the same JSON are per-run values and are not part of this report.)

Why: RUM clients buffer events in the browser and flush them in batches, so event time and ingest time are routinely minutes to hours apart. A client that queries GetAppMonitorData to place events on a timeline — session reconstruction, page-load latency over a TimeRange, ordering of page_view events within a session — reads every event as having occurred at flush time. Events also become unfindable by their true time: a TimeRange query bounded on the real event time returns nothing, while a query on the flush window returns everything, so filtering and bucketing silently produce wrong answers.

Fix: the PutRumEvents ingest path for RUM events (where the submitted RumEvent is converted into the stored/serialized event record) must persist the request's RumEvent.timestamp as `event_timestamp` and use the server clock only for the ingest-side field (`log_stream`); GetAppMonitorData's serializer should then emit the stored value unchanged instead of a value derived from state-insertion time.

Traces: rum-page-view-event-is-returned-by-get-app-monitor-data#task#3 (PutRumEvents with an explicit event timestamp, then GetAppMonitorData over a TimeRange covering it).

## Evidence
Fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3, operation GetAppMonitorData, verdict mismatch, expected status 200 / actual status 200.

Divergence detail at $.Events[0] (value_mismatch):
  expected ... "event_id":"55b8176b-5547-9685-2e8d-c316ea4daffe","event_timestamp":1793914958000,"event_type":"com.amazon.rum.page_view_event" ... "log_stream":{"seconds":1798507241,"nanos":0} ...
  actual   ... "event_id":"55b8176b-5547-9685-2e8d-c316ea4daffe","event_timestamp":1798507241000,"event_type":"com.amazon.rum.page_view_event" ... "log_stream":{"seconds":1798507246,"nanos":0} ...

The event id, type, application_id/name/version, user_details, metadata, metadata_keys, metadata_values and event_details all match; the event-time field does not. The actual event_timestamp is the emulator's ingest second in milliseconds, not the RumEvent.timestamp submitted by the preceding PutRumEvents call.

Smithy citations: RumEvent.timestamp (required Timestamp, "The exact time that this event occurred"); PutRumEvents POST /appmonitors/{Id}/ (hostPrefix dataplane.); GetAppMonitorData POST /appmonitor/{Name}/data, output Events: EventDataList.

## Steps to Reproduce
1. Create an app monitor (CreateAppMonitor) and read back its Id.
2. Call PutRumEvents on the dataplane endpoint for that Id with one RumEvent whose `timestamp` is an explicit time in the past (e.g. several hours or days before now), type com.amazon.rum.page_view_event, and a details/metadata payload.
3. Call GetAppMonitorData on the app monitor name with a TimeRange that spans the submitted event timestamp.
4. Parse Events[0] as JSON and read `event_timestamp`. Expected: the epoch-millisecond value submitted in step 2. Actual: the emulator's ingest time (the same instant it put in `log_stream`).

Replay: replay_wire_corpus, fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3.
