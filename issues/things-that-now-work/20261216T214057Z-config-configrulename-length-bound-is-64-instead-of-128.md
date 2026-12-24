Issue-Source: trace-sweep-divergence
Issue-Trace: config-compliance-details-by-rule-name-and-type-count-edges
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-compliance-details-by-rule-name-and-type-count-edges evaluation-results-delete-rule-name-length-edge conformance-pack-compliance-rule-name-filter-bounds config-delete-remediation-exceptions-rule-name-blank remediation-exceptions-delete-name-and-key-count-edge config-put-remediation-exceptions-blank-rule-name config-put-remediation-exceptions-name-and-key-count-bounds config-start-remediation-execution-blank-rule-name config-start-remediation-execution-name-and-key-count-bounds config-start-remediation-execution-resource-key-bounds remediation-configuration-delete-rule-name-whitespace-pattern
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|GetComplianceDetailsByConfigRule|4xx->4xx|$.__type
Issue-Key: config|GetComplianceDetailsByConfigRule|4xx->4xx|$.message
Issue-Key: config|DeleteEvaluationResults|4xx->4xx|$.__type
Issue-Key: config|DeleteEvaluationResults|4xx->4xx|$.message
Issue-Key: config|DescribeConformancePackCompliance|4xx->4xx|$.__type
Issue-Key: config|DescribeConformancePackCompliance|4xx->4xx|$.message
Issue-Key: config|DeleteRemediationExceptions|4xx->4xx|$.message
Issue-Key: config|PutRemediationExceptions|4xx->4xx|$.message
Issue-Key: config|StartRemediationExecution|4xx->4xx|$.message
Issue-Key: config|DeleteRemediationConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# configRuleName length bound is 64 instead of 128 and blank names report the wrong pattern

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetComplianceDetailsByConfigRule

## Description
This issue bundles 10 net-new causes, all in AWS Config's string-constraint layer for rule-name inputs. Two general faults run through them: (a) the emulator enforces a maximum length of 64 on every configRuleName-shaped member, where the Config wire enforces 128, so a name that is longer than 64 but no longer than 128 is refused as a constraint violation instead of being accepted and resolved; and (b) when a configRuleName consists only of whitespace, the emulator reports the violated regular expression as [A-Za-z0-9_-]+, where AWS reports the non-blank rule .*\S.* . Both faults are in validation, not in the handlers.

Cause 1 of 10: GetComplianceDetailsByConfigRule with a configRuleName longer than 64 characters but within 128.
AWS: accepts the value (the length bound is not violated) and fails the lookup instead, returning HTTP 400 with __type NoSuchConfigRuleException and message "The ConfigRule '<configRuleName>' provided in the request is invalid. Please check the configRule name." The fixed text is "The ConfigRule '" plus "' provided in the request is invalid. Please check the configRule name."; the single variable part is the configRuleName copied from the request. Smithy: GetComplianceDetailsByConfigRule.ConfigRuleName targets StringWithCharLimit64 (@length 1..64) and the operation models NoSuchConfigRuleException (httpError 400) — the model's 64 bound is NOT what the service enforces, so this cause is grounded in recorded behavior, which shows a 65-character name admitted and resolved.
Emulator: HTTP 400 with __type ValidationException and message "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: a client that names a rule between 65 and 128 characters long is told its request is malformed rather than that the rule does not exist, so retry/create-on-missing logic keyed on NoSuchConfigRuleException never fires, and a rule that legitimately carries such a name can never be queried at all.
Fix: the input validation for GetComplianceDetailsByConfigRule — raise the configRuleName maximum to 128 and let the lookup produce NoSuchConfigRuleException.
Traces: fixture config-compliance-details-by-rule-name-and-type-count-edges, step task#2 (the same cluster also covers task#3).

Cause 2 of 10: GetComplianceDetailsByConfigRule with a configRuleName of exactly the 128-character bound plus overflow.
AWS: HTTP 400 ValidationException whose message names the real bound: "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must have length less than or equal to 128". Fixed text is everything but <configRuleName>, which is the request's value; the limit 128 is the member's modeled maximum, not a per-run value. Recorded behavior; Smithy models the member as StringWithCharLimit64.
Emulator: same status and error code but the message states "... less than or equal to 64".
Why: the message is the only place the API tells a client the real limit, so a client that trims its name to the reported 64 still cannot use names AWS accepts, and a client that validates locally against the reported bound diverges from the service.
Fix: the configRuleName constraint used by GetComplianceDetailsByConfigRule validation.
Traces: fixture config-compliance-details-by-rule-name-and-type-count-edges, step task#4.

