Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-create-performance-monitor-target-count-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-create-performance-monitor-target-count-bounds networkflowmonitor-update-scope-resources-to-add-count-bounds networkflowmonitor-performance-monitor-query-filter-count-bound networkflowmonitor-update-performance-monitor-targets-to-add-bound networkflowmonitor-create-monitor-client-token-length-rejected networkflowmonitor-update-monitor-remote-type-outside-enum-rejected networkflowmonitor-workload-insights-query-metric-name-enum
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|CreatePerformanceMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|UpdateScope|4xx->4xx|$.message
Issue-Key: networkflowmonitor|StartQueryPerformanceMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|UpdatePerformanceMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|CreateMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|UpdateMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|StartQueryWorkloadInsightsTopContributors|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 6ae2b944d6d0258fb17a91070192332d40dd3aa9

# networkflowmonitor ValidationException messages omit the rejected value and re-order constraint clauses and enum value sets (7 causes)

> _Note: this issue was identified against the code base at commit `6ae2b944d6d0258fb17a91070192332d40dd3aa9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePerformanceMonitor

## Description
Seven distinct defects in the shared ValidationException message renderer used by this service's input validation. Every one of them answers with the correct HTTP status (400) and the correct error class (ValidationException) — the divergence is the message text, which for this error class is part of the contract: the text is the Smithy-framework constraint-violation sentence and clients and operators read the member path, the rejected value and the constraint clause out of it.

Cause 1 of 7 — CreatePerformanceMonitor, empty targets, rejected value not rendered.
AWS: Smithy: CreatePerformanceMonitor.targets @length min 1 max 100, @required; error ValidationException (httpError 400). The recorded refusal is "1 validation error detected: Value '[]' at 'targets' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text: "<n> validation error(s) detected: Value '<rendered value>' at '<member path>' failed to satisfy constraint: Member must have length greater than or equal to <min>"; the variable parts are the rendered request value, the member path and the limit from the model.
Emulator: emits the same sentence with the "Value '<rendered value>'" segment collapsed to a bare "Value": "1 validation error detected: Value at 'targets' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: a client or operator parsing/logging the standard constraint sentence cannot recover which value was refused, and any assertion on AWS's sentence form fails even though the request was refused for the right reason.
Fix: the collection-constraint branch of the shared validation-message renderer the ops handlers call — it must render the offending collection value (empty list as '[]') into the sentence rather than dropping the clause.
Traces: networkflowmonitor-create-performance-monitor-target-count-bounds#task#1 (also task#2).

Cause 2 of 7 — UpdateScope, empty resourcesToAdd, rejected value not rendered.
AWS: Smithy: UpdateScope.resourcesToAdd @length min 1 max 1000; error ValidationException (400). Recorded: "1 validation error detected: Value '[]' at 'resourcesToAdd' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: "1 validation error detected: Value at 'resourcesToAdd' failed to satisfy constraint: Member must have length greater than or equal to 1" — same dropped value segment as cause 1, on a different member, so the renderer and not one handler is at fault.
Why: same as cause 1.
Fix: same renderer branch.
Traces: networkflowmonitor-update-scope-resources-to-add-count-bounds#task#1 (also task#4).

Cause 3 of 7 — StartQueryPerformanceMonitor, filterParameters past its ceiling, rejected list not rendered.
AWS: Smithy: StartQueryPerformanceMonitor.filterParameters @length min 0 max 10; error ValidationException (400). Recorded: "1 validation error detected: Value '[FilterParameter(field=<field>, operator=<operator>, values=[<values>]), ...]' at 'filterParameters' failed to satisfy constraint: Member must have length less than or equal to 10". Fixed text is the constraint sentence; the variable part is the list rendered as the Java-style bracketed sequence of FilterParameter(field=..., operator=..., values=[...]) elements taken from the request, one per submitted filter.
Emulator: "1 validation error detected: Value at 'filterParameters' failed to satisfy constraint: Member must have length less than or equal to 10" — the whole rendered-structure list is absent.
Why: the refusal no longer tells the caller which filters were submitted, and differs from AWS's sentence for every over-ceiling query.
Fix: the renderer must have a structure-list rendering (type name + member=value pairs) for lists of modelled structures, not only for scalars.
Traces: networkflowmonitor-performance-monitor-query-filter-count-bound#task#2.

Cause 4 of 7 — UpdatePerformanceMonitor, targetsToAdd past its ceiling, rejected list not rendered.
AWS: Smithy: UpdatePerformanceMonitor.targetsToAdd @length max 100; error ValidationException (400). Recorded: "1 validation error detected: Value '[PerformanceMonitorTarget(type=<type>, identifier=<identifier>), ...]' at 'targetsToAdd' failed to satisfy constraint: Member must have length less than or equal to 100" — again the bracketed rendering of the submitted structures, values taken from the request.
Emulator: the same sentence without the rendered list.
Why: same as cause 3.
Fix: same renderer branch as cause 3.
Traces: networkflowmonitor-update-performance-monitor-targets-to-add-bound#task#2.

Cause 5 of 7 — CreateMonitor, clientToken violating both pattern and length: the two clauses are emitted in the wrong order.
AWS: Smithy: CreateMonitor.clientToken targets UuidString, @length min 36 max 36, @pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$, @idempotencyToken; error ValidationException (400). When one member violates two constraints AWS reports "2 validation errors detected: " and then the PATTERN clause first and the LENGTH clause second, each as "Value '<value>' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" / "... Member must have length greater than or equal to 36", joined by "; ".
Emulator: emits the same two clauses with the length clause first and the pattern clause second.
Why: the message a client sees for a malformed idempotency token differs from AWS's, and clause order is the only thing distinguishing these two otherwise identical responses, so any comparison against the recorded text fails.
Fix: the per-member clause ordering in the validation-message renderer — pattern violations precede length violations for the same member.
Traces: networkflowmonitor-create-monitor-client-token-length-rejected#task#1 (also task#2).

Cause 6 of 7 — UpdateMonitor, remote resource type outside the enum: the enum value set is sorted instead of being emitted in AWS's order.
AWS: Smithy: UpdateMonitor.remoteResourcesToRemove -> MonitorRemoteResource.type -> MonitorRemoteResourceType (enum). Recorded refusal: "1 validation error detected: Value '<value>' at 'remoteResourcesToRemove.<index>.member.type' failed to satisfy constraint: Member must satisfy enum value set: [AWS::AvailabilityZone, AWS::Region, AWS::EC2::VPC, AWS::EC2::Subnet, AWS::AWSService]". Fixed text is the sentence and the bracketed value set in exactly that order (recorded behavior only — it is neither the model's declaration order nor lexicographic); the variable parts are the rejected value and the member path with its index.
Emulator: lexicographically sorts the set: "... enum value set: [AWS::AWSService, AWS::AvailabilityZone, AWS::EC2::Subnet, AWS::EC2::VPC, AWS::Region]".
Why: the refusal advertises a differently-ordered set of valid values than AWS; a client or test that matches the documented sentence does not match.
Fix: the enum-constraint branch of the renderer must emit the service's fixed value-set order (per enum), not sort the values.
Traces: networkflowmonitor-update-monitor-remote-type-outside-enum-rejected#task#1 (also task#2).

Cause 7 of 7 — StartQueryWorkloadInsightsTopContributors, metricName outside the enum: same sorting defect on a second enum.
AWS: Smithy: StartQueryWorkloadInsightsTopContributors.metricName -> WorkloadInsightsMetric, @required. Recorded: "1 validation error detected: Value '<value>' at 'metricName' failed to satisfy constraint: Member must satisfy enum value set: [DATA_TRANSFERRED, TIMEOUTS, RETRANSMISSIONS]" (recorded behavior only for the ordering; the model declares TIMEOUTS, RETRANSMISSIONS, DATA_TRANSFERRED).
Emulator: "... enum value set: [DATA_TRANSFERRED, RETRANSMISSIONS, TIMEOUTS]" — sorted.
Why: same as cause 6; confirms the sort is global rather than one enum's table.
Fix: same renderer branch as cause 6.
Traces: networkflowmonitor-workload-insights-query-metric-name-enum#task#2.

Related but NOT covering these: the resolved issue "NetworkFlowMonitor error messages not rendered in AWS's known forms (ARN-qualified not-found, sorted enum value set)" introduced the sorted rendering; a resolved issue never covers a live failure, and causes 6-7 show the sort is now itself the divergence.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator; all seven clusters are status-correct, message-divergent.

1) networkflowmonitor-create-performance-monitor-target-count-bounds#task#1 (CreatePerformanceMonitor), 400 vs 400, $.message:
   expected "1 validation error detected: Value '[]' at 'targets' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual   "1 validation error detected: Value at 'targets' failed to satisfy constraint: Member must have length greater than or equal to 1"
2) networkflowmonitor-update-scope-resources-to-add-count-bounds#task#1 (UpdateScope), 400 vs 400, $.message:
   expected "1 validation error detected: Value '[]' at 'resourcesToAdd' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual   "1 validation error detected: Value at 'resourcesToAdd' failed to satisfy constraint: Member must have length greater than or equal to 1"
3) networkflowmonitor-performance-monitor-query-filter-count-bound#task#2 (StartQueryPerformanceMonitor), 400 vs 400, $.message:
   expected "1 validation error detected: Value '[FilterParameter(field=local_az_id, operator=EQUALS, values=[...]), ... x11]' at 'filterParameters' failed to satisfy constraint: Member must have length less than or equal to 10"
   actual   "1 validation error detected: Value at 'filterParameters' failed to satisfy constraint: Member must have length less than or equal to 10"
4) networkflowmonitor-update-performance-monitor-targets-to-add-bound#task#2 (UpdatePerformanceMonitor), 400 vs 400, $.message:
   expected "1 validation error detected: Value '[PerformanceMonitorTarget(type=AWS::EC2::VPC, identifier=<vpc arn>), ...]' at 'targetsToAdd' failed to satisfy constraint: Member must have length less than or equal to 100"
   actual   same sentence with no rendered value
5) networkflowmonitor-create-monitor-client-token-length-rejected#task#1 (CreateMonitor), 400 vs 400, $.message:
   expected "2 validation errors detected: Value '<token>' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}; Value '<token>' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 36"
   actual   the same two clauses with length first, pattern second
6) networkflowmonitor-update-monitor-remote-type-outside-enum-rejected#task#1 (UpdateMonitor), 400 vs 400, $.message:
   expected "... enum value set: [AWS::AvailabilityZone, AWS::Region, AWS::EC2::VPC, AWS::EC2::Subnet, AWS::AWSService]"
   actual   "... enum value set: [AWS::AWSService, AWS::AvailabilityZone, AWS::EC2::Subnet, AWS::EC2::VPC, AWS::Region]"
7) networkflowmonitor-workload-insights-query-metric-name-enum#task#2 (StartQueryWorkloadInsightsTopContributors), 400 vs 400, $.message:
   expected "... enum value set: [DATA_TRANSFERRED, TIMEOUTS, RETRANSMISSIONS]"
   actual   "... enum value set: [DATA_TRANSFERRED, RETRANSMISSIONS, TIMEOUTS]"

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: POST /performance-monitors with targets: [] -> compare $.message against the recorded sentence.
3. Cause 2: PATCH /scopes/{scopeId} with resourcesToAdd: [] on an existing scope.
4. Cause 3: POST /performance-monitors/{monitorName}/queries with 11 filterParameters entries.
5. Cause 4: PATCH /performance-monitors/{monitorName} with more than 100 targetsToAdd entries.
6. Cause 5: POST /monitors with a clientToken that is both shorter than 36 chars and outside the UUID pattern; check clause order.
7. Cause 6: PATCH /monitors/{monitorName} with remoteResourcesToRemove[1].type = "AWS::EC2::Instance"; check the bracketed enum value set order.
8. Cause 7: POST /workloadInsights/{scopeId}/topContributorsQueries with metricName "retransmissions"; check the enum value set order.
Each step must reproduce AWS's sentence byte-for-byte apart from request-supplied values.
