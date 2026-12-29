Issue-Source: trace-sweep-divergence
Issue-Trace: cw-anomaly-detector-adaptation-speed-out-of-enum-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cw-anomaly-detector-adaptation-speed-out-of-enum-refused cwp-delete-anomaly-detector-describe-empty cwa-range-operator-threshold-metric-id monitoring-dashboard-tags-and-not-found-boundary
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|PutAnomalyDetector|2xx->2xx|$.AnomalyDetectorId
Issue-Key: monitoring|DescribeAnomalyDetectors|2xx->2xx|$.AnomalyDetectors[*].AnomalyDetectorId
Issue-Key: monitoring|ListDashboards|2xx->2xx|$.DashboardEntries[*].Size
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 97ed8bc424e0fedb494118feff07e51cec0ee795

# CloudWatch response identifiers and sizes are generated instead of derived from the resource

> _Note: this issue was identified against the code base at commit `97ed8bc424e0fedb494118feff07e51cec0ee795`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAnomalyDetector

## Description
Three net-new CloudWatch (service token `monitoring`) causes, all of them a 200 response whose scalar value the emulator synthesises locally rather than deriving it from the resource it is describing. All three steps return the right status and the right member set; only the member's value shape is wrong, so no client sees an error — they just read a value that cannot be the one AWS would have produced.

