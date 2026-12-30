Issue-Source: trace-sweep-divergence
Issue-Trace: internetmonitor-create-monitor-min-traffic-impact-range
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: internetmonitor-create-monitor-min-traffic-impact-range internetmonitor-local-performance-threshold-range
Issue-Shape-Id: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Key: internetmonitor|UpdateMonitor|4xx->4xx|$.code
Issue-Key: internetmonitor|UpdateMonitor|4xx->4xx|$.message
Issue-Key: internetmonitor|UpdateMonitor|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Trace-Services: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Commit: 985309eede359e5ed3ff3a2b1e79abe95677c76e

# internetmonitor rejects the inclusive upper bound of @range 0-100 Percentage members on UpdateMonitor

> _Note: this issue was identified against the code base at commit `985309eede359e5ed3ff3a2b1e79abe95677c76e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMonitor

## Description
The emulator's range validation for internetmonitor's Percentage-typed health-event configuration members treats the modeled maximum as exclusive, so a request carrying the legal boundary value 100 is rejected with a 400 ValidationException. Because that rejection happens before the monitor is looked up, a request naming a monitor that does not exist never reaches the existence check and the caller is told its input is invalid instead of that the resource is absent.

Cause 1 of 1: UpdateMonitor rejects Percentage == 100 as out of range, masking the not-found outcome.
AWS: Smithy UpdateMonitor (PATCH /v20210603/Monitors/{MonitorName}) takes HealthEventsConfig, whose PerformanceLocalHealthEventsConfig/AvailabilityLocalHealthEventsConfig target LocalHealthEventsConfig; its HealthScoreThreshold and MinTrafficImpact members, and HealthEventsConfig.AvailabilityScoreThreshold/PerformanceScoreThreshold, all target com.amazonaws.internetmonitor#Percentage, a double with @range min 0 max 100 and @default 0. Smithy @range bounds are INCLUSIVE, so 100 (and 0) are valid values and must not raise ValidationException. With a valid body naming a monitor that does not exist, the operation's modeled outcome is ResourceNotFoundException (@httpError 404, member `message`). Recorded response: HTTP 404, code 'ResourceNotFoundException', message 'No resource found for account <accountId> and resource monitor/<monitorName>' — fixed text 'No resource found for account ' + ' and resource monitor/', with the account id taken from the caller's credentials/state and the monitor name taken verbatim from the request's {MonitorName} path label.
Emulator: HTTP 400, code 'ValidationException', message 'PerformanceLocalHealthEventsConfig.MinTrafficImpact not within expected range [0.0; 100.0]: 100.000000' — i.e. it rejects a value that is exactly the stated maximum, and it does so with a message AWS does not emit for this request at all. The same check fires for the sibling local performance threshold member (see Traces), so the off-by-one is in the shared Percentage/range check rather than in one member.
Why: a client that legitimately configures a 100% threshold or a 100% minimum traffic impact (the documented top of the range, and the way to effectively disable local health eventing by requiring total impact) cannot do so against the emulator — a correct request fails. Worse, the premature validation inverts the error class for an absent monitor: 400/ValidationException tells the caller the request can never work, while AWS's 404/ResourceNotFoundException tells it the monitor must be created or that it used the wrong name. Create-then-update and retry/branch-on-typed-error logic both take the wrong path.
Fix: UpdateMonitor's input validation — the bounds comparison for Percentage-targeted members in the internetmonitor health-events config validator must accept value <= max (and >= min) rather than value < max; and validation must not pre-empt the monitor existence lookup that produces the 404.
Traces: internetmonitor-create-monitor-min-traffic-impact-range#task#3 (representative) and internetmonitor-local-performance-threshold-range#task#4, same divergence cluster service=internetmonitor|UpdateMonitor|status=404->400.

Related (does NOT cover this): 20261229T140650Z-internetmonitor-not-found-responses-use-the-wrong-error.md covers GetInternetEvent/ListTagsForResource not-found wording, and 20261229T140650Z-internetmonitor-input-validation-answers-generic-badrequestexception-invalid-request.md covers generic BadRequestException/'Invalid request body' bodies. Neither addresses an inclusive-bound range check on UpdateMonitor, and neither carries this step's replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (score 92.6%, 16 mismatched steps). Cluster service=internetmonitor|UpdateMonitor|status=404->400|keys=$.code,$.message,status, 2 affected steps:
- internetmonitor-create-monitor-min-traffic-impact-range#task#3 UpdateMonitor: expected status 404, $.code 'ResourceNotFoundException', $.message 'No resource found for account 000000000000 and resource monitor/sim2real-probe-internetmonitor-absent-1f6d73da'; got status 400, $.code 'ValidationException', $.message 'PerformanceLocalHealthEventsConfig.MinTrafficImpact not within expected range [0.0; 100.0]: 100.000000'. The account id and the generated monitor name in the expected message are per-run values filling the template; the requirement is the status, the error code and the fixed sentence around them.
- internetmonitor-local-performance-threshold-range#task#4 UpdateMonitor: same cluster, same expected-vs-actual shape with the local performance threshold member at its boundary value.
Model consulted: services/service-com-amazonaws-internetmonitor-internetmonitor20210603/smithy-model/com-amazonaws-internetmonitor-internetmonitor20210603.json — Percentage: double, @range {min: 0, max: 100}, @default 0; LocalHealthEventsConfig.MinTrafficImpact / .HealthScoreThreshold and HealthEventsConfig.AvailabilityScoreThreshold / .PerformanceScoreThreshold all target Percentage; UpdateMonitor errors include ResourceNotFoundException (@httpError 404) and ValidationException (@httpError 400).

## Steps to Reproduce
Boot the emulator and replay trace set simparity-wire-aws-v1, or issue the call directly:
1. PATCH /v20210603/Monitors/<a monitor name that was never created> with body {"HealthEventsConfig": {"PerformanceLocalHealthEventsConfig": {"Status": "ENABLED", "MinTrafficImpact": 100}}} -> expect HTTP 404 with code 'ResourceNotFoundException' and message 'No resource found for account <account id> and resource monitor/<that monitor name>'; the emulator answers HTTP 400 'ValidationException' 'PerformanceLocalHealthEventsConfig.MinTrafficImpact not within expected range [0.0; 100.0]: 100.000000'.
2. Create a monitor, then PATCH the same path with MinTrafficImpact 100 (and separately with the local performance HealthScoreThreshold at 100) -> expect HTTP 200 with MonitorArn/Status; the emulator still answers 400 ValidationException, showing the bound is rejected independently of the not-found path.
3. Repeat step 2 with value 99.9 -> accepted, confirming only the inclusive maximum is mishandled.
