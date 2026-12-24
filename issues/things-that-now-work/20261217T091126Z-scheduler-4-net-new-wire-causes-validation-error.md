Issue-Source: trace-sweep-divergence
Issue-Trace: delete-schedule-client-token-length-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: delete-schedule-client-token-length-bounds update-schedule-eventbridge-source-length-bounds scheduler-create-schedule-eventbus-v2-raw-metadata-value-min-length scheduler-create-schedule-put-events-v2-source-length-limit scheduler-create-schedule-raw-events-metadata-key-length-bounds
Issue-Shape-Id: com.amazonaws.scheduler#AWSChronosService
Issue-Key: scheduler|DeleteSchedule|4xx->4xx|$.Message
Issue-Key: scheduler|UpdateSchedule|4xx->4xx|$.Message
Issue-Key: scheduler|CreateSchedule|4xx->4xx|$.Message
Issue-Key: scheduler|CreateSchedule|4xx->2xx|$.Message
Issue-Key: scheduler|CreateSchedule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: scheduler|CreateSchedule|4xx->2xx|status
Issue-Key: scheduler|GetSchedule|4xx->2xx|$.Message
Issue-Key: scheduler|GetSchedule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: scheduler|GetSchedule|4xx->2xx|status
Issue-Key: scheduler|DeleteSchedule|4xx->2xx|status
Issue-Key: scheduler|CreateSchedule|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: scheduler|CreateSchedule|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# scheduler: 4 net-new wire causes — validation-error ordering, map-constraint message form, an unsupported Target parameter block accepted, and unvalidated Metadata keys

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Four distinct root causes in the EventBridge Scheduler control plane, each grounded in mismatching steps of the simparity-wire-aws-v1 replay (7 divergence clusters / 9 steps, all service=scheduler, none marked stub_path or owned_by). ALL FOUR must be closed before this issue is submitted.

