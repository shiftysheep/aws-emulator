Issue-Source: trace-sweep-divergence
Issue-Trace: add-instance-groups-job-flow-id-control-character
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: add-instance-groups-job-flow-id-control-character add-instance-groups-job-flow-id-past-max-length emr-add-instance-groups-bid-price-control-character emr-add-job-flow-steps-job-flow-id-character-range-edge emr-describe-step-cluster-id-length-edge emr-get-session-endpoint-id-length-edges emr-get-session-id-length-edge emr-list-notebook-executions-id-control-character emr-list-steps-cluster-id-length-edge emr-modify-instance-groups-cluster-id-length-edge emr-modify-instance-groups-group-id-control-character emr-on-cluster-app-ui-url-id-control-character emr-terminate-session-id-length-edge
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|AddInstanceGroups|4xx->4xx|$.message
Issue-Key: elasticmapreduce|AddJobFlowSteps|4xx->4xx|$.message
Issue-Key: elasticmapreduce|DescribeStep|4xx->4xx|$.message
Issue-Key: elasticmapreduce|GetSessionEndpoint|4xx->4xx|$.message
Issue-Key: elasticmapreduce|GetSession|4xx->4xx|$.message
Issue-Key: elasticmapreduce|ListNotebookExecutions|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|ListSteps|4xx->4xx|$.message
Issue-Key: elasticmapreduce|ModifyInstanceGroups|4xx->4xx|$.message
Issue-Key: elasticmapreduce|GetOnClusterAppUIPresignedURL|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|GetOnClusterAppUIPresignedURL|4xx->4xx|$.message
Issue-Key: elasticmapreduce|TerminateSession|4xx->4xx|$.message
Issue-Related: 20261209T115042Z-elasticmapreduce-emr-identifier-refusals-answer-a-generic-framework-validationexception.md
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 0f2ab5ef8f2dbdad7d1044c17c171e0754898b69

# EMR length and control-character identifier refusals emit the generic framework constraint sentence

> _Note: this issue was identified against the code base at commit `0f2ab5ef8f2dbdad7d1044c17c171e0754898b69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddInstanceGroups

## Description
This issue bundles 10 net-new root causes in the EMR crate (service token `elasticmapreduce`) that share ONE fault: when an identifier member violates its modelled @length or @pattern, the emulator answers with its generic request-validation layer's sentence -- `1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: <constraint prose>` -- where real EMR answers its own identifier refusal, the sentence `<memberName> '<value>' is not valid.` serialized under the lowercase `message` key. In every cause the HTTP status class is already right (400); what diverges is the message wording (and on three causes the exception type as well).

The FIXED text of the requirement is `<memberName> ` + `'` + the rejected value + `' is not valid.`; the VARIABLE parts are the member name (taken from the request's input member, lower-camel: `jobFlowId`, `clusterId`, `editorId`, `sessionId`) and the rejected value (the bytes the request actually sent). The concrete probe ids in the recordings (`j-4KQ...`, `j-QQQ...`, `e-KKK...`) are per-run inputs and are NOT part of the template. Two sub-defects travel with this sentence everywhere it appears: the emulator truncates the echoed value with a `... [N bytes]` marker AWS never emits, and on some paths it lower-cases the echoed value instead of reproducing the request's bytes verbatim.

Note: open issue 20261209T115042Z-elasticmapreduce-emr-identifier-refusals-answer-a-generic-framework-validationexception.md describes this same sentence fault on AddTags / DescribePersistentAppUI / ListInstances / ListNotebookExecutions(editorId-length) / PutAutoScalingPolicy. It carries NO replay key for any of the ten steps below, so it does not cover them. Note also that EMR does legitimately use the `1 validation error detected: ...` form on the security-configuration plane, so the fix is per-operation message rendering, not a global switch.

Cause 1 of 10: AddInstanceGroups refuses a control character in JobFlowId with the framework pattern sentence, and lower-cases the echoed id.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) AddInstanceGroups(JobFlowId required, target XmlStringMaxLen256, @length 0..256, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$). Message text is recorded behavior only: HTTP 400 whose `message` is `jobFlowId '<value>' is not valid.` with the value echoed exactly as sent.
Emulator: HTTP 400 with `message` = `1 validation error detected: Value '<value>' at 'jobFlowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*` -- and the echoed value comes back lower-cased relative to the request.
Why: a client matching on EMR's refusal sentence sees an unknown error text; worse, the echoed id no longer matches what it sent, so it cannot correlate the refusal with the request field it must fix.
Fix: AddInstanceGroups' input validation / validation-message renderer in the EMR crate -- render EMR's sentence and echo the request bytes without case folding.
Traces: add-instance-groups-job-flow-id-control-character#task#1 (cluster also covers task#2 and the add-instance-groups-job-flow-id-past-max-length and emr-add-instance-groups-bid-price-control-character fixtures).

