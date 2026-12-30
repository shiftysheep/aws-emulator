Issue-Source: trace-sweep-divergence
Issue-Trace: networkmonitor-create-probe-packet-size-bounds
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmonitor-create-probe-packet-size-bounds networkmonitor-update-monitor-aggregation-period-floor
Issue-Shape-Id: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Key: networkmonitor|GetMonitor|2xx->2xx|$.createdAt
Issue-Key: networkmonitor|GetMonitor|2xx->2xx|$.modifiedAt
Issue-Finder-Service: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Trace-Services: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Commit: 7c892294bcdec5c957f6d59b92db7685bc78928a

# GetMonitor serializes createdAt and modifiedAt as epoch-seconds numbers instead of ISO-8601 timestamp strings

> _Note: this issue was identified against the code base at commit `7c892294bcdec5c957f6d59b92db7685bc78928a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMonitor

## Description
One cause.
AWS: a successful GetMonitor (HTTP 200) reports createdAt and modifiedAt as ISO-8601 date-time strings. Smithy: GetMonitorOutput.createdAt and GetMonitorOutput.modifiedAt are both required and target com.amazonaws.networkmonitor#Iso8601Timestamp — the shape the whole service uses for every timestamp it reports (CreateProbe/GetProbe/UpdateProbe likewise), named for the format it carries; the recorded responses show that string form, which is what the fixture asserts as the member's shape.
Emulator: HTTP 200 with the right members present but the wrong JSON type — a bare epoch-seconds floating-point number in place of the timestamp string, so the member fails the recorded shape assertion rather than merely carrying a different instant. (The instant itself is a per-run value and is not the finding; the JSON type is.)
Why: a client that parses these fields as date-time strings — including generated SDKs and any consumer doing a string comparison or passing the value through to a log or UI — fails to deserialize or mis-renders the creation and modification times of every monitor. The divergence is on a REQUIRED output member, so every successful GetMonitor is affected, not an edge case.
Fix: the GetMonitor serializer / the shared monitor projection that fills these members (crate::state::monitor_report) — Iso8601Timestamp must be written as an ISO-8601 date-time string on the wire, consistently across the service's other timestamp-bearing outputs.
Traces: networkmonitor-create-probe-packet-size-bounds#task#9; the same cluster also covers networkmonitor-update-monitor-aggregation-period-floor#task#3 and #task#5.

## Evidence
Fixture networkmonitor-create-probe-packet-size-bounds step task#9 (GetMonitor, status 200 expected and 200 returned): $.createdAt value_mismatch — expected the recorded shape (an ISO-8601 timestamp string), got 1798559841.9530802; $.modifiedAt value_mismatch — same, got 1798559841.9530802. Cluster members: networkmonitor-update-monitor-aggregation-period-floor#task#3, networkmonitor-update-monitor-aggregation-period-floor#task#5.
Smithy: query='shape' Iso8601Timestamp -> type timestamp; GetMonitor output members createdAt/modifiedAt required, target Iso8601Timestamp.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Create a monitor, then GET /monitors/{monitorName} — fixture networkmonitor-create-probe-packet-size-bounds step task#9 (or networkmonitor-update-monitor-aggregation-period-floor steps task#3/task#5).
3. Inspect $.createdAt and $.modifiedAt in the 200 response: they are JSON numbers (epoch seconds with a fractional part) where AWS sends ISO-8601 date-time strings.
