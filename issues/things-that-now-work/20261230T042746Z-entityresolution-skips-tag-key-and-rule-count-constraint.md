Issue-Source: trace-sweep-divergence
Issue-Trace: entityresolution-id-mapping-workflow-tag-key-length
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: entityresolution-id-mapping-workflow-tag-key-length entityresolution-matching-workflow-rule-count-bounds entityresolution-matching-workflow-profiles-object-type-arn-pattern entityresolution-matching-workflow-rule-matching-key-pattern entityresolution-list-id-mapping-jobs-next-token-length
Issue-Shape-Id: com.amazonaws.entityresolution#AWSVeniceService
Issue-Key: entityresolution|CreateIdMappingWorkflow|4xx->2xx|$.message
Issue-Key: entityresolution|CreateIdMappingWorkflow|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: entityresolution|CreateIdMappingWorkflow|4xx->2xx|status
Issue-Key: entityresolution|GetIdMappingWorkflow|4xx->2xx|$.message
Issue-Key: entityresolution|GetIdMappingWorkflow|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: entityresolution|GetIdMappingWorkflow|4xx->2xx|status
Issue-Key: entityresolution|CreateIdMappingWorkflow|2xx->4xx|$.idMappingTechniques
Issue-Key: entityresolution|CreateIdMappingWorkflow|2xx->4xx|$.inputSourceConfig
Issue-Key: entityresolution|CreateIdMappingWorkflow|2xx->4xx|$.roleArn
Issue-Key: entityresolution|CreateIdMappingWorkflow|2xx->4xx|$.workflowArn
Issue-Key: entityresolution|CreateIdMappingWorkflow|2xx->4xx|$.workflowName
Issue-Key: entityresolution|CreateIdMappingWorkflow|2xx->4xx|status
Issue-Key: entityresolution|CreateMatchingWorkflow|4xx->2xx|$.message
Issue-Key: entityresolution|CreateMatchingWorkflow|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: entityresolution|CreateMatchingWorkflow|4xx->2xx|status
Issue-Key: entityresolution|GetMatchingWorkflow|4xx->2xx|$.message
Issue-Key: entityresolution|GetMatchingWorkflow|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: entityresolution|GetMatchingWorkflow|4xx->2xx|status
Issue-Key: entityresolution|CreateMatchingWorkflow|2xx->2xx|$.outputSourceConfig[*].applyNormalization
Issue-Key: entityresolution|GetMatchingWorkflow|2xx->2xx|$.outputSourceConfig[*].applyNormalization
Issue-Key: entityresolution|ListIdMappingJobs|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: entityresolution|ListIdMappingJobs|4xx->4xx|status
Issue-Related: 20261230T042746Z-entityresolution-validationexception-messages-render-pattern-anchors-unsorted-enum.md
Issue-Finder-Service: com.amazonaws.entityresolution#AWSVeniceService
Issue-Trace-Services: com.amazonaws.entityresolution#AWSVeniceService
Issue-Commit: 39f33d547d8639a0a352d8b9b48acf5e135bbc51

# entityresolution skips tag-key and rule-count constraint checks and drops applyNormalization from outputSourceConfig