Cause 2 of 10: AddJobFlowSteps refuses a control character in JobFlowId with the framework pattern sentence.
AWS: Smithy: AddJobFlowSteps(JobFlowId required, target XmlStringMaxLen256, @length 0..256, same @pattern) -> InternalServerError (500). Recorded behavior: HTTP 400, `message` = `jobFlowId '<value>' is not valid.`
Emulator: HTTP 400, `message` = `1 validation error detected: Value '<value>' at 'jobFlowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]`.
Why: same as cause 1 -- the refusal text is not the one AWS emits for this class.
Fix: AddJobFlowSteps' identifier validation in the EMR crate.
Traces: emr-add-job-flow-steps-job-flow-id-character-range-edge#task#1.

Cause 3 of 10: DescribeStep refuses an over-long ClusterId with the framework length sentence and a truncation marker.
AWS: Smithy: DescribeStep(ClusterId required target ClusterId @length 0..256, StepId required) -> InvalidRequestException (400), InternalServerException (500). Recorded behavior: HTTP 400, `message` = `clusterId '<value>' is not valid.`
Emulator: HTTP 400, `message` = `1 validation error detected: Value '<value prefix>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256` -- generic wording plus a `... [N bytes]` marker that leaks an emulator-internal rendering onto the wire.
Why: message-matching clients and operators get a different sentence for the same refusal class, and the value in the payload is not the value sent.
Fix: DescribeStep's identifier validation / message renderer in the EMR crate.
Traces: emr-describe-step-cluster-id-length-edge#task#1.

Cause 4 of 10: GetSessionEndpoint refuses an over-long cluster id by naming `clusterId`, where AWS names the composite `sessionId`.
AWS: Smithy: GetSessionEndpoint(ClusterId required @length 0..256, SessionId required @length 0..256) -> InvalidRequestException (400). Recorded behavior: HTTP 400, `message` = `sessionId '<clusterId>/session/<sessionId>' is not valid.` -- EMR reports this pair as one composite session identifier, fixed text `sessionId '` + clusterId + `/session/` + sessionId + `' is not valid.`
Emulator: HTTP 400, `message` = `1 validation error detected: Value '<clusterId prefix>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256` -- it refuses only the ClusterId member and never forms the composite identifier.
Why: a client is told a different member is at fault than the one AWS reports, and loses the composite session identifier it would log or surface.
Fix: GetSessionEndpoint's input validation in the EMR crate -- compose the session identifier and render EMR's sentence.
Traces: emr-get-session-endpoint-id-length-edges#task#1 (cluster also covers task#3).

Cause 5 of 10: GetSession refuses an over-long cluster id with the framework length sentence instead of the composite sessionId refusal.
AWS: Smithy: GetSession(ClusterId required @length 0..256, SessionId required @length 0..256) -> InvalidRequestException (400). Recorded: `message` = `sessionId '<clusterId>/session/<sessionId>' is not valid.`
Emulator: `message` = `1 validation error detected: Value '<clusterId prefix>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256`.
Fix: GetSession's input validation in the EMR crate.
Traces: emr-get-session-id-length-edge#task#2.

Cause 6 of 10: ListNotebookExecutions refuses a control character in EditorId with the wrong exception type AND the framework pattern sentence.
AWS: Smithy: ListNotebookExecutions(EditorId target XmlStringMaxLen256 @length 0..256, @pattern ^[\u0020-\uD7FF...]*$) -> InvalidRequestException (400), InternalServerError (500). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `editorId '<value>' is not valid.`
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `1 validation error detected: Value '<value>' at 'editorId' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]`.
Why: clients dispatch on `__type`; the emulator's own type for this refusal is the opposite of the recorded one, so error handling written against EMR takes the wrong branch, and the sentence is unmatchable too.
Fix: ListNotebookExecutions' validation branch and the EMR error serializer.
Traces: emr-list-notebook-executions-id-control-character#task#2.

