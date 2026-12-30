Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: entityresolution.create-matching-workflow-real-time-with-incremental-rejected entityresolution.generate-match-id-advanced-workflow-without-real-time-rejected entityresolution.get-match-id-off-pattern-workflow-name-rejected entityresolution.get-match-id-on-real-time-workflow-rejected entityresolution.put-policy-malformed-document-rejected
Issue-Shape-Id: com.amazonaws.entityresolution#AWSVeniceService
Issue-Key: entityresolution.create-matching-workflow-real-time-with-incremental-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {answer!r}")
Issue-Key: entityresolution.generate-match-id-advanced-workflow-without-real-time-rejected|run#14|AssertionError|assert (group["matchId"], group["matchRule"]) == (match_id, "sameEmail"), (
Issue-Key: entityresolution.get-match-id-off-pattern-workflow-name-rejected|run#11|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: entityresolution.get-match-id-on-real-time-workflow-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {answer!r}")
Issue-Key: entityresolution.put-policy-malformed-document-rejected|run#14|AssertionError|assert put["policy"] == stored, f"PutPolicy returned policy {put['policy']!r}, expected {stored!r}"
Issue-Finder-Service: com.amazonaws.entityresolution#AWSVeniceService
Issue-Trace-Services: com.amazonaws.entityresolution#AWSVeniceService
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# entityresolution: missing real-time/incremental validation refusals, GenerateMatchId never joins records by rule, off-pattern message quotes the anchored regex, PutPolicy does not canonicalize the policy document

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMatchingWorkflow, GenerateMatchId, GetMatchId, PutPolicy

## Description
Five distinct root causes in the Entity Resolution emulator, all grounded in failing behavioral checks. Each must be closed before this issue is submitted.

Cause 1 of 5: CreateMatchingWorkflow accepts enableRealTimeMatching together with incrementalRunConfig.
AWS: Smithy (com-amazonaws-entityresolution-awsveniceservice): CreateMatchingWorkflow input carries both resolutionTechniques (ResolutionTechniques, which holds enableRealTimeMatching) and incrementalRunConfig, and models ValidationException (httpError 400). The model does not state the mutual exclusion; recorded behavior only: AWS refuses the combination with HTTP 400, code ValidationException and the message "The enableRealTimeMatching parameter can't be used with incrementalRunConfig. Specify either enableRealTimeMatching or incrementalRunConfig, but not both." — this message is entirely fixed text with no values taken from the request — and creates nothing (a subsequent GetMatchingWorkflow on that name is ResourceNotFoundException "MatchingWorkflow Not Found").
Emulator: returns HTTP 200 and a fully created workflow echoing both resolutionTechniques.enableRealTimeMatching=true and incrementalRunConfig.incrementalRunType, so the illegal workflow exists in state.
Why: a client that relies on AWS rejecting the combination gets a workflow AWS would never create; code paths that branch on the refusal never run, and the resource must then be cleaned up.
Fix: CreateMatchingWorkflow's request validation in the operation's handler, before the workflow is written to state.
Traces: entityresolution.create-matching-workflow-real-time-with-incremental-rejected

Cause 2 of 5: GenerateMatchId mints a fresh match id for every record and leaves matchRule empty instead of joining records the workflow's rule matches.
AWS: Smithy: GenerateMatchId output has required matchGroups (MatchGroupsList) and failedRecords; each match group carries matchId and matchRule. Recorded behavior only: on a rule-based workflow, a first record mints a 32-hex-digit matchId; a second record whose matched attribute (here the email) equals the first record's joins the SAME match group — the response repeats that first matchId and sets matchRule to the name of the rule that matched (the ruleName from resolutionTechniques, e.g. the workflow's own rule name), not an empty string.
Emulator: the second record comes back as a separate group with a newly generated matchId and matchRule "": observed {'records': [...recordId 'rec-2'], 'matchId': '<new id>', 'matchRule': ''} where the first record's id was expected.
Why: GenerateMatchId's entire purpose is identity resolution; a client that stores the returned matchId as an entity key gets a distinct id per record, so records that AWS unifies stay unlinked, and matchRule never names the rule the client branches on.
Fix: the matching/state component behind GenerateMatchId — it must look the incoming record up against previously generated records using the workflow's configured rules and return the existing group's matchId plus the matching ruleName.
Traces: entityresolution.generate-match-id-advanced-workflow-without-real-time-rejected

Cause 3 of 5: the GetMatchId workflowName pattern-violation message quotes the anchored regex.
AWS: Smithy: GetMatchId.workflowName targets EntityName with pattern ^[a-zA-Z_0-9-]*$ and length 1..255; ValidationException is modeled (httpError 400). Recorded behavior only for the wording: AWS answers HTTP 400 / ValidationException with "1 validation error detected: Value '<value>' at 'workflowName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_0-9-]*". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; variable parts: the rejected value and the member name, both from the request; the quoted pattern is the member's pattern with the ^ and $ anchors stripped, as AWS always renders it.
Emulator: same code and status, but the message ends "...regular expression pattern: ^[a-zA-Z_0-9-]*$" — the anchors are included.
Why: clients and test suites that assert on, log or parse the validation message see text AWS never emits; the divergence applies to every pattern-constrained member rendered by this path, not just workflowName.
Fix: the shared constraint-validation message formatter that renders @pattern failures (strip the leading ^ and trailing $ when quoting the pattern), reached from GetMatchId's input validation.
Traces: entityresolution.get-match-id-off-pattern-workflow-name-rejected

