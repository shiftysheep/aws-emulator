Issue-Source: trace-sweep-divergence
Issue-Trace: application-signals-service-key-attribute-name-grammar
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-signals-service-key-attribute-name-grammar application-signals-slo-dependency-key-attribute-value-length application-signals-slo-list-metric-source-attribute-value-length application-signals-untag-resource-tag-key-length-bounds application-signals-list-services-request-bounds
Issue-Shape-Id: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Key: application-signals|GetService|4xx->4xx|$.message
Issue-Key: application-signals|CreateServiceLevelObjective|4xx->4xx|$.message
Issue-Key: application-signals|ListServiceLevelObjectives|4xx->4xx|$.message
Issue-Key: application-signals|UntagResource|4xx->4xx|$.message
Issue-Key: application-signals|ListServices|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Trace-Services: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# application-signals ValidationException messages diverge from AWS wording across collection-member constraint checks

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetService

## Description
Five distinct causes, all application-signals, all returning the right HTTP status but the WRONG ValidationException message text. The status (400) and the error shape match on every one of them; only the message body diverges, and the message body is a requirement. Four causes share one root defect — the emulator renders constraint violations on COLLECTION members (map keys, map values, list members) with its own path/clause format instead of AWS's aggregated Smithy constraint-list format — and the fifth is an invented time-range sentence. NOTE: this issue is unrelated to the two open CreateServiceLevelObjective ConflictException issues (20261102T091730Z-... and 20261201T110112Z-...), which concern 409 conflict wording, not 400 validation wording. Five causes must be closed before submitting.

=== Cause 1 of 5: GetService reports the wrong rule entirely for an invalid KeyAttributes map KEY ===
AWS: Smithy: GetService.KeyAttributes targets Attributes (map, @length min 1 max 4) whose key shape KeyAttributeName carries @pattern ^[a-zA-Z]{1,50}$; modeled error ValidationException, httpError 400. When a supplied map key does not match that key pattern, AWS answers 400 ValidationException with message "1 validation error detected: Value at 'keyAttributes' failed to satisfy constraint: Map keys must satisfy constraint: [Member must satisfy regular expression pattern: [a-zA-Z]{1,50}]". Fixed text: "<N> validation error(s) detected: Value at '<member path>' failed to satisfy constraint: Map keys must satisfy constraint: [Member must satisfy regular expression pattern: <pattern>]". Variable parts: the error count, the wire member path of the offending input member ('keyAttributes'), and the pattern as the model states it. The key-grammar rule is checked BEFORE any entity-identity rule, so the grammar violation is what is reported.
Emulator: answers 400 with message "1 validation error detected: Value at 'keyAttributes' failed to satisfy constraint: Member must contain the entity identity attribute 'Environment'" — a different rule about a different problem, which the model does not state for a malformed key name.
Why: a client that sent a syntactically invalid key attribute name is told to add an 'Environment' attribute. Adding Environment does not fix the request, so retry logic and validation-surfacing UIs loop or report an unactionable cause, and SDK/console users cannot find the real offending key.
Fix: GetService's input validation — the KeyAttributes map key-pattern check must run before the entity-identity completeness check, and must emit the aggregated "Map keys must satisfy constraint: [...]" rendering.
Traces: application-signals-service-key-attribute-name-grammar#task#2 (also task#3, task#4 in the same cluster).

=== Cause 2 of 5: CreateServiceLevelObjective renders a dependency map VALUE violation with a per-entry path and only one clause ===
AWS: Smithy: CreateServiceLevelObjective.SliConfig -> ServiceLevelIndicatorConfig -> sliMetricConfig -> DependencyConfig.DependencyKeyAttributes targets Attributes, whose value shape KeyAttributeValue carries @length min 1 max 1024 and @pattern ^[ -~]*[!-~]+[ -~]*$; modeled error ValidationException, httpError 400. AWS answers 400 with message "1 validation error detected: Value at 'sliConfig.sliMetricConfig.dependencyConfig.dependencyKeyAttributes' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [ -~]*[!-~]+[ -~]*]". Fixed text: the "...failed to satisfy constraint: Map value must satisfy constraint: [...]" frame, with ALL of the value shape's constraints listed in model order inside the brackets. Variable parts: the error count, the dotted wire path of the MAP member itself (not of the offending entry), and the limits/pattern taken from the model. AWS names the map member and never the individual key.
Emulator: answers 400 with "1 validation error detected: Value at 'sliConfig.sliMetricConfig.dependencyConfig.dependencyKeyAttributes.Name' failed to satisfy constraint: Member must have length less than or equal to 1024" — it appends the offending entry key to the path and emits only the single clause that tripped.
Why: clients and test suites that match on AWS's validation text (or parse the bracketed constraint list to render field-level errors) see neither the documented path nor the constraint list, so error-mapping code that is correct against AWS fails against the emulator; the path it does emit ('...dependencyKeyAttributes.Name') is not a member path AWS ever produces.
Fix: the shared constraint-violation message serializer for map members, used by CreateServiceLevelObjective's validation.
Traces: application-signals-slo-dependency-key-attribute-value-length#task#3 (also task#4).