Cause 1 of 4: when ONE member violates SEVERAL constraints, the accumulated validation errors are emitted in the wrong order — the emulator puts the length clause before the pattern clause, AWS puts the pattern clause first.
AWS: Smithy: DeleteSchedule.ClientToken -> com.amazonaws.scheduler#ClientToken @length(min 1, max 64) + @pattern "^[a-zA-Z0-9-_]+$"; UpdateSchedule.Target.EventBridgeParameters.Source -> com.amazonaws.scheduler#Source @length(min 1, max 256) + @pattern "^(?=[/\\.\\-_A-Za-z0-9]+)((?!aws\\.).*)|(\\$(\\.[\\w_-]+(\\[(\\d+|\\*)\\])*)*)$"; error ValidationException, httpError 400. An empty string violates both the pattern and the minimum length, so AWS answers HTTP 400 ValidationException with the standard accumulated form: fixed text `2 validation errors detected: ` then, joined by `; `, the PATTERN clause first and the LENGTH clause second — `Value '<submitted value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <the pattern with its ^ and $ anchors stripped>` then `Value '<submitted value>' at '<member path>' failed to satisfy constraint: Member must have length greater than or equal to <min>`. Fixed text: everything except the quoted value, the member path, the pattern and the bound, which come from the request and the model.
Emulator: the status (400), the error code and every clause's wording are right; only the ORDER is inverted — it emits the length clause first and the pattern clause second, on both the DeleteSchedule ClientToken path and the UpdateSchedule Target.EventBridgeParameters.Source path, so the message differs from AWS's for every value of this class.
Why: the message is a requirement, not a per-run value — the order is derived from the request, not from a clock or an id. Any client, golden-output test or log matcher that compares the refusal text (or reads `errors[0]` as 'the first thing wrong with this field') gets a different answer from the emulator than from AWS for every input that breaks two constraints at once.
Fix: the constraint-message formatter in the Scheduler request validation (the accumulator that joins clauses into `N validation errors detected: ...`, shared by the DeleteSchedule and UpdateSchedule handlers' validation chains) — emit a member's pattern violation before its length violation.
Traces: delete-schedule-client-token-length-bounds#task#6 (DeleteSchedule, clientToken='') and update-schedule-eventbridge-source-length-bounds#task#8 (UpdateSchedule, target.eventBridgeParameters.source='').

Cause 2 of 4: a violated MAP VALUE constraint is reported against the individual entry instead of against the map member, and is not labelled as a map-value constraint.
AWS: Smithy: Target.EventBridgePutRawEventsParameters.Metadata -> com.amazonaws.scheduler#EventBridgeMetadataMap, value target EventBridgeMetadataValue @length(min 1) (key target EventBridgeMetadataKey @length(min 1, max 128) + @pattern "^[^/]+$"); error ValidationException, httpError 400. A map entry whose VALUE is empty is refused with HTTP 400 ValidationException whose message is `1 validation error detected: Value '` + the WHOLE submitted map rendered Java-style as `{<key>=<value>}` + `' at 'target.eventBridgePutRawEventsParameters.metadata' failed to satisfy constraint: Map value must satisfy constraint: [` + the value shape's member constraints + `]` — i.e. the path names the MAP member, the quoted value is the rendered MAP, and the clause is `Map value must satisfy constraint: [Member must have length greater than or equal to 1]`. Fixed text: the frame and the `Map value must satisfy constraint:` label; variable: the rendered map and the bound.
Emulator: answers 400 ValidationException but renders the violation as if the entry were a plain member — the quoted value is the bare offending value, the path is the map path with the KEY appended (`target.eventBridgePutRawEventsParameters.metadata.<key>`) and the clause is the bare `Member must have length greater than or equal to 1` with no `Map value must satisfy constraint: [...]` wrapper.
Why: the message is the only description of the fault a caller receives. A client that parses the path to point at the offending input, or compares the refusal text, sees a member path AWS never emits and loses the information that the violation is a map-VALUE constraint; the same formatter is what renders the map-KEY form in Cause 4, so both map constraint classes are mis-worded.
Fix: the constraint-message formatter for MAP-targeted members in the Scheduler request validation (reached from the CreateSchedule handler's validation chain and the identical chain in UpdateSchedule) — report map key/value violations against the map member itself, quoting the rendered map, and wrap the key or value shape's clauses in `Map keys must satisfy constraint: [...]` / `Map value must satisfy constraint: [...]`.
Traces: scheduler-create-schedule-eventbus-v2-raw-metadata-value-min-length#task#7.

Cause 3 of 4: a Target parameter block that is NOT supported for the target the schedule names is accepted (HTTP 200) instead of refused, so a schedule AWS would never have created exists — and every later step that depends on its absence diverges too.
AWS: Smithy: Target carries one templated parameter block per target type (EventBridgeParameters, EventBridgePutEventsV2Parameters, EventBridgePutRawEventsParameters, SqsParameters, EcsParameters, KinesisParameters, SageMakerPipelineParameters) and the shape's own documentation states 'You can only specify one templated or universal target for a schedule' — the model cannot express which block goes with which Target.Arn, so the cross-member rule lives in the handler. When the request carries EventBridgePutEventsV2Parameters for a target that does not support it, CreateSchedule is refused with HTTP 400 ValidationException (x-amzn-errortype: ValidationException) whose message is entirely fixed text apart from the block's name: `Parameters ` + the offending parameter block's member name + ` not supported for the target.` — recorded as `Parameters EventBridgePutEventsV2Parameters not supported for the target.` Nothing is created, so the follow-up GetSchedule answers HTTP 404 ResourceNotFoundException `Schedule ` + the schedule name from the request + ` does not exist.` and the teardown DeleteSchedule answers the same 404.
Emulator: CreateSchedule returns HTTP 200 with a ScheduleArn — no Message, no x-amzn-errortype — so the unsupported block is stored. The schedule then exists, and the two steps that assert its absence invert: GetSchedule returns 200 with the schedule body instead of 404 ResourceNotFoundException, and the teardown DeleteSchedule returns 200 instead of 404.
Why: the caller is handed a ScheduleArn for a schedule configured with a parameter block the target cannot consume, and learns of it only as silent non-delivery at every occurrence rather than as one immediate, actionable 400. The leaked schedule also contaminates the account: it keeps firing, and a later create of the same name collides (see Cause 4).
Fix: the cross-member target-parameter compatibility check in the CreateSchedule handler's validation chain (and the identical chain in UpdateSchedule) — reject a request whose Target carries a templated parameter block that is not the one for the target the Target.Arn names, with the `Parameters <BlockName> not supported for the target.` message, and create nothing. The 404s on GetSchedule/DeleteSchedule follow once no schedule is created.
Traces: scheduler-create-schedule-put-events-v2-source-length-limit#task#4 (CreateSchedule, 400 -> 200; also seen as scheduler-create-schedule-raw-events-metadata-key-length-bounds#task#7), scheduler-create-schedule-put-events-v2-source-length-limit#task#5 (GetSchedule, 404 -> 200; also raw-events-metadata-key-length-bounds#task#9), scheduler-create-schedule-put-events-v2-source-length-limit#teardown#8 (DeleteSchedule, 404 -> 200).

Cause 4 of 4: the Metadata map's KEY constraints are not enforced on CreateSchedule, so a request AWS refuses as a validation error is instead processed as a normal create (here answering 409 ConflictException because the schedule Cause 3 leaked already occupies the name).
AWS: Smithy: EventBridgeMetadataMap key target EventBridgeMetadataKey @length(min 1, max 128) + @pattern "^[^/]+$"; the Metadata member's own documentation states 'Keys must be 1-128 characters and must not contain "/"'; error ValidationException, httpError 400. A key that is empty (or over 128 characters, or contains '/') is refused with HTTP 400 ValidationException whose message is `1 validation error detected: Value '` + the whole submitted map rendered as `{<key>=<value>}` + `' at 'target.eventBridgePutRawEventsParameters.metadata' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [^/]+]` — the bracketed clause list is fixed text in that order (max length, min length, pattern, anchors stripped); only the rendered map varies. Nothing is created.
Emulator: the key constraint is never evaluated — the request is taken as a valid create and answers HTTP 409 ConflictException with x-amzn-errortype: ConflictException and the message `Schedule <name> already exists.`, because the schedule leaked by Cause 3 under the same name is still present. Fixing Cause 3 alone changes this step from a 409 to a 200, not to the required 400: the validation is genuinely absent.
Why: a metadata key AWS would never store is accepted, so the failure surfaces downstream at delivery (or not at all) instead of as an immediate 400, and a client relying on the refusal to validate user-supplied keys gets none. Worse, the emulator answers a CONFLICT for a request that is a VALIDATION error, so a caller retrying under a fresh name is told the input was fine.
Fix: request validation for EventBridgePutRawEventsParameters in the CreateSchedule handler's validation chain (and the identical chain in UpdateSchedule) — enforce the Metadata map-key length 1..128 and pattern [^/]+ BEFORE the name-uniqueness check, and emit the accumulated `Map keys must satisfy constraint: [...]` message through the map formatter of Cause 2.
Traces: scheduler-create-schedule-raw-events-metadata-key-length-bounds#task#8. Adjacent, NOT a duplicate: open issue 20261217T025809Z-scheduler-5-net-new-causes-a-key-policy.md describes the same missing map-key enforcement from the BEHAVIORAL corpus (its Cause 2) but carries none of this corpus's replay keys, so this wire step is not covered by it and is not marked owned_by in the replay report; closing it must also satisfy this fixture step.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator: 683/692 steps passed (98.7%), 9 mismatched, 0 errored, 0 blocked, 7 divergence clusters — all 7 on service=scheduler, all with empty stub_path and empty owned_by. Hosts, ports, generated schedule names (sim2real-probe-sched-v2-*, sim2real-probe-schmeta-no-*), ARNs, timestamps and request ids are per-run values; the requirements are the HTTP status, the error code and the message templates below.

Cause 1
  delete-schedule-client-token-length-bounds#task#6 — DeleteSchedule, status 400 expected and 400 returned; $.Message value_mismatch.
    expected: "2 validation errors detected: Value '' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+; Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1"
    actual:   "2 validation errors detected: Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+"
  update-schedule-eventbridge-source-length-bounds#task#8 — UpdateSchedule, status 400 expected and 400 returned; $.Message value_mismatch, identical inversion on 'target.eventBridgeParameters.source':
    expected: pattern clause "Member must satisfy regular expression pattern: (?=[/\\.\\-_A-Za-z0-9]+)((?!aws\\.).*)|(\\$(\\.[\\w_-]+(\\[(\\d+|\\*)\\])*)*)" first, then "Member must have length greater than or equal to 1"
    actual:   the length clause first, then the identical pattern clause
  Only the clause order differs; every other character of both messages matches.

Cause 2
  scheduler-create-schedule-eventbus-v2-raw-metadata-value-min-length#task#7 — CreateSchedule, status 400 expected and 400 returned; $.Message value_mismatch.
    expected: "1 validation error detected: Value '{tenant=}' at 'target.eventBridgePutRawEventsParameters.metadata' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length greater than or equal to 1]"
    actual:   "1 validation error detected: Value '' at 'target.eventBridgePutRawEventsParameters.metadata.tenant' failed to satisfy constraint: Member must have length greater than or equal to 1"
    ('tenant' is the submitted key and the empty string the submitted value; the map rendering '{<key>=<value>}', the map member path and the 'Map value must satisfy constraint: [...]' wrapper are the fixed form.)

Cause 3
  scheduler-create-schedule-put-events-v2-source-length-limit#task#4 — CreateSchedule: status expected 400, got 200; $.Message missing (expected 'Parameters EventBridgePutEventsV2Parameters not supported for the target.', got None); $headers.x-amzn-errortype missing (a shaped ValidationException header expected, got None). Cluster also covers scheduler-create-schedule-raw-events-metadata-key-length-bounds#task#7.
  scheduler-create-schedule-put-events-v2-source-length-limit#task#5 — GetSchedule: status expected 404, got 200; $.Message missing (expected 'Schedule sim2real-probe-sched-v2-3cd1e4482f does not exist.' — fixed text 'Schedule ' + the requested name + ' does not exist.' — got None); x-amzn-errortype missing (ResourceNotFoundException expected). Cluster also covers scheduler-create-schedule-raw-events-metadata-key-length-bounds#task#9.
  scheduler-create-schedule-put-events-v2-source-length-limit#teardown#8 — DeleteSchedule: status expected 404, got 200.
  All three follow from the one accepted create: the refused create must leave nothing behind.

Cause 4
  scheduler-create-schedule-raw-events-metadata-key-length-bounds#task#8 — CreateSchedule: status expected 400, got 409.
    expected $.Message: "1 validation error detected: Value '{=empty-key}' at 'target.eventBridgePutRawEventsParameters.metadata' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [^/]+]" (submitted map: empty key, value 'empty-key')
    actual $.Message: 'Schedule sim2real-probe-schmeta-no-ea566924 already exists.'
    expected $headers.x-amzn-errortype: a shaped ValidationException; actual: 'ConflictException'.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus against the emulator, or reproduce each cause directly against the Scheduler endpoint:

Cause 1
1a. DELETE /schedules/<existing name>?clientToken= (empty ClientToken) — the emulator answers 400 with the length clause before the pattern clause; it must answer 400 ValidationException with the pattern clause FIRST: "2 validation errors detected: Value '' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+; Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1". (fixture delete-schedule-client-token-length-bounds, step task#6)
1b. PUT /schedules/<name> with Target.EventBridgeParameters.Source = "" (and a valid DetailType, ScheduleExpression, FlexibleTimeWindow, Target.Arn/RoleArn) — same inversion on 'target.eventBridgeParameters.source'; the pattern clause must precede the length clause. (fixture update-schedule-eventbridge-source-length-bounds, step task#8)

Cause 2. POST /schedules/<name> with Target.EventBridgePutRawEventsParameters.Metadata = {"tenant": ""} — the emulator answers "... Value '' at 'target.eventBridgePutRawEventsParameters.metadata.tenant' failed to satisfy constraint: Member must have length greater than or equal to 1"; it must answer "1 validation error detected: Value '{tenant=}' at 'target.eventBridgePutRawEventsParameters.metadata' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length greater than or equal to 1]". (fixture scheduler-create-schedule-eventbus-v2-raw-metadata-value-min-length, step task#7)

Cause 3
3a. POST /schedules/<name> with a Target whose Arn does not support the v2 PutEvents block but whose body carries Target.EventBridgePutEventsV2Parameters {DetailType, Source} — the emulator answers 200 with a ScheduleArn; it must answer 400 ValidationException (x-amzn-errortype: ValidationException) 'Parameters EventBridgePutEventsV2Parameters not supported for the target.' and create nothing. (fixture scheduler-create-schedule-put-events-v2-source-length-limit, step task#4)
3b. GET /schedules/<that name> — returns 200 with the schedule; it must return 404 ResourceNotFoundException 'Schedule <name> does not exist.' (step task#5)
3c. DELETE /schedules/<that name> — returns 200; it must return 404 ResourceNotFoundException. (step teardown#8)

Cause 4. POST /schedules/<fresh name> with Target.EventBridgePutRawEventsParameters.Metadata = {"": "empty-key"} — the emulator answers 409 ConflictException 'Schedule <name> already exists.' (and, once Cause 3 is fixed so no schedule is leaked, 200); it must answer 400 ValidationException "1 validation error detected: Value '{=empty-key}' at 'target.eventBridgePutRawEventsParameters.metadata' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [^/]+]" and create nothing. Check the same for a key containing '/' and a 129-character key. (fixture scheduler-create-schedule-raw-events-metadata-key-length-bounds, step task#8)