Cause 4 of 5: GetMatchId on a workflow with enableRealTimeMatching returns an empty 200 instead of refusing.
AWS: Smithy: GetMatchId is POST /matchingworkflows/{workflowName}/matches with output members matchId and matchRule, and models ValidationException (httpError 400). Recorded behavior only: on a workflow created with enableRealTimeMatching=true AWS refuses the call with HTTP 400, code ValidationException and the fixed message "GetMatchId isn't supported for workflows where enableRealTimeMatching is set to true. Create a new workflow without enableRealTimeMatching." (no request- or state-derived values).
Emulator: returns HTTP 200 with an empty JSON body {} — no matchId, no matchRule, no error.
Why: a client gets a success carrying no match id rather than the documented refusal; it cannot distinguish "unsupported for this workflow" from "no match found", and defensive code reading response['matchId'] raises a KeyError instead of handling ValidationException.
Fix: GetMatchId's handler — check the named workflow's resolutionTechniques.enableRealTimeMatching in state and raise ValidationException before any lookup.
Traces: entityresolution.get-match-id-on-real-time-workflow-rejected

Cause 5 of 5: PutPolicy returns the submitted policy document verbatim instead of the canonicalized document.
AWS: Smithy: PutPolicy input policy targets PolicyDocument (length 1..40960) and the output returns arn, token and policy. Recorded behavior only: AWS normalizes the stored document before returning it — a Statement whose Action is a one-element array is stored and returned as that single string (Action: ["entityresolution:GetIdNamespace"] comes back as Action: "entityresolution:GetIdNamespace"), and GetPolicy returns the same canonicalized text.
Emulator: echoes the request body unchanged, keeping Action as a one-element JSON array.
Why: a client that compares the policy it reads back with the canonical form AWS produces, or that round-trips PutPolicy/GetPolicy and diffs the document, sees a mismatch; policy text is a contract surface here, not a per-run value.
Fix: PutPolicy's handler/state — canonicalize the policy document on write (collapse one-element Action/Resource/Principal arrays to the scalar) and return the stored form from both PutPolicy and GetPolicy.
Traces: entityresolution.put-policy-malformed-document-rejected

## Evidence
Cause 1 — expected: ClientError ValidationException "The enableRealTimeMatching parameter can't be used with incrementalRunConfig. Specify either enableRealTimeMatching or incrementalRunConfig, but not both."; actual: HTTPStatusCode 200 with the created workflow, e.g. {'workflowName': '<name>', 'workflowArn': 'arn:aws:entityresolution:<region>:<account>:matchingworkflow/<name>', 'resolutionTechniques': {'resolutionType': 'RULE_MATCHING', 'ruleConditionProperties': {...}, 'enableRealTimeMatching': True}, 'incrementalRunConfig': {'incrementalRunType': 'IMMEDIATE'}} (AssertionError: expected a refusal, the call succeeded).

Cause 2 — expected: second record's group == (first record's matchId, '<ruleName>'); actual: {'records': [{'inputSourceARN': 'arn:aws:glue:...:table/<db>/people', 'recordId': 'rec-2'}], 'matchId': '<freshly minted 32-hex id>', 'matchRule': ''} (AssertionError: a record sharing the email got ..., expected match id '<first id>' by sameEmail).

Cause 3 — expected: ('ValidationException', "1 validation error detected: Value '<bad name>' at 'workflowName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_0-9-]*"); actual: ('ValidationException', "1 validation error detected: Value '<bad name>' at 'workflowName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z_0-9-]*$").

Cause 4 — expected: ('ValidationException', "GetMatchId isn't supported for workflows where enableRealTimeMatching is set to true. Create a new workflow without enableRealTimeMatching."); actual: HTTPStatusCode 200, content-length 2, body {} (AssertionError: expected a refusal, the call succeeded).

Cause 5 — expected policy '{"Version":"2012-10-17","Statement":[{"Sid":"ReadNamespace","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"entityresolution:GetIdNamespace","Resource":"<idnamespace arn>"}]}'; actual policy identical except "Action":["entityresolution:GetIdNamespace"] (one-element array preserved).

## Steps to Reproduce
All against the emulator's entityresolution endpoint; each needs a Glue-table input source and a schema mapping as the checks build them.

1 (CreateMatchingWorkflow): call CreateMatchingWorkflow with resolutionTechniques={resolutionType: RULE_MATCHING, enableRealTimeMatching: true, ruleConditionProperties:{rules:[{ruleName, condition}]}} AND incrementalRunConfig={incrementalRunType: IMMEDIATE}. Observe HTTP 200 and a created workflow; AWS answers 400 ValidationException and GetMatchingWorkflow on the name is ResourceNotFoundException.

2 (GenerateMatchId): create a RULE_MATCHING workflow with enableRealTimeMatching=true and rule ruleName/condition Exact(email). GenerateMatchId one record (uniqueId rec-1, email pat@example.com) — note the returned matchId. GenerateMatchId a second record (uniqueId rec-2) with the SAME email. Observe a different matchId and matchRule ''.

3 (GetMatchId pattern message): create any matching workflow, then call GetMatchId with a workflowName containing a character outside [a-zA-Z_0-9-] (e.g. replace a '-' with '.' or '!'). Compare the ValidationException message's quoted pattern against AWS's unanchored form.

4 (GetMatchId on real-time): create a workflow with resolutionTechniques.enableRealTimeMatching=true, GenerateMatchId a record, then call GetMatchId(workflowName=<that workflow>, record={...}). Observe HTTP 200 with body {} instead of 400 ValidationException.

5 (PutPolicy): CreateIdNamespace, then PutPolicy(arn=<idNamespaceArn>, policy=<compact JSON whose single Statement has Action as a one-element array>). Compare the returned (and GetPolicy-returned) policy text with the canonical form in which that Action is the single string.
