Issue-Source: trace-sweep-divergence
Issue-Trace: devops-agent-associate-grafana-tool-classification-enum
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devops-agent-associate-grafana-tool-classification-enum devops-agent-register-sigv4-mcp-signing-service-length devops-agent-list-backlog-tasks-filter-bounds
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent|AssociateService|4xx->4xx|$.fieldList[*].message
Issue-Key: devops-agent|AssociateService|4xx->4xx|$.message
Issue-Key: devops-agent|RegisterService|4xx->4xx|$.fieldList[*].message
Issue-Key: devops-agent|RegisterService|4xx->4xx|$.message
Issue-Key: devops-agent|ListBacklogTasks|4xx->4xx|$.fieldList[*].message
Issue-Key: devops-agent|ListBacklogTasks|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: 3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba

# devops-agent ValidationException and filter-combination messages use non-AWS wording

> _Note: this issue was identified against the code base at commit `3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateService

## Description
The devops-agent emulator rejects the right requests with the right HTTP status and error shape, but renders the human-readable error text differently from AWS in four places. An AWS error message is a requirement (its fixed text exactly, with the variable parts taken from the request and from the model's constraints), so each of these is a wire divergence even though the status matches. This issue bundles 4 causes; ALL FOUR must be closed.

Cause 1 of 4: AssociateService — enum value set in a ValidationException fieldList message is listed in model-declaration order instead of AWS's order.
AWS: Smithy: AssociateService input member `configuration` -> GrafanaServiceDetails; the elevated-tool classification member targets enum ToolClassification, whose values are declared READ_ONLY, MUTATIVE, DESTRUCTIVE; error ValidationException (httpError 400, members message + fieldList). The recorded AWS response is 400 with message "1 validation error detected. Value at '/configuration/mcpservergrafana/enabledElevatedTools/0/toolClassification' failed to satisfy constraint: Member must satisfy enum value set: [DESTRUCTIVE, MUTATIVE, READ_ONLY]" and the same sentence (minus the "N validation error(s) detected." prefix) in fieldList[0].message. Fixed text: "Value at '<json-pointer>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]"; variable parts: the JSON pointer to the offending member (from the request) and the member's enum value set (from the model). The recording shows AWS emits that value set SORTED (DESTRUCTIVE, MUTATIVE, READ_ONLY), not in model-declaration order.
Emulator: returns 400 with the same pointer but the set in declaration order: "... Member must satisfy enum value set: [READ_ONLY, MUTATIVE, DESTRUCTIVE]", in both $.message and $.fieldList[0].message.
Why: clients and test suites that assert on the constraint message (and humans diffing AWS vs emulator output) see a different value set rendering for every enum-constrained member in the service, so every enum validation assertion fails against the emulator.
Fix: the devops-agent shared input-validation layer that renders ValidationException fieldList/message text for enum constraints — emit the enum value set in AWS's order rather than the order the model declares it.
Traces: devops-agent-associate-grafana-tool-classification-enum#task#3.

Cause 2 of 4: RegisterService — length-constraint message uses the one-sided bound phrasing where AWS uses the inclusive-range phrasing.
AWS: Smithy: RegisterService input member `serviceDetails` -> ServiceDetails union member `mcpserversigv4` -> MCPServerSigV4ServiceDetails.authorizationConfig -> MCPServerSigV4AuthorizationConfig.service, target String, required, @length min 1 max 100; error ValidationException (400). The recorded AWS response for an empty string is 400 with message "1 validation error detected. Value with length 0 at '/serviceDetails/mcpserversigv4/authorizationConfig/service' failed to satisfy constraint: Member must have length between 1 and 100, inclusive" and the same sentence in fieldList[0].message. Fixed text: "Value with length <n> at '<json-pointer>' failed to satisfy constraint: Member must have length between <min> and <max>, inclusive"; variable parts: the actual length and pointer (from the request) and min/max (from the member's @length). AWS uses the "between <min> and <max>, inclusive" form whenever the constraint carries BOTH bounds, regardless of which bound was violated.
Emulator: returns 400 but with the one-sided form "Member must have length greater than or equal to 1" in both $.message and $.fieldList[0].message, dropping the max bound.
Why: a client asserting on the documented constraint text, or a user reading the error to learn the allowed range, is told only the violated bound and never the upper limit — the emulator's message is not the message AWS produces for a two-bounded @length.
Fix: the devops-agent shared input-validation layer that renders @length violations — select the "between <min> and <max>, inclusive" phrasing when the member's @length declares both bounds, and reserve the one-sided phrasings for single-bounded constraints.
Traces: devops-agent-register-sigv4-mcp-signing-service-length#task#1 (cluster also covers #task#2).

Cause 3 of 4: ListBacklogTasks — same two-bounded @length phrasing defect on a list member.
AWS: Smithy: ListBacklogTasks input member `filter` -> TaskFilter.status, target TaskStatusList, @length min 1 max 1 (doc: "Filter by status (single value only)"); error ValidationException (400). The recorded AWS response for a two-element status list is 400 with message "1 validation error detected. Value with length 2 at '/filter/status' failed to satisfy constraint: Member must have length between 1 and 1, inclusive" and the same sentence in fieldList[0].message.
Emulator: returns 400 with "Member must have length less than or equal to 1" in both $.message and $.fieldList[0].message.
Why: same as cause 2 — the message a client sees is not AWS's; here it also hides that the member is required to carry exactly one element rather than at most one.
Fix: same validation layer as cause 2; this cause is listed separately because it exercises the max-side violation of a two-bounded @length on a LIST member (cause 2 is the min-side violation on a string), and both renderings must become the inclusive-range form.
Traces: devops-agent-list-backlog-tasks-filter-bounds#task#4.

Cause 4 of 4: ListBacklogTasks — rejected filter/sort combination reports emulator-authored prose instead of AWS's message.
AWS: recorded behavior only (the model declares no filter/sort compatibility rule; ListBacklogTasks has sortField -> TaskSortField, order -> TaskSortOrder default DESC, and filter -> TaskFilter). For a filter + sortField combination AWS does not support, the recording shows HTTP 400 with $.message exactly "Invalid filter + sort combination" — that whole string is fixed text, with no values interpolated from the request.
Emulator: returns 400 with $.message "Only sorting on createdAt is supported when using priority or status filters alone" — a longer, emulator-authored explanation that no AWS response carries.
Why: a client that matches on the service's error text to distinguish an unsupported filter/sort pairing from other 400s never matches, and anything recording emulator output as a fixture captures a message AWS never sends.
Fix: the ListBacklogTasks handler's filter/sort compatibility check — emit AWS's fixed message text for this rejection instead of a locally worded explanation.
Traces: devops-agent-list-backlog-tasks-filter-bounds#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 246 steps, 223 passed).

Cause 1 — fixture devops-agent-associate-grafana-tool-classification-enum step task#3, AssociateService, status 400 expected / 400 actual:
  $.message expected "1 validation error detected. Value at '/configuration/mcpservergrafana/enabledElevatedTools/0/toolClassification' failed to satisfy constraint: Member must satisfy enum value set: [DESTRUCTIVE, MUTATIVE, READ_ONLY]"
  $.message actual   "1 validation error detected. Value at '/configuration/mcpservergrafana/enabledElevatedTools/0/toolClassification' failed to satisfy constraint: Member must satisfy enum value set: [READ_ONLY, MUTATIVE, DESTRUCTIVE]"
  $.fieldList[0].message diverges identically.

Cause 2 — fixture devops-agent-register-sigv4-mcp-signing-service-length step task#1 (cluster affected: task#1, task#2), RegisterService, 400/400:
  expected "...Value with length 0 at '/serviceDetails/mcpserversigv4/authorizationConfig/service' failed to satisfy constraint: Member must have length between 1 and 100, inclusive"
  actual   "...failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 3 — fixture devops-agent-list-backlog-tasks-filter-bounds step task#4, ListBacklogTasks, 400/400:
  expected "...Value with length 2 at '/filter/status' failed to satisfy constraint: Member must have length between 1 and 1, inclusive"
  actual   "...failed to satisfy constraint: Member must have length less than or equal to 1"

Cause 4 — fixture devops-agent-list-backlog-tasks-filter-bounds step task#3, ListBacklogTasks, 400/400:
  $.message expected "Invalid filter + sort combination"
  $.message actual   "Only sorting on createdAt is supported when using priority or status filters alone"

Model evidence (services/service-com-amazonaws-devopsagent-devopsagent/smithy-model/com-amazonaws-devopsagent-devopsagent.json): ToolClassification enum values [READ_ONLY, MUTATIVE, DESTRUCTIVE]; MCPServerSigV4AuthorizationConfig.service @length {min 1, max 100} required; TaskFilter.status @length {min 1, max 1}; ValidationException httpError 400 with required message + fieldList.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture devops-agent-associate-grafana-tool-classification-enum step task#3 — AssociateService with an invalid configuration.mcpservergrafana.enabledElevatedTools[0].toolClassification; compare $.message and $.fieldList[0].message enum value set ordering.
4. Cause 2: replay fixture devops-agent-register-sigv4-mcp-signing-service-length steps task#1 and task#2 — RegisterService with serviceDetails.mcpserversigv4.authorizationConfig.service set to the empty string; compare the @length phrasing.
5. Cause 3: replay fixture devops-agent-list-backlog-tasks-filter-bounds step task#4 — ListBacklogTasks with a two-element filter.status; compare the @length phrasing.
6. Cause 4: replay fixture devops-agent-list-backlog-tasks-filter-bounds step task#3 — ListBacklogTasks with an unsupported filter + sortField combination; compare $.message.