=== Cause 3 of 5: ListServiceLevelObjectives renders a metric-source map VALUE violation the same wrong way ===
AWS: Smithy: ListServiceLevelObjectives.MetricSource -> MetricSource.MetricSourceAttributes targets the same Attributes map (value @length 1..1024, @pattern ^[ -~]*[!-~]+[ -~]*$); modeled error ValidationException, httpError 400. AWS answers 400 with "1 validation error detected: Value at 'metricSource.metricSourceAttributes' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [ -~]*[!-~]+[ -~]*]" — same fixed frame as Cause 2, with the map member's own path as the variable part.
Emulator: answers 400 with "1 validation error detected: Value at 'metricSource.metricSourceAttributes.Detail' failed to satisfy constraint: Member must have length less than or equal to 1024" — offending entry key appended, constraint list reduced to one clause.
Why: same client impact as Cause 2 on a read path, so even a listing call cannot be used to probe validation behavior consistently.
Fix: same map-member constraint-message serializer, reached from ListServiceLevelObjectives' validation.
Traces: application-signals-slo-list-metric-source-attribute-value-length#task#3 (also task#4).

=== Cause 4 of 5: UntagResource renders a LIST member length violation with an index path and only one clause ===
AWS: Smithy: UntagResource.TagKeys targets TagKeyList (@length min 0 max 200) whose member TagKey carries @length min 1 max 128. AWS answers 400 with "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]". Fixed text: the "...failed to satisfy constraint: Member must satisfy constraint: [...]" frame listing BOTH bounds of the member shape. Variable parts: the error count, the list member's wire path ('tagKeys'), and the two limits from the model. AWS names the list, not the offending index.
Emulator: answers 400 with "1 validation error detected: Value at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" — an index-and-member path AWS does not emit, and only the upper bound.
Why: a client sending both an over-long and an empty tag key gets a message naming one bound and a path shape it cannot map back to its request, so tag-cleanup tooling misreports which key was rejected and why.
Fix: the same constraint-violation message serializer for list members, reached from UntagResource's validation.
Traces: application-signals-untag-resource-tag-key-length-bounds#task#2 (also task#3).

=== Cause 5 of 5: ListServices invents a time-range message containing per-run timestamps ===
AWS: Smithy: ListServices.StartTime and ListServices.EndTime are both required @httpQuery Timestamp members; modeled error ValidationException, httpError 400. When StartTime is later than EndTime, AWS answers 400 with the message "Start time cannot be later than the end time" — the whole message is fixed text with NO variable parts: it echoes neither timestamp.
Emulator: answers 400 with "Invalid start time <start> and end time <end> provided: start time must be before end time", interpolating the two request timestamps as formatted date strings.
Why: the message differs in wording from AWS's, and it additionally embeds request-dependent values in a message AWS keeps constant, so any client or test asserting on AWS's sentence never matches.
Fix: ListServices' request validation — emit the constant sentence for the start/end ordering check.
Traces: application-signals-list-services-request-bounds#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (26 fixtures, 151 steps, 19 mismatched). Expected values are from the recorded AWS responses; actual values are the emulator's.

Cause 1 — GetService, fixture application-signals-service-key-attribute-name-grammar step task#4 (cluster also covers task#3, task#4; status 400 expected, 400 actual):
  expected $.message: "1 validation error detected: Value at 'keyAttributes' failed to satisfy constraint: Map keys must satisfy constraint: [Member must satisfy regular expression pattern: [a-zA-Z]{1,50}]"
  actual   $.message: "1 validation error detected: Value at 'keyAttributes' failed to satisfy constraint: Member must contain the entity identity attribute 'Environment'"