Cause 3 of 10: DeleteEvaluationResults with a configRuleName longer than 64 and within 128.
AWS: accepts it and returns HTTP 400 __type NoSuchConfigRuleException, message "The ConfigRule '<configRuleName>' provided in the request is invalid. Please check the configRule name." (fixed text as in Cause 1; variable part is the request's rule name). Smithy: DeleteEvaluationResults.ConfigRuleName targets StringWithCharLimit64 and the operation models NoSuchConfigRuleException (httpError 400); the 128 bound is recorded behavior.
Emulator: HTTP 400 ValidationException "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: same as Cause 1 — the wrong error class, so a caller cannot distinguish a malformed request from an absent rule.
Fix: DeleteEvaluationResults input validation.
Traces: fixture evaluation-results-delete-rule-name-length-edge, step task#2 (cluster also covers task#3).

Cause 4 of 10: DeleteEvaluationResults with a configRuleName past 128 characters.
AWS: HTTP 400 ValidationException "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: identical except the stated bound is 64.
Why: as Cause 2, the advertised limit is wrong.
Fix: DeleteEvaluationResults input validation.
Traces: fixture evaluation-results-delete-rule-name-length-edge, step task#4.

Cause 5 of 10: DescribeConformancePackCompliance with a Filters.ConfigRuleNames member longer than 64 characters, against a conformance pack that does not exist.
AWS: resolves the conformance pack BEFORE validating the filter members, returning HTTP 400 __type NoSuchConformancePackException with message "No such conformance pack exists. Conformance Pack(s): <conformancePackName>" — fixed text "No such conformance pack exists. Conformance Pack(s): " followed by the pack name from the request. Smithy: DescribeConformancePackCompliance models NoSuchConformancePackException (httpError 400); Filters.ConfigRuleNames is ConformancePackConfigRuleNames whose member targets StringWithCharLimit64, so the admitted 65-character member is recorded behavior rather than the model's bound.
Emulator: HTTP 400 ValidationException "1 validation error detected: Value '<ruleName>' at 'filters.configRuleNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: a client probing a pack name gets a constraint complaint about its filter instead of the authoritative answer that the pack is absent, so pack-existence handling never runs.
Fix: DescribeConformancePackCompliance — resolve the pack first, and use the wire's filter-member bound.
Traces: fixture conformance-pack-compliance-rule-name-filter-bounds, step task#1 (cluster also covers task#2).

Cause 6 of 10: DescribeConformancePackCompliance with a Filters.ConfigRuleNames member past the real bound.
AWS: HTTP 400 ValidationException reporting the violation against the LIST member as a whole: "1 validation error detected: Value '[<ruleName>]' at 'filters.configRuleNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z0-9-_]+, Member must not be null]". The fixed text is the path 'filters.configRuleNames' and the whole bracketed constraint list; the variable part is the rejected list rendered as '[' + the offending values joined by ', ' + ']'.
Emulator: HTTP 400 ValidationException naming an indexed member path and a single wrong bound: "1 validation error detected: Value '<ruleName>' at 'filters.configRuleNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: both the reported path and the reported constraint set differ, so a client cannot learn which filter member it must change or what the actual rule is.
Fix: DescribeConformancePackCompliance filter validation and its ValidationException message builder.
Traces: fixture conformance-pack-compliance-rule-name-filter-bounds, step task#3 (cluster also covers task#4).

Cause 7 of 10: DeleteRemediationExceptions with a blank (whitespace-only) ConfigRuleName.
AWS: HTTP 400 ValidationException "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: .*\\S.*". Fixed text is everything but the echoed value; the regex .*\\S.* is how the service renders the member's non-blank requirement. Smithy: DeleteRemediationExceptions.ConfigRuleName targets ConfigRuleName (@length 1..128, @pattern "\\S") — the recorded message is that pattern rendered in AWS's anchored-equivalent form.
Emulator: same status and error code, but the message reports "Member must satisfy regular expression pattern: [A-Za-z0-9_-]+".
Why: the emulator advertises a character-set rule for a blank-value violation, so a client correcting its input against the reported regex is told the wrong rule, and tests asserting the refusal message fail.
Fix: the configRuleName pattern constraint used by DeleteRemediationExceptions validation.
Traces: fixture config-delete-remediation-exceptions-rule-name-blank, step task#1 (cluster also covers remediation-exceptions-delete-name-and-key-count-edge#task#3).

Cause 8 of 10: PutRemediationExceptions with a blank ConfigRuleName.
AWS: HTTP 400 ValidationException "... at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: .*\\S.*" (same template as Cause 7). Smithy: PutRemediationExceptions.ConfigRuleName targets ConfigRuleName (@pattern "\\S").
Emulator: reports pattern [A-Za-z0-9_-]+.
Why: as Cause 7.
Fix: PutRemediationExceptions input validation.
Traces: fixture config-put-remediation-exceptions-blank-rule-name, step task#1 (cluster also covers config-put-remediation-exceptions-name-and-key-count-bounds#task#3).

Cause 9 of 10: StartRemediationExecution with a blank ConfigRuleName.
AWS: HTTP 400 ValidationException with the .*\\S.* pattern message. Smithy: StartRemediationExecution.ConfigRuleName targets ConfigRuleName (@length 1..128, @pattern "\\S").
Emulator: reports pattern [A-Za-z0-9_-]+.
Why: as Cause 7.
Fix: StartRemediationExecution input validation.
Traces: fixture config-start-remediation-execution-blank-rule-name, step task#1 (cluster also covers config-start-remediation-execution-name-and-key-count-bounds#task#3 and config-start-remediation-execution-resource-key-bounds#task#7 and #task#13).

Cause 10 of 10: DeleteRemediationConfiguration with a blank ConfigRuleName.
AWS: HTTP 400 ValidationException with the .*\\S.* pattern message. Smithy: DeleteRemediationConfiguration.ConfigRuleName targets ConfigRuleName (@pattern "\\S").
Emulator: reports pattern [A-Za-z0-9_-]+.
Why: as Cause 7.
Fix: DeleteRemediationConfiguration input validation.
Traces: fixture remediation-configuration-delete-rule-name-whitespace-pattern, step task#1 (cluster also covers task#2).

## Evidence
Replay of trace set simparity-wire-aws-v1 (171 fixtures, 774 steps, score 91.7%).

Cause 1 — config-compliance-details-by-rule-name-and-type-count-edges#task#2, GetComplianceDetailsByConfigRule, expected 400 / actual 400:
  $.__type: expected 'NoSuchConfigRuleException', got 'ValidationException'
  $.message: expected "The ConfigRule '<name-65>' provided in the request is invalid. Please check the configRule name.", got "1 validation error detected: Value '<name-65>' at 'configRuleName' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 2 — same fixture #task#4: $.message expected "... failed to satisfy constraint: Member must have length less than or equal to 128", got "... less than or equal to 64".

Cause 3 — evaluation-results-delete-rule-name-length-edge#task#2, DeleteEvaluationResults: $.__type expected 'NoSuchConfigRuleException', got 'ValidationException'; $.message expected "The ConfigRule '<name-65>' provided in the request is invalid. Please check the configRule name.", got the 64-bound ValidationException text.

Cause 4 — evaluation-results-delete-rule-name-length-edge#task#4: expected bound 128 in the message, got 64.

Cause 5 — conformance-pack-compliance-rule-name-filter-bounds#task#1, DescribeConformancePackCompliance: $.__type expected 'NoSuchConformancePackException', got 'ValidationException'; $.message expected 'No such conformance pack exists. Conformance Pack(s): <packName>', got "1 validation error detected: Value '<ruleName-65>' at 'filters.configRuleNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 64".

Cause 6 — conformance-pack-compliance-rule-name-filter-bounds#task#3: $.message expected "1 validation error detected: Value '[<ruleName>]' at 'filters.configRuleNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z0-9-_]+, Member must not be null]", got the indexed 'filters.configRuleNames.1.member' / 64-bound form.

Causes 7-10 — DeleteRemediationExceptions / PutRemediationExceptions / StartRemediationExecution / DeleteRemediationConfiguration, blank ' ' configRuleName, expected 400 / actual 400:
  $.message: expected "1 validation error detected: Value ' ' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: .*\\S.*", got "... Member must satisfy regular expression pattern: [A-Za-z0-9_-]+"

Model evidence (services/service-com-amazonaws-configservice-starlingdoveservice): ConfigRuleName = string @length 1..128 @pattern "\\S"; ConformancePackConfigRuleNames member targets StringWithCharLimit64; GetComplianceDetailsByConfigRule and DeleteEvaluationResults both model NoSuchConfigRuleException with httpError 400; DescribeConformancePackCompliance models NoSuchConformancePackException with httpError 400.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1/2: config-compliance-details-by-rule-name-and-type-count-edges, steps task#2 and task#4 — call GetComplianceDetailsByConfigRule with a ConfigRuleName of 65 characters, then of more than 128 characters.
4. Cause 3/4: evaluation-results-delete-rule-name-length-edge, steps task#2 and task#4 — same two lengths against DeleteEvaluationResults.
5. Cause 5/6: conformance-pack-compliance-rule-name-filter-bounds, steps task#1 and task#3 — DescribeConformancePackCompliance for an absent conformance pack with a Filters.ConfigRuleNames member of 65 characters, then of 129 characters.
6. Causes 7-10: config-delete-remediation-exceptions-rule-name-blank#task#1, config-put-remediation-exceptions-blank-rule-name#task#1, config-start-remediation-execution-blank-rule-name#task#1, remediation-configuration-delete-rule-name-whitespace-pattern#task#1 — send a whitespace-only ConfigRuleName and compare the regular expression quoted in the ValidationException message.
