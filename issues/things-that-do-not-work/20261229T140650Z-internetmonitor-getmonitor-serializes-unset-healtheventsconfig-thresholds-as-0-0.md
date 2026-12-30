Issue-Source: trace-sweep-divergence
Issue-Trace: internetmonitor-monitor-local-availability-min-traffic-impact-range
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: internetmonitor-monitor-local-availability-min-traffic-impact-range internetmonitor-monitor-performance-threshold-range
Issue-Shape-Id: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Key: internetmonitor|GetMonitor|2xx->2xx|$.HealthEventsConfig.AvailabilityScoreThreshold
Issue-Key: internetmonitor|GetMonitor|2xx->2xx|$.HealthEventsConfig.PerformanceScoreThreshold
Issue-Finder-Service: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Trace-Services: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# GetMonitor serializes unset HealthEventsConfig thresholds as 0.0 instead of omitting them

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMonitor

## Description
GetMonitor fabricates values for HealthEventsConfig threshold members the monitor was never configured with. This issue bundles 2 causes (the same defect observed on both threshold members) - both must be closed.

Cause 1 of 2: both overall thresholds are emitted as 0.0 when only the local health-events config was set.
AWS: Smithy HealthEventsConfig.AvailabilityScoreThreshold and .PerformanceScoreThreshold target Percentage (double, @range 0..100) and carry @default 0, but the recorded GetMonitor responses show AWS OMITS each member when the monitor has no value configured for it - after an UpdateMonitor that set only AvailabilityLocalHealthEventsConfig, the returned HealthEventsConfig contains neither threshold (recorded behavior only; the model's @default does not make the member appear on the wire). AWS echoes back exactly the configuration the monitor holds.
Emulator: returns HealthEventsConfig.AvailabilityScoreThreshold = 0.0 and HealthEventsConfig.PerformanceScoreThreshold = 0.0 - present with a zero value where AWS returns the member absent. HTTP status is 200 in both, so only the body diverges.
Why: 0.0 is not a neutral filler for these members - a threshold of 0 percent is a meaningful (and different) configuration from 'unset'. A client that reads a monitor, edits one field and writes the whole HealthEventsConfig back will pin both overall thresholds to 0 against the real service; a client that tests presence to decide whether thresholds are managed concludes they are, and a round-trip comparison between GetMonitor and the UpdateMonitor it issued never matches.
Fix: GetMonitor's output serialization/state projection for HealthEventsConfig in the internetmonitor service crate - keep unset threshold members as absent rather than materialising the schema default, and only emit a member the monitor's stored configuration actually carries.
Traces: internetmonitor-monitor-local-availability-min-traffic-impact-range#task#7 (cluster also covers #task#10).

Cause 2 of 2: the same fabrication on the sibling member when the other threshold IS configured.
AWS: after an UpdateMonitor that set PerformanceScoreThreshold, the recorded GetMonitor response carries PerformanceScoreThreshold (the configured value) and still omits AvailabilityScoreThreshold. This confirms the rule is per-member presence, not an all-or-nothing HealthEventsConfig block - so a fix that drops the whole structure when one member is unset would be wrong too.
Emulator: returns AvailabilityScoreThreshold = 0.0 alongside the configured performance threshold.
Why: as above - the unconfigured member is reported as configured-to-zero, so read-modify-write and presence tests diverge on exactly the member the caller did not touch.
Fix: same component; the serializer must decide presence per member from stored state.
Traces: internetmonitor-monitor-performance-threshold-range#task#7 (cluster also covers #task#10).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 2 mismatch clusters (4 steps), both GetMonitor, both HTTP 200 expected and 200 received:
1. internetmonitor-monitor-local-availability-min-traffic-impact-range#task#7 (+#task#10): $.HealthEventsConfig.AvailabilityScoreThreshold type_mismatch (expected absent/None, got 0.0) and $.HealthEventsConfig.PerformanceScoreThreshold type_mismatch (expected absent/None, got 0.0).
2. internetmonitor-monitor-performance-threshold-range#task#7 (+#task#10): $.HealthEventsConfig.AvailabilityScoreThreshold type_mismatch (expected absent/None, got 0.0) - the performance threshold, which that fixture configures, matches.
Model consulted: services/service-com-amazonaws-internetmonitor-internetmonitor20210603/smithy-model/com-amazonaws-internetmonitor-internetmonitor20210603.json (HealthEventsConfig.AvailabilityScoreThreshold / PerformanceScoreThreshold -> Percentage, @default 0, @range 0..100).

## Steps to Reproduce
Boot the emulator and replay trace set simparity-wire-aws-v1, or reproduce directly:
1. POST /v20210603/Monitors to create a monitor, then PATCH /v20210603/Monitors/<monitor> with a HealthEventsConfig that sets ONLY AvailabilityLocalHealthEventsConfig (no overall thresholds).
2. GET /v20210603/Monitors/<monitor> -> AWS returns HealthEventsConfig without AvailabilityScoreThreshold or PerformanceScoreThreshold; the emulator returns both as 0.0.
3. Repeat with a PATCH that sets only PerformanceScoreThreshold -> AWS returns that member only; the emulator additionally returns AvailabilityScoreThreshold: 0.0.