Cause 7 of 10: ListSteps refuses an over-long ClusterId with the framework length sentence.
AWS: Smithy: ListSteps(ClusterId required target ClusterId @length 0..256, StepStates, StepIds, Marker) -> InvalidRequestException (400). Recorded: `message` = `clusterId '<value>' is not valid.`
Emulator: `message` = `1 validation error detected: Value '<value prefix>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256`.
Fix: ListSteps' identifier validation in the EMR crate.
Traces: emr-list-steps-cluster-id-length-edge#task#1.

Cause 8 of 10: ModifyInstanceGroups refuses an over-long ClusterId with the framework length sentence.
AWS: Smithy: ModifyInstanceGroups(ClusterId target ClusterId @length 0..256, InstanceGroups) -> InternalServerError (500). Recorded: HTTP 400, `message` = `clusterId '<value>' is not valid.`
Emulator: `message` = `1 validation error detected: Value '<value prefix>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256`.
Fix: ModifyInstanceGroups' identifier validation in the EMR crate.
Traces: emr-modify-instance-groups-cluster-id-length-edge#task#1 (cluster also covers task#2 and emr-modify-instance-groups-group-id-control-character#task#1).

Cause 9 of 10: GetOnClusterAppUIPresignedURL refuses a control character in ClusterId with the wrong exception type AND the framework pattern sentence.
AWS: Smithy: GetOnClusterAppUIPresignedURL(ClusterId required target XmlStringMaxLen256 @length 0..256, @pattern ^[\u0020-\uD7FF...]*$) -> InvalidRequestException (400), InternalServerError (500). Recorded behavior: HTTP 400 with `__type` = `ValidationException`, `message` = `clusterId '<value>' is not valid.`
Emulator: HTTP 400 with `__type` = `InvalidRequestException`, `message` = `1 validation error detected: Value '<value>' at 'clusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]`.
Fix: GetOnClusterAppUIPresignedURL's validation branch and the EMR error serializer.
Traces: emr-on-cluster-app-ui-url-id-control-character#task#2.

Cause 10 of 10: TerminateSession refuses an over-long cluster id with the framework length sentence instead of the composite sessionId refusal.
AWS: Smithy: TerminateSession(ClusterId required @length 0..256, SessionId required @length 0..256) -> InvalidRequestException (400). Recorded: `message` = `sessionId '<clusterId>/session/<sessionId>' is not valid.`
Emulator: `message` = `1 validation error detected: Value '<clusterId prefix>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256`.
Fix: TerminateSession's input validation in the EMR crate.
Traces: emr-terminate-session-id-length-edge#task#2 (cluster also covers task#4).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: steps_total 856, steps_passed 772, steps_mismatched 82, score_pct 90.2, emulator_up true, bootstrap_signal false, divergence_count 54). All 10 clusters below are net-new: empty `stub_path`, empty `owned_by`.

