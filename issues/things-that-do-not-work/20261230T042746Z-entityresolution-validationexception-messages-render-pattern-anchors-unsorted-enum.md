Issue-Source: trace-sweep-divergence
Issue-Trace: entityresolution-id-mapping-job-id-pattern
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: entityresolution-id-mapping-job-id-pattern entityresolution-matching-workflow-profiles-object-type-arn-pattern entityresolution-matching-workflow-rule-count-bounds entityresolution-matching-workflow-rule-matching-key-pattern entityresolution-provider-service-name-pattern entityresolution-id-namespace-attribute-matching-model-enum entityresolution-list-id-mapping-jobs-next-token-length entityresolution-id-mapping-workflow-tag-key-length entityresolution-list-matching-jobs-fresh-workflow
Issue-Shape-Id: com.amazonaws.entityresolution#AWSVeniceService
Issue-Key: entityresolution|GetIdMappingJob|4xx->4xx|$.message
Issue-Key: entityresolution|CreateMatchingWorkflow|4xx->4xx|$.message
Issue-Key: entityresolution|GetProviderService|4xx->4xx|$.message
Issue-Key: entityresolution|CreateIdNamespace|4xx->4xx|$.message
Issue-Key: entityresolution|ListIdMappingJobs|4xx->4xx|$.message
Issue-Key: entityresolution|DeleteIdMappingWorkflow|2xx->2xx|$.message
Issue-Key: entityresolution|DeleteMatchingWorkflow|2xx->2xx|$.message
Issue-Finder-Service: com.amazonaws.entityresolution#AWSVeniceService
Issue-Trace-Services: com.amazonaws.entityresolution#AWSVeniceService
Issue-Commit: 39f33d547d8639a0a352d8b9b48acf5e135bbc51

# entityresolution ValidationException messages render pattern anchors, unsorted enum sets, truncated values and mis-cased delete text