> _Note: this issue was identified against the code base at commit `39f33d547d8639a0a352d8b9b48acf5e135bbc51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIdMappingWorkflow, GetIdMappingWorkflow, CreateMatchingWorkflow, GetMatchingWorkflow, ListIdMappingJobs

## Description
Four distinct root causes where the Entity Resolution emulator accepts a request AWS refuses, or loses a configured field. Each must be closed before this issue is submitted.

Cause 1 of 4: CreateIdMappingWorkflow does not enforce the TagKey length bound, so an over-long tag key creates a workflow AWS would never create.
AWS: Smithy (com-amazonaws-entityresolution-awsveniceservice): CreateIdMappingWorkflow.tags targets TagMap (@length 0..200) whose key targets TagKey with @length min 1 max 128; ValidationException is modeled (httpError 400). Recorded behavior supplies the wording: AWS answers HTTP 400 / ValidationException with "1 validation error detected: Value '<the tag map rendered as {key=value}>' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" — fixed text is everything but the rendered map, which is taken from the request, and the two bounds, which are TagKey's own @length — and NOTHING is created: a following GetIdMappingWorkflow on that name is 404 ResourceNotFoundException "IdMappingWorkflow Not Found", and a later CreateIdMappingWorkflow reusing the name then succeeds with HTTP 200.
Emulator: returns HTTP 200, with no `message` and no x-amzn-errortype header, and writes the workflow to state. The illegal workflow then shadows the name: GetIdMappingWorkflow answers 200 instead of 404, and the subsequent legitimate CreateIdMappingWorkflow with the same workflowName is refused 400 (name already in use) instead of returning the created workflow (workflowName, workflowArn, roleArn, inputSourceConfig, idMappingTechniques).
Why: the caller gets a resource with a tag key AWS rejects, and every later call on that name diverges — the not-found probe succeeds and the real create fails with a conflict, so a client's create/verify flow breaks two steps after the unvalidated one.
Fix: CreateIdMappingWorkflow's input validation (the TagMap key-length check) in the operation's handler, before the workflow is written to state.
Traces: entityresolution-id-mapping-workflow-tag-key-length#task#9 (the unvalidated create); #task#10 (GetIdMappingWorkflow 200 where 404 was expected) and #task#11 (CreateIdMappingWorkflow 400 where 200 was expected) are the same cause observed downstream.

Cause 2 of 4: CreateMatchingWorkflow does not enforce the 15-rule ceiling that applies when matchPurpose is IDENTIFIER_GENERATION.
AWS: Smithy: RuleBasedProperties.rules targets RuleList with @length min 1 max 25 and matchPurpose targets MatchPurpose (IDENTIFIER_GENERATION | INDEXING); ValidationException is modeled (httpError 400). The model's 25 is the general ceiling and says nothing about the narrower one; recorded behavior only: with matchPurpose IDENTIFIER_GENERATION, AWS refuses more than 15 rules with HTTP 400 / ValidationException and the fixed message "Length of Rules cannot be more than 15 if matchPurpose is IDENTIFIER_GENERATION" (no values from the request), and creates nothing — a following GetMatchingWorkflow on that name is 404 ResourceNotFoundException "MatchingWorkflow Not Found".
Emulator: returns HTTP 200 with no `message` and no x-amzn-errortype, and the workflow exists afterwards, so GetMatchingWorkflow answers 200 instead of 404.
Why: a client that relies on AWS capping identifier-generation workflows at 15 rules gets a workflow AWS would never create, and its error path never runs; the resource then has to be cleaned up.
Fix: CreateMatchingWorkflow's request validation in the operation's handler — apply the 15-rule bound to resolutionTechniques.ruleBasedProperties.rules when matchPurpose is IDENTIFIER_GENERATION, before writing state.
Traces: entityresolution-matching-workflow-rule-count-bounds#task#9 (the unvalidated create); #task#10 (GetMatchingWorkflow 200 where 404 was expected) is the same cause observed downstream.

Cause 3 of 4: outputSourceConfig[].applyNormalization is dropped from matching-workflow responses.
AWS: Smithy: OutputSource.applyNormalization is a Boolean member of OutputSource (documented as normalizing schema-defined attributes in the output), and OutputSourceConfig is a required member of both CreateMatchingWorkflow's output and GetMatchingWorkflow's output. Recorded behavior: when the request sets applyNormalization, both CreateMatchingWorkflow and GetMatchingWorkflow echo it back inside each outputSourceConfig entry.
Emulator: returns HTTP 200 with the rest of outputSourceConfig intact but applyNormalization absent from the entry — not false, simply missing — in both the create response and the subsequent get.
Why: the field is a configuration flag the caller set; a client that reads it back to confirm its configuration, or that round-trips Get → Update, sees it unset and either reports drift or silently turns normalization off on the next update.
Fix: the OutputSource serializer/state for matching workflows — persist applyNormalization on create and emit it in both CreateMatchingWorkflow's and GetMatchingWorkflow's output.
Traces: entityresolution-matching-workflow-profiles-object-type-arn-pattern#task#11 (CreateMatchingWorkflow, clustered with entityresolution-matching-workflow-rule-count-bounds#task#11 and entityresolution-matching-workflow-rule-matching-key-pattern#task#9); entityresolution-matching-workflow-profiles-object-type-arn-pattern#task#12 (GetMatchingWorkflow, clustered with entityresolution-matching-workflow-rule-count-bounds#task#12 and entityresolution-matching-workflow-rule-matching-key-pattern#task#10).

Cause 4 of 4: ListIdMappingJobs rejects a well-formed nextToken it did not mint instead of resolving the workflow first.
AWS: Smithy: ListIdMappingJobs is GET /idmappingworkflows/{workflowName}/jobs with nextToken (@length 1..1024, pattern ^[a-zA-Z_0-9-=+/]*$) as an httpQuery parameter, and models both ResourceNotFoundException (httpError 404) and ValidationException (httpError 400). Recorded behavior only: for a nextToken that satisfies those constraints, AWS does not treat the token's provenance as a validation error — it resolves the workflow named in the path and answers HTTP 404 / ResourceNotFoundException with the fixed message "Workflow not found." when that workflow does not exist.
Emulator: answers HTTP 400 with x-amzn-errortype ValidationException and the message "Invalid nextToken" — a message with no AWS counterpart — because it validates the opaque token against the ones it issued before (and instead of) looking the workflow up.
Why: the caller gets the wrong status (400 instead of 404), the wrong error class (ValidationException instead of ResourceNotFoundException) and a message AWS never emits, so resume-after-restart and cross-process pagination flows that legitimately carry a token fail as client validation errors rather than as the missing resource they are.
Fix: ListIdMappingJobs' handler — resolve the path's workflow (raising ResourceNotFoundException "Workflow not found.") before interpreting nextToken, and treat a constraint-satisfying token as opaque rather than rejecting one it has no record of.
Traces: entityresolution-list-id-mapping-jobs-next-token-length#task#2

## Evidence
Cause 1 — CreateIdMappingWorkflow: expected status 400 with $.message "1 validation error detected: Value '{tagkeytagkey...tax=bound}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" and an x-amzn-errortype header; actual status 200, no $.message, no x-amzn-errortype. Downstream: GetIdMappingWorkflow expected 404 / 'IdMappingWorkflow Not Found', actual 200; CreateIdMappingWorkflow on the same name expected 200 with workflowName/workflowArn/roleArn/inputSourceConfig/idMappingTechniques, actual 400 with none of those members.

Cause 2 — CreateMatchingWorkflow: expected status 400 with $.message 'Length of Rules cannot be more than 15 if matchPurpose is IDENTIFIER_GENERATION' and an x-amzn-errortype header; actual status 200, no $.message, no x-amzn-errortype. Downstream GetMatchingWorkflow: expected 404 / 'MatchingWorkflow Not Found', actual 200.

Cause 3 — CreateMatchingWorkflow and GetMatchingWorkflow, status 200 both sides: expected $.outputSourceConfig[0].applyNormalization = true, actual the member is absent from the response (got None). Three fixtures per operation show the identical omission.

Cause 4 — ListIdMappingJobs: expected status 404 with $.message 'Workflow not found.'; actual status 400 with $.message 'Invalid nextToken' and x-amzn-errortype 'ValidationException'.

## Steps to Reproduce
All calls go to the emulator's entityresolution endpoint.

1 (tag key length): CreateIdMappingWorkflow(workflowName=W, inputSourceConfig=[...], idMappingTechniques={...}, tags={'<a 129+ character key>': 'bound'}). Observe HTTP 200 and a created workflow where AWS answers 400 ValidationException. Then GetIdMappingWorkflow(W) — 200 instead of 404 — and CreateIdMappingWorkflow(W) with valid tags — 400 instead of 200.
2 (rule count): CreateMatchingWorkflow with resolutionTechniques.resolutionType=RULE_MATCHING, ruleBasedProperties.matchPurpose=IDENTIFIER_GENERATION and 16 rules. Observe HTTP 200; AWS answers 400 ValidationException 'Length of Rules cannot be more than 15 if matchPurpose is IDENTIFIER_GENERATION' and GetMatchingWorkflow on the name is then 404.
3 (applyNormalization): CreateMatchingWorkflow with outputSourceConfig=[{outputS3Path: 's3://<bucket>/<prefix>', output: [...], applyNormalization: true}]. Inspect outputSourceConfig[0] in the create response and in a following GetMatchingWorkflow — applyNormalization is absent from both.
4 (nextToken vs workflow): GET /idmappingworkflows/<a workflow name that does not exist>/jobs?nextToken=<1024 characters from [a-zA-Z0-9] — within NextToken's length and pattern, but not a token this emulator issued>. Observe 400 ValidationException 'Invalid nextToken' instead of 404 ResourceNotFoundException 'Workflow not found.'.