1. add-instance-groups-job-flow-id-control-character#task#1 AddInstanceGroups, 400->400: `$.message: value_mismatch (expected "jobFlowId 'j-4KQ\x1f7MZR2' is not valid.", got "1 validation error detected: Value 'j-4kq\x1f7mzr2' at 'jobFlowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*")`; divergence_key service=elasticmapreduce|AddInstanceGroups|status=400->400|keys=$.message; affected_count 5. Note the expected value is upper-case `j-4KQ...` and the actual is lower-case `j-4kq...` -- the case folding is the emulator's, the concrete id is a per-run probe input.
2. emr-add-job-flow-steps-job-flow-id-character-range-edge#task#1 AddJobFlowSteps, 400->400: `$.message: value_mismatch (expected "jobFlowId 'j-3NOFLOWHERE5Q\x07' is not valid.", got "1 validation error detected: Value 'j-3NOFLOWHERE5Q\x07' at 'jobFlowId' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]")`.
3. emr-describe-step-cluster-id-length-edge#task#1 DescribeStep, 400->400: `$.message: value_mismatch (expected "clusterId 'j-QQQ...Q' is not valid.", got "1 validation error detected: Value 'j-QQQ... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`.
4. emr-get-session-endpoint-id-length-edges#task#1 GetSessionEndpoint, 400->400: `$.message: value_mismatch (expected "sessionId 'j-QQQ...Q/session/s-4HT6MCV2LRQ9E' is not valid.", got "1 validation error detected: Value 'j-QQQ... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`; affected_count 2.
5. emr-get-session-id-length-edge#task#2 GetSession, 400->400: `$.message: value_mismatch (expected "sessionId 'j-CCC...X/session/is-7k2m9p4q1r8s3' is not valid.", got "1 validation error detected: Value 'j-CCC... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`.
6. emr-list-notebook-executions-id-control-character#task#2 ListNotebookExecutions, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "editorId 'e-KKKKKKKKKKKK\x01KKKKKKKKKKKK' is not valid.", got "1 validation error detected: Value 'e-KKKKKKKKKKKK\x01KKKKKKKKKKKK' at 'editorId' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]")`.
7. emr-list-steps-cluster-id-length-edge#task#1 ListSteps, 400->400: `$.message: value_mismatch (expected "clusterId 'j-QQQ...Q' is not valid.", got "1 validation error detected: Value 'j-QQQ... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`.
8. emr-modify-instance-groups-cluster-id-length-edge#task#1 ModifyInstanceGroups, 400->400: `$.message: value_mismatch (expected "clusterId 'j-7W7W...W' is not valid.", got "1 validation error detected: Value 'j-7W7W... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`; affected_count 3.
9. emr-on-cluster-app-ui-url-id-control-character#task#2 GetOnClusterAppUIPresignedURL, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "clusterId 'j-WWWWWW\x01WWWWWW' is not valid.", got "1 validation error detected: Value 'j-WWWWWW\x01WWWWWW' at 'clusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]")`.
10. emr-terminate-session-id-length-edge#task#2 TerminateSession, 400->400: `$.message: value_mismatch (expected "sessionId 'j-CCC...X/session/is-7k2m9p4q1r8s3' is not valid.", got "1 validation error detected: Value 'j-CCC... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`; affected_count 2.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). All ten must pass before this issue is closed:
1. add-instance-groups-job-flow-id-control-character#task#1 -- AddInstanceGroups whose JobFlowId contains a control character; assert 400 and `message` == `jobFlowId '<the id exactly as sent, same case>' is not valid.`
2. emr-add-job-flow-steps-job-flow-id-character-range-edge#task#1 -- AddJobFlowSteps with a control character in JobFlowId; assert `message` == `jobFlowId '<id>' is not valid.`
3. emr-describe-step-cluster-id-length-edge#task#1 -- DescribeStep with a 257-char ClusterId; assert `message` == `clusterId '<id>' is not valid.` with the full value and no `... [N bytes]` marker.
4. emr-get-session-endpoint-id-length-edges#task#1 -- GetSessionEndpoint with a 257-char ClusterId; assert `message` == `sessionId '<clusterId>/session/<sessionId>' is not valid.`
5. emr-get-session-id-length-edge#task#2 -- GetSession with a 257-char ClusterId; assert the same composite `sessionId '...' is not valid.` sentence.
6. emr-list-notebook-executions-id-control-character#task#2 -- ListNotebookExecutions with a control character in EditorId; assert `__type` `ValidationException` and `message` == `editorId '<id>' is not valid.`
7. emr-list-steps-cluster-id-length-edge#task#1 -- ListSteps with a 257-char ClusterId; assert `message` == `clusterId '<id>' is not valid.`
8. emr-modify-instance-groups-cluster-id-length-edge#task#1 -- ModifyInstanceGroups with a 257-char ClusterId; assert `message` == `clusterId '<id>' is not valid.`
9. emr-on-cluster-app-ui-url-id-control-character#task#2 -- GetOnClusterAppUIPresignedURL with a control character in ClusterId; assert `__type` `ValidationException` and `message` == `clusterId '<id>' is not valid.`
10. emr-terminate-session-id-length-edge#task#2 -- TerminateSession with a 257-char ClusterId; assert `message` == `sessionId '<clusterId>/session/<sessionId>' is not valid.`
In every case assert the `1 validation error detected: ...` sentence is NOT emitted on these operations.