> _Note: this issue was identified against the code base at commit `39f33d547d8639a0a352d8b9b48acf5e135bbc51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdMappingJob, GetProviderService, CreateMatchingWorkflow, CreateIdNamespace, ListIdMappingJobs, DeleteIdMappingWorkflow, DeleteMatchingWorkflow

## Description
Five distinct root causes in how the Entity Resolution emulator renders response message text. Status codes and error codes are right in all five; the message bodies are not. Each must be closed before this issue is submitted.

Cause 1 of 5: every @pattern validation message quotes the regex WITH its ^ and $ anchors.
AWS: Smithy (com-amazonaws-entityresolution-awsveniceservice): GetIdMappingJob.jobId targets JobId with pattern ^[a-f0-9]{32}$; GetProviderService.providerServiceName targets ProviderServiceArn with pattern ^arn:(aws|aws-us-gov|aws-cn):(entityresolution):([a-z]{2}-[a-z]{1,10}-[0-9])::providerservice/([a-zA-Z0-9_-]{1,255})/([a-zA-Z0-9_-]{1,255})$; CreateMatchingWorkflow's outputSourceConfig[].customerProfilesIntegrationConfig.objectTypeArn likewise carries an anchored pattern. All three model ValidationException (httpError 400). Recorded behavior supplies the wording: HTTP 400, code ValidationException, message "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value and the member path, both taken from the request, and the member's pattern with the leading ^ and trailing $ STRIPPED — AWS never renders the anchors.
Emulator: identical status and code, but the quoted pattern keeps the anchors, e.g. "...regular expression pattern: ^[a-f0-9]{32}$" where AWS emits "...regular expression pattern: [a-f0-9]{32}", and "...^arn:(aws|aws-us-gov|aws-cn):profile:...)$" where AWS emits the same expression unanchored.
Why: a client or test suite that asserts on, logs or parses the validation message sees text AWS never emits; the defect applies to EVERY pattern-constrained member rendered through this formatter, not just the three the corpus happens to exercise.
Fix: the shared constraint-validation message formatter that renders @pattern failures (strip a leading ^ and a trailing $ when quoting the pattern), reached from each operation's input validation.
Traces: entityresolution-id-mapping-job-id-pattern#task#1 (GetIdMappingJob.jobId); entityresolution-provider-service-name-pattern#task#1 (GetProviderService.providerServiceName); entityresolution-matching-workflow-profiles-object-type-arn-pattern#task#9 (CreateMatchingWorkflow outputSourceConfig.1.member.customerProfilesIntegrationConfig.objectTypeArn, clustered with entityresolution-matching-workflow-rule-count-bounds#task#7, #task#8 and entityresolution-matching-workflow-rule-matching-key-pattern#task#7). NOTE: the open behavioral issue "entityresolution: missing real-time/incremental validation refusals, GenerateMatchId never joins records by rule, off-pattern message quotes the anchored regex" describes the same formatter for GetMatchId.workflowName; it does not carry these wire replay keys, so this cause is filed here as well.

Cause 2 of 5: enum validation messages list the enum value set in model-declaration order instead of AWS's sorted order.
AWS: Smithy: AttributeMatchingModel is an enum whose values are declared ONE_TO_ONE, MANY_TO_MANY; CreateIdNamespace.idMappingWorkflowProperties[].ruleBasedProperties.attributeMatchingModel targets it, and ValidationException is modeled (httpError 400). Recorded behavior for the wording: HTTP 400 / ValidationException with "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [MANY_TO_MANY, ONE_TO_ONE]" — the bracketed set is rendered in ascending lexicographic order of the value names, not declaration order; fixed text is "...failed to satisfy constraint: Member must satisfy enum value set: [" and "]", the value and member path come from the request.
Emulator: same status, code and member path, but renders "[ONE_TO_ONE, MANY_TO_MANY]" — the order the enum is declared in the model.
Why: equality assertions on the message fail, and the divergence applies to every enum-constrained member in the service, so the emulator's messages are systematically unlike AWS's wherever an enum has more than one value.
Fix: the shared constraint-validation message formatter that renders enum failures — sort the value set before joining it.
Traces: entityresolution-id-namespace-attribute-matching-model-enum#task#6

Cause 3 of 5: length validation messages truncate the offending value instead of quoting it in full.
AWS: Smithy: ListIdMappingJobs.nextToken targets NextToken with @length min 1 max 1024, and ValidationException is modeled (httpError 400). Recorded behavior: AWS answers HTTP 400 / ValidationException with "1 validation error detected: Value '<the entire rejected value>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024" — the full value is echoed however long it is; fixed text is the surrounding sentence plus the limit taken from the member's @length max, and the value and member name come from the request.
Emulator: same status, code and constraint clause, but abbreviates the value after roughly 120 characters and appends an elision marker and a byte count, e.g. "Value 'AbCdEf0123456789xYz...AbCdEf012... [1025 bytes]' at 'nextToken' ...".
Why: the message no longer contains the value the caller sent, so a client that extracts the offending value from the message (or compares the message) gets a mangled string; the "... [N bytes]" fragment is emulator-invented text that appears in no AWS response.
Fix: the shared constraint-validation message formatter — do not truncate or annotate the rendered value for @length failures.
Traces: entityresolution-list-id-mapping-jobs-next-token-length#task#1

Cause 4 of 5: the delete-workflow success message is title-cased.
AWS: Smithy: DeleteIdMappingWorkflow and DeleteMatchingWorkflow both return HTTP 200 with a required output member `message` (String). Recorded behavior supplies the text: "IdMappingWorkflow deleted." and "MatchingWorkflow deleted." respectively — wholly fixed text with a lowercase "deleted." and no request- or state-derived values.
Emulator: returns HTTP 200 with "IdMappingWorkflow Deleted." / "MatchingWorkflow Deleted." — the verb is capitalized.
Why: the message is the operation's only output member, so a client that asserts on or displays the deletion confirmation reads text AWS does not emit.
Fix: the string literal in each delete operation's handler/serializer.
Traces: entityresolution-id-mapping-workflow-tag-key-length#task#13 (DeleteIdMappingWorkflow); entityresolution-list-matching-jobs-fresh-workflow#task#11 (DeleteMatchingWorkflow)

Cause 5 of 5: GetIdMappingJob reports the WORKFLOW as missing when it is the JOB that is unknown.
AWS: Smithy: GetIdMappingJob is GET /idmappingworkflows/{workflowName}/jobs/{jobId} and models ResourceNotFoundException (httpError 404). Recorded behavior only: for a well-formed jobId that names no job, AWS answers HTTP 404 / ResourceNotFoundException with "ID Mapping job ID: <jobId> not found" — fixed text "ID Mapping job ID: " and " not found", with the jobId taken verbatim from the request path.
Emulator: answers HTTP 404 but with "IdMappingWorkflow Not Found", i.e. it blames the workflow path label and never mentions the job id.
Why: the two conditions are distinct — a caller polling a job id cannot tell "this job does not exist" from "this workflow does not exist", so retry/cleanup logic that branches on the message takes the wrong branch, and the job id it needs for diagnostics is absent from the response.
Fix: GetIdMappingJob's handler — resolve the job lookup separately from the workflow lookup and raise ResourceNotFoundException naming the requested job id.
Traces: entityresolution-id-mapping-job-id-pattern#task#2

## Evidence
Cause 1 — GetIdMappingJob, status 400 both sides. Expected $.message "1 validation error detected: Value '0123456789ABCDEF0123456789ABCDEF' at 'jobId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{32}"; actual the same message ending "...pattern: ^[a-f0-9]{32}$". GetProviderService, status 400 both sides: expected "...at 'providerServiceName' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws|aws-us-gov|aws-cn):(entityresolution):([a-z]{2}-[a-z]{1,10}-[0-9])::providerservice/([a-zA-Z0-9_-]{1,255})/([a-zA-Z0-9_-]{1,255})"; actual the same with ^...$ around the expression. CreateMatchingWorkflow, status 400 both sides: expected "...at 'outputSourceConfig.1.member.customerProfilesIntegrationConfig.objectTypeArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws|aws-us-gov|aws-cn):profile:[a-z]{2}-[a-z]{1,10}-[0-9]:[0-9]{12}:(domains/[a-zA-Z_0-9-]{1,255}/object-types/[a-zA-Z_0-9-]{1,255})"; actual the same anchored (cluster of 4 steps).

Cause 2 — CreateIdNamespace, status 400 both sides. Expected $.message "...Value 'ONE_TO_MANY' at 'idMappingWorkflowProperties.1.member.ruleBasedProperties.attributeMatchingModel' failed to satisfy constraint: Member must satisfy enum value set: [MANY_TO_MANY, ONE_TO_ONE]"; actual the identical message ending "enum value set: [ONE_TO_ONE, MANY_TO_MANY]".

Cause 3 — ListIdMappingJobs, status 400 both sides. Expected $.message quotes the whole 1025-character nextToken; actual quotes the first ~120 characters followed by "... [1025 bytes]" before "' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024".

Cause 4 — DeleteIdMappingWorkflow, status 200 both sides: expected $.message 'IdMappingWorkflow deleted.', actual 'IdMappingWorkflow Deleted.'. DeleteMatchingWorkflow, status 200 both sides: expected 'MatchingWorkflow deleted.', actual 'MatchingWorkflow Deleted.'.

Cause 5 — GetIdMappingJob, status 404 both sides: expected $.message 'ID Mapping job ID: 0123456789abcdef0123456789abcdef not found' (the 32-hex job id is the value from the request path), actual 'IdMappingWorkflow Not Found'.

## Steps to Reproduce
All calls go to the emulator's entityresolution endpoint.

1 (anchors): GET /idmappingworkflows/<workflow>/jobs/0123456789ABCDEF0123456789ABCDEF (uppercase hex violates JobId's pattern) and read the ValidationException message — the quoted pattern carries ^ and $. Repeat with GET /providerservices/<provider>/<a non-ARN providerServiceName>, and with CreateMatchingWorkflow whose outputSourceConfig[0].customerProfilesIntegrationConfig.objectTypeArn is a domains/<d>/<o> ARN missing the /object-types/ segment.
2 (enum order): CreateIdNamespace with type SOURCE and idMappingWorkflowProperties[0].ruleBasedProperties.attributeMatchingModel = 'ONE_TO_MANY'. Compare the bracketed enum set with AWS's sorted '[MANY_TO_MANY, ONE_TO_ONE]'.
3 (truncation): GET /idmappingworkflows/<workflow>/jobs?nextToken=<1025 characters drawn from [a-zA-Z0-9]>. Compare the quoted value in the message with the token that was sent.
4 (delete message): CreateIdMappingWorkflow then DeleteIdMappingWorkflow on it; likewise CreateMatchingWorkflow then DeleteMatchingWorkflow. Read $.message.
5 (job not found): GET /idmappingworkflows/<workflow>/jobs/<any lowercase 32-hex id that names no job>. Observe 404 'IdMappingWorkflow Not Found' instead of 'ID Mapping job ID: <that id> not found'.