Cause 1 of 3: PutAnomalyDetector returns a random UUID as AnomalyDetectorId.
  AWS: Smithy: PutAnomalyDetector output member `AnomalyDetectorId` -> `AnomalyDetectorId` (@length min 1, max 128; @pattern ^[A-Za-z0-9_./:%()+-]+$). The model documents it only as "The unique identifier of the anomaly detector" and does not state the format, so beyond the pattern this is recorded behavior only: the recorded AWS response carries an id of a fixed shape, which the fixture asserts as a shape rather than a literal. Hypothesis: the pattern admitting ':', '/', '%', '(', ')' and '+' indicates AWS derives the id from the detector's own metric identity (namespace, metric name, dimensions, stat / metric-math expression), percent-encoding the parts, which is also what makes PutAnomalyDetector's documented upsert semantics return a stable id for the same detector.
  Emulator: the response body's AnomalyDetectorId is an RFC-4122 random UUID (the replayed step returned `17abdca9-cdf5-4c56-b02f-b59f9e4d9c11`; the exact digits are per-run and are not the requirement). It matches the @pattern only incidentally and carries nothing of the detector it identifies.
  Why: a client that keys its own records on the returned AnomalyDetectorId, or that re-PUTs the same single-metric detector and expects to get the same identifier back, gets a different value every call, and a client that parses the id to recover the namespace/metric/stat it names gets nothing to parse. Combined with Cause 2 the id is also the only handle DescribeAnomalyDetectors(AnomalyDetectorIds=[...]) accepts, so an id captured from one path is not a usable selector.
  Fix: the PutAnomalyDetector handler's id assignment (and the state that stores it), which must derive the identifier from the detector's metric identity instead of calling a UUID generator.
  Traces: cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1 (also cwp-delete-anomaly-detector-describe-empty#task#1).

Cause 2 of 3: DescribeAnomalyDetectors reports the same generated UUID for stored detectors.
  AWS: Smithy: DescribeAnomalyDetectors output `AnomalyDetectors` -> list of `AnomalyDetector`, whose `AnomalyDetectorId` member has the same @length 1..128 / @pattern ^[A-Za-z0-9_./:%()+-]+$ and the same "unique identifier of the anomaly detector" documentation; `AnomalyDetectorIds` is an input filter of exactly those ids. Recorded behavior only for the format: the recording's listed detector carries an id of the same fixed shape as the Put response.
  Emulator: `$.AnomalyDetectors[0].AnomalyDetectorId` is a random UUID (the replayed step returned `1e5b187d-5f6d-4494-98e3-034286615c4f`; per-run digits, not a requirement), i.e. the listing echoes whatever UUID the state generated at create time.
  Why: the whole read path is shaped the same way as the write path, so a client cannot recover an AWS-shaped id from either direction — listing a detector and then filtering by its id round-trips only within this emulator, and any assertion on the id's structure fails.
  Fix: the DescribeAnomalyDetectors serializer/state projection, which should surface the derived identifier Cause 1 establishes rather than a stored UUID.
  Traces: cwa-range-operator-threshold-metric-id#task#7 (also cwp-delete-anomaly-detector-describe-empty#task#2).

Cause 3 of 3: ListDashboards under-reports DashboardEntry.Size.
  AWS: Smithy: ListDashboards output `DashboardEntries` -> `DashboardEntry`, member `Size` (long) documented as "The size of the dashboard, in bytes." The byte count is of the dashboard body as stored — the `DashboardBody` string supplied to PutDashboard, which GetDashboard returns verbatim — so Size equals the length in bytes of that exact body, including its whitespace and key ordering.
  Emulator: Size is substantially smaller than the stored body: the replayed step reported 130 where the recorded value for the same body is 323 (the two numbers are this fixture's body, not the requirement; the requirement is Size == byte length of the body as submitted). The magnitude says the emulator measures a re-serialized/normalised form of the body (compacted JSON, or a projection of it) instead of the stored bytes.
  Why: a client that budgets against the documented 100000-byte dashboard-body limit, or that compares ListDashboards' Size against the length of what GetDashboard hands back, sees two different sizes for one dashboard and concludes the body was truncated or rewritten.
  Fix: the ListDashboards handler's DashboardEntry projection / the dashboard state, which must record and report the byte length of the body exactly as PutDashboard received it rather than recomputing it from a parsed copy.
  Traces: monitoring-dashboard-tags-and-not-found-boundary#task#2.

None of these three clusters is covered by an open issue: the replay marks the other 18 monitoring clusters as owned (by 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md, 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md, 20261217T020457Z-monitoring-cloudwatch-metric-data-query-definitions-are-not-persisted.md, 20261224T155653Z-monitoring-cloudwatch-alarm-state-reason-and-history-json-documents.md and 20261224T155653Z-monitoring-cloudwatch-paginated-listings-restart-at-page-one-for.md) and leaves these three unowned. The nearest-looking open issues are about other surfaces: 20261209T104849Z-cloudformation-cloudwatch-2-net-new-causes-an-anomalydetector.md and 20261109T183935Z-cloudformation-cloudwatch-2-net-new-causes-four-aws.md concern CloudFormation physical-resource-ids and Ref handling for AWS::CloudWatch::AnomalyDetector, not the CloudWatch API's own AnomalyDetectorId, and neither mentions ListDashboards' Size.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 1331 steps, 1272 passed, 59 mismatched, score 95.6%). The three unowned monitoring clusters:

Cause 1 — PutAnomalyDetector, expected 200, actual 200 (divergence_key service=monitoring|PutAnomalyDetector|status=200->200|keys=$.AnomalyDetectorId):
  $.AnomalyDetectorId: value_mismatch (expected '<shaped-not-asserted>', got '17abdca9-cdf5-4c56-b02f-b59f9e4d9c11')
  affected 2: cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1, cwp-delete-anomaly-detector-describe-empty#task#1
  Expected: an AnomalyDetectorId of AWS's recorded shape, within @length 1..128 and @pattern ^[A-Za-z0-9_./:%()+-]+$, derived from the detector's metric identity. Actual: a freshly generated random UUID.

Cause 2 — DescribeAnomalyDetectors, expected 200, actual 200 (divergence_key service=monitoring|DescribeAnomalyDetectors|status=200->200|keys=$.AnomalyDetectors[0].AnomalyDetectorId):
  $.AnomalyDetectors[0].AnomalyDetectorId: value_mismatch (expected '<shaped-not-asserted>', got '1e5b187d-5f6d-4494-98e3-034286615c4f')
  affected 2: cwa-range-operator-threshold-metric-id#task#7, cwp-delete-anomaly-detector-describe-empty#task#2
  Expected: the same AWS-shaped identifier on the listed detector. Actual: the stored random UUID.

Cause 3 — ListDashboards, expected 200, actual 200 (divergence_key service=monitoring|ListDashboards|status=200->200|keys=$.DashboardEntries[0].Size):
  $.DashboardEntries[0].Size: value_mismatch (expected 323, got 130)
  affected 1: monitoring-dashboard-tags-and-not-found-boundary#task#2
  Expected: Size == the byte length of the DashboardBody as submitted to PutDashboard (323 bytes for this fixture's body). Actual: 130, the length of a normalised/compacted rendering of that body.

No status, error code or error message diverges in any of the three — each response is a 200 with the correct member set, and only the member values above are wrong.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 wire corpus against the emulator built from this checkout, or reproduce each cause directly against the monitoring (CloudWatch) endpoint:

Cause 1: PutAnomalyDetector with a SingleMetricAnomalyDetector (namespace Sim2Real/Probe, a metric name, a stat) and read $.AnomalyDetectorId from the 200 response — it is a random UUID. Call PutAnomalyDetector again with the identical detector and observe the id is not stable. Fixture cw-anomaly-detector-adaptation-speed-out-of-enum-refused, step task#1.

Cause 2: after that create, call DescribeAnomalyDetectors (no filters, or Namespace=Sim2Real/Probe) and read $.AnomalyDetectors[0].AnomalyDetectorId — the same UUID shape is returned for the stored detector. Fixture cwa-range-operator-threshold-metric-id, step task#7.

Cause 3: PutDashboard with a multi-line DashboardBody, then ListDashboards and compare $.DashboardEntries[0].Size against the byte length of the body you submitted (and against the body GetDashboard returns) — the reported Size is the length of a compacted rendering, not of the stored bytes. Fixture monitoring-dashboard-tags-and-not-found-boundary, step task#2.

## Disposition

All three causes DECLINED, with no behaviour change: each is a 200 whose member already has the
modelled type and format and already keeps every invariant a client can rely on, and what the
report asks for in its place is one recording's own instance.

* Causes 1 and 2 — a per-run, server-generated identifier. `AnomalyDetectorId` is a value the
  SERVICE generates once per model; the model fixes only its length (1..128) and its character set
  (`^[A-Za-z0-9_./:%()+-]+$`) and says nothing about its internal structure, and the value this
  emulator reports has that type and format and keeps the identifier's invariants: it is unique per
  model, the write and both read surfaces report the same bytes stably, and it is accepted back by
  `DescribeAnomalyDetectors$AnomalyDetectorIds` and by `DeleteAnomalyDetector`. The report's own
  stated consequence — "re-PUTs the same single-metric detector … gets a different value every
  call" — does not hold: which model a write acts on is decided by what the model WATCHES
  (`src/state.rs`, `AnomalyDetectorForm::detector_key`), so a second write of one identity updates
  that model and reports the identifier it already carries. The coordinates of that identity no
  sibling suite covered are now pinned by `tests/all/anomaly_detector_identity_spellings.rs`: the
  ACCOUNT as a spelling of one identity (the caller's own id named where the first write left it
  out) and as a coordinate that tells two models apart (another account's series), the metric
  characteristics as a property that is not identity, a dimension VALUE's case, and a metric-math
  model's expression as a coordinate of its own — each row asserting the relation where a client
  meets it: the write's own answer, the listing, the identifier filter and the delete. The
  spellings `tests/all/anomaly_detectors.rs` already owns (the deprecated flat members against the
  structure, a dimension list reordered, a training configuration added) and the coordinates
  `tests/all/anomaly_detector_identity.rs` already owns (another statistic, another dimension,
  another metric name) are not restated there.
* The shape CLASS the corpus asserts for those two members is withheld from the replay report
  (`<shaped-not-asserted>`, "recorded values withheld") and is not derivable from the model or from
  any documented CloudWatch rule. Five renderings that all satisfy the model have now been tried
  against it and each failed the same assertion — a 64-character definition digest
  (20261029T203422Z), a bare uuid (20261119T135304Z), `<uuid>/<epoch-millis>` (20261126T024948Z), a
  32-character hexadecimal run (20261127T053444Z) and, under this report's own hypothesis, the
  identity of the series rendered into the modelled character set and joined with `:`
  (`<account>:<namespace>:<metric>:<stat>`, tried and re-replayed while working this report).
  Matching it would mean fitting the recorded instance, and deriving a server-generated id from the
  request to make a replay match is exactly what a fix may not do, so the minted value stands.
* Cause 3 — not a defect. `DashboardEntry$Size` ("The size of the dashboard, in bytes.") is the byte
  length of the document the service HOLDS: the submitted text, byte for byte, completed with the
  top-level members of the dashboard body structure the body left to the service
  (`src/state/dashboard_document.rs`, counted once by `src/ops/put_dashboard.rs` and projected by
  `src/ops/list_dashboards.rs`). That rule states four of this corpus's five recorded dashboard
  sizes EXACTLY — 125 bytes recorded at 149 and 141 bytes recorded at 165, each its own text plus
  the 24 bytes of the one member the service fills in — and those units replay clean. This
  fixture's body is recorded at 323, which exceeds its own text by 217 bytes; no function of
  anything the replayed request carries produces that number, the report's "Size == byte length of
  the body as submitted" is not that number either, and a completion spanning the whole document
  would move the four clean units off their recorded sizes and contradict the corpus's own
  `GetDashboard` recordings, which answer the submitted text byte for byte. The three earlier
  reports of this same unit (20261119T041656Z, 20261130T092756Z, 20261204T134413Z) measured the
  other candidates (the compact rendering, the dashboard's name, its ARN, its tags in five
  spellings, a per-tag cost) and none is 217 bytes. The rule stands as implemented, pinned by
  `tests/all/dashboard_document_size.rs`, `tests/all/dashboard_size_completion_offset.rs` and
  `tests/all/dashboard_size_current_document.rs`.
* Consequence: the three replay keys
  `monitoring|PutAnomalyDetector|2xx->2xx|$.AnomalyDetectorId`,
  `monitoring|DescribeAnomalyDetectors|2xx->2xx|$.AnomalyDetectors[*].AnomalyDetectorId` and
  `monitoring|ListDashboards|2xx->2xx|$.DashboardEntries[*].Size` still mismatch on those withheld
  expectations. No status, error code, error message or other member diverges in any of the three.