Cause 2 — CreateServiceLevelObjective, fixture application-signals-slo-dependency-key-attribute-value-length step task#3 (cluster also covers task#4; 400 -> 400):
  expected $.message: "1 validation error detected: Value at 'sliConfig.sliMetricConfig.dependencyConfig.dependencyKeyAttributes' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [ -~]*[!-~]+[ -~]*]"
  actual   $.message: "1 validation error detected: Value at 'sliConfig.sliMetricConfig.dependencyConfig.dependencyKeyAttributes.Name' failed to satisfy constraint: Member must have length less than or equal to 1024"

Cause 3 — ListServiceLevelObjectives, fixture application-signals-slo-list-metric-source-attribute-value-length step task#3 (cluster also covers task#4; 400 -> 400):
  expected $.message: "1 validation error detected: Value at 'metricSource.metricSourceAttributes' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [ -~]*[!-~]+[ -~]*]"
  actual   $.message: "1 validation error detected: Value at 'metricSource.metricSourceAttributes.Detail' failed to satisfy constraint: Member must have length less than or equal to 1024"

Cause 4 — UntagResource, fixture application-signals-untag-resource-tag-key-length-bounds step task#2 (cluster also covers task#3; 400 -> 400):
  expected $.message: "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"
  actual   $.message: "1 validation error detected: Value at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 5 — ListServices, fixture application-signals-list-services-request-bounds step task#4 (400 -> 400):
  expected $.message: "Start time cannot be later than the end time"
  actual   $.message: "Invalid start time Tue Dec 29 10:58:57 UTC 2026 and end time Tue Dec 29 08:58:57 UTC 2026 provided: start time must be before end time" (the two dates are this run's request values; the defect is the wording plus the fact that AWS interpolates nothing)

Model grounding (smithy_query on services/service-com-amazonaws-applicationsignals-applicationsignals/smithy-model/com-amazonaws-applicationsignals-applicationsignals.json): protocol restJson1; Attributes = map<KeyAttributeName(@pattern ^[a-zA-Z]{1,50}$), KeyAttributeValue(@length 1..1024, @pattern ^[ -~]*[!-~]+[ -~]*$)>, @length 1..4; TagKeyList @length 0..200 of TagKey @length 1..128; ValidationException has member `message` and httpError 400.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus); all five causes reproduce as $.message / status-400 mismatches.
3. Per cause, individually:
   a. GetService with a KeyAttributes map key that violates ^[a-zA-Z]{1,50}$ (e.g. a key containing a digit or hyphen) plus valid StartTime/EndTime -> expect 400 with the "Map keys must satisfy constraint: [Member must satisfy regular expression pattern: [a-zA-Z]{1,50}]" message; observe the 'entity identity attribute' message instead. Fixture application-signals-service-key-attribute-name-grammar, step task#2.
   b. CreateServiceLevelObjective with SliConfig.SliMetricConfig.DependencyConfig.DependencyKeyAttributes holding a value longer than 1024 characters -> expect the aggregated "Map value must satisfy constraint: [...]" message at path 'sliConfig.sliMetricConfig.dependencyConfig.dependencyKeyAttributes'; observe a '.Name'-suffixed path and a single clause. Fixture application-signals-slo-dependency-key-attribute-value-length, step task#3.
   c. ListServiceLevelObjectives with MetricSource.MetricSourceAttributes holding an over-long value -> same expectation at 'metricSource.metricSourceAttributes'; observe a '.Detail'-suffixed path. Fixture application-signals-slo-list-metric-source-attribute-value-length, step task#3.
   d. UntagResource with a TagKeys list containing a key longer than 128 characters -> expect "Value at 'tagKeys' ... Member must satisfy constraint: [<=128, >=1]"; observe "Value at 'tagKeys.1.member' ..." with only the <=128 clause. Fixture application-signals-untag-resource-tag-key-length-bounds, step task#2.
   e. ListServices with StartTime later than EndTime -> expect exactly "Start time cannot be later than the end time"; observe the timestamp-interpolated sentence. Fixture application-signals-list-services-request-bounds, step task#4.
