Issue-Source: trace-sweep-divergence
Issue-Trace: config-delete-rule-name-whitespace-pattern
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-delete-rule-name-whitespace-pattern config-get-custom-rule-policy-rule-name-whitespace-pattern config-put-external-evaluation-rule-name-pattern-edges config-aggregate-compliance-rule-name-filter-length-bound
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DeleteConfigRule|4xx->4xx|$.message
Issue-Key: config|DeleteConfigRule|4xx->4xx|$.__type
Issue-Key: config|GetCustomRulePolicy|4xx->4xx|$.message
Issue-Key: config|GetCustomRulePolicy|4xx->4xx|$.__type
Issue-Key: config|PutExternalEvaluation|4xx->4xx|$.message
Issue-Key: config|PutExternalEvaluation|4xx->4xx|$.__type
Issue-Key: config|DescribeAggregateComplianceByConfigRules|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 8e293f4a705a23327a29a9e29fe3fc2be51246f7

# config: configRuleName character-set rule [A-Za-z0-9_-]+ is neither quoted nor enforced

> _Note: this issue was identified against the code base at commit `8e293f4a705a23327a29a9e29fe3fc2be51246f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConfigRule

## Description
This issue bundles 7 net-new causes that share ONE fault in AWS Config's string-constraint layer: for the configRuleName inputs of DeleteConfigRule, GetCustomRulePolicy, PutExternalEvaluation and the DescribeAggregateComplianceByConfigRules Filters.ConfigRuleName member, the Config wire enforces the CHARACTER-SET rule it renders as `[A-Za-z0-9_-]+`, while the emulator enforces (and quotes) only the non-blank rule it renders as `.*\S.*`. That single substitution produces two visible shapes: (a) for a whitespace-only / empty name the refusal is the right status and error code but quotes the wrong regular expression, and (b) for a name that is NON-blank yet contains characters outside [A-Za-z0-9_-] (a space, a dot) the emulator's check passes entirely, the value reaches the handler, and the caller gets a lookup failure (NoSuchConfigRuleException) where AWS returns ValidationException. Note the inverse fault already filed as the open issue 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md, whose causes 7-10 require `.*\S.*` for the REMEDIATION operations (DeleteRemediationExceptions, PutRemediationExceptions, StartRemediationExecution, DeleteRemediationConfiguration): the two renderings are per-operation on the real wire, so a single uniform pattern string cannot satisfy both groups, and these four operations must quote and enforce [A-Za-z0-9_-]+. None of the 7 causes below is covered by that issue or by 20261216T214057Z-config-validationexception-messages-render-collection-and-enum-violations-unlike.md.

Cause 1 of 7: DeleteConfigRule with a whitespace-only ConfigRuleName.
AWS: HTTP 400, error code ValidationException, message "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+". Fixed text: "1 validation error detected: Value '", "' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the rule `[A-Za-z0-9_-]+` itself. Variable: only the rejected value, echoed from the request, and the member path. Smithy: DeleteConfigRule.ConfigRuleName targets ConfigRuleName (@length 1..128, @pattern "\\S"); the model's `\S` is NOT the rule the wire renders for this operation, so the quoted character set is recorded behavior only.
Emulator: same status 400 and same error code ValidationException, but the message ends "... Member must satisfy regular expression pattern: .*\\S.*".
Why: the message is the only place the API states the rule the client must satisfy; a client correcting its input against `.*\S.*` will send names (with dots, spaces, slashes) that AWS still refuses, and any assertion on the refusal text diverges.
Fix: the configRuleName pattern constraint used by DeleteConfigRule input validation (and the ValidationException message builder that renders it).
Traces: fixture config-delete-rule-name-whitespace-pattern, step task#1.

Cause 2 of 7: DeleteConfigRule with a non-blank ConfigRuleName containing a character outside the set (a space inside the name).
AWS: HTTP 400, error code ValidationException, with the Cause 1 message template — the value is rejected by validation and never reaches rule resolution.
Emulator: HTTP 400 with error code NoSuchConfigRuleException and message "The ConfigRule '<configRuleName>' provided in the request is invalid. Please check the configRule name." — i.e. the value passed the non-blank check, was admitted, and failed the lookup.
Why: the error CLASS is wrong, so a client that branches on ValidationException (fix the request) versus NoSuchConfigRuleException (create the rule, or treat the delete as already done) takes the wrong branch, and a malformed name is reported as an absent resource.
Fix: DeleteConfigRule input validation — reject names outside [A-Za-z0-9_-]+ before the handler resolves the rule.
Traces: fixture config-delete-rule-name-whitespace-pattern, step task#2.

Cause 3 of 7: GetCustomRulePolicy with a whitespace-only ConfigRuleName.
AWS: HTTP 400 ValidationException with the Cause 1 message template, quoting [A-Za-z0-9_-]+. Smithy: GetCustomRulePolicy.ConfigRuleName targets ConfigRuleName (@length 1..128, @pattern "\\S"); the character-set rendering is recorded behavior.
Emulator: same status and code, message quotes `.*\\S.*`.
Why: as Cause 1.
Fix: GetCustomRulePolicy input validation / its ValidationException message builder.
Traces: fixture config-get-custom-rule-policy-rule-name-whitespace-pattern, step task#1.

Cause 4 of 7: GetCustomRulePolicy with a non-blank, dotted ConfigRuleName.
AWS: HTTP 400 ValidationException with the Cause 1 template (the dot is outside the character set).
Emulator: HTTP 400 NoSuchConfigRuleException, "The ConfigRule '<configRuleName>' provided in the request is invalid. Please check the configRule name.".
Why: as Cause 2 — a malformed name is reported as a missing rule, so the caller cannot tell a bad request from an absent policy.
Fix: GetCustomRulePolicy input validation.
Traces: fixture config-get-custom-rule-policy-rule-name-whitespace-pattern, step task#2.

Cause 5 of 7: PutExternalEvaluation with a whitespace-only ConfigRuleName.
AWS: HTTP 400 ValidationException with the Cause 1 message template, quoting [A-Za-z0-9_-]+. Smithy: PutExternalEvaluation.ConfigRuleName targets ConfigRuleName (@length 1..128, @pattern "\\S"), required; the operation models InvalidParameterValueException and NoSuchConfigRuleException.
Emulator: same status and code, message quotes `.*\\S.*`.
Why: as Cause 1.
Fix: PutExternalEvaluation input validation / its ValidationException message builder.
Traces: fixture config-put-external-evaluation-rule-name-pattern-edges, step task#1.

Cause 6 of 7: PutExternalEvaluation with a ConfigRuleName that is a valid name surrounded by spaces (non-blank, but padded).
AWS: HTTP 400 ValidationException with the Cause 1 template — leading/trailing spaces are outside the character set and are NOT trimmed.
Emulator: HTTP 400 NoSuchConfigRuleException, "The ConfigRule '<configRuleName>' provided in the request is invalid. Please check the configRule name.".
Why: as Cause 2, and worse here: a padded name is admitted into the evaluation path, so a client that accidentally pads a name is told the rule does not exist rather than that its name is malformed, hiding a trivially fixable request defect.
Fix: PutExternalEvaluation input validation.
Traces: fixture config-put-external-evaluation-rule-name-pattern-edges, step task#2.

Cause 7 of 7: DescribeAggregateComplianceByConfigRules with an EMPTY Filters.ConfigRuleName.
AWS: HTTP 400 ValidationException reporting BOTH violations for the one member, in order: "2 validation errors detected: Value '<value>' at 'filters.configRuleName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '<value>' at 'filters.configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+". Fixed text: the "2 validation errors detected: " prefix, both "Value '...' at 'filters.configRuleName' failed to satisfy constraint: " clauses, the "; " join, the bound 1 and the rule [A-Za-z0-9_-]+. Variable: the rejected value echoed from the request. Smithy: ConfigRuleComplianceFilters.ConfigRuleName targets ConfigRuleName (@length 1..128, @pattern "\\S"); DescribeAggregateComplianceByConfigRules models ValidationException (httpError 400).
Emulator: the same status, code, error count and length clause, but the second clause quotes "Member must satisfy regular expression pattern: .*\\S.*".
Why: as Cause 1 — the advertised rule for the filter member is wrong, so clients cannot validate filter names locally against what the service enforces.
Fix: the configRuleName pattern constraint applied to ConfigRuleComplianceFilters by DescribeAggregateComplianceByConfigRules validation.
Traces: fixture config-aggregate-compliance-rule-name-filter-length-bound, step task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 171 fixtures, 774 steps, 737 passed, 37 mismatched, score 95.2%, emulator_up=true (/__admin/health answered 200). 20 divergence clusters; 13 are owned by existing open issues and are not re-filed here. The 7 clusters below carry no owner and no stub.

Cause 1 — config-delete-rule-name-whitespace-pattern#task#1, DeleteConfigRule, expected 400 / actual 400:
  $.message: expected "1 validation error detected: Value '   ' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+", got "... Member must satisfy regular expression pattern: .*\\S.*"

Cause 2 — config-delete-rule-name-whitespace-pattern#task#2, DeleteConfigRule, expected 400 / actual 400:
  $.__type: expected 'ValidationException', got 'NoSuchConfigRuleException'
  $.message: expected "1 validation error detected: Value '<name with embedded space>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+", got "The ConfigRule '<name with embedded space>' provided in the request is invalid. Please check the configRule name."

Cause 3 — config-get-custom-rule-policy-rule-name-whitespace-pattern#task#1, GetCustomRulePolicy, 400/400:
  $.message: expected the [A-Za-z0-9_-]+ pattern clause for the whitespace-only value, got the `.*\\S.*` clause.

Cause 4 — config-get-custom-rule-policy-rule-name-whitespace-pattern#task#2, GetCustomRulePolicy, 400/400:
  $.__type: expected 'ValidationException', got 'NoSuchConfigRuleException'
  $.message: expected the [A-Za-z0-9_-]+ pattern clause for a dotted name, got "The ConfigRule '<dotted name>' provided in the request is invalid. Please check the configRule name."

Cause 5 — config-put-external-evaluation-rule-name-pattern-edges#task#1, PutExternalEvaluation, 400/400:
  $.message: expected the [A-Za-z0-9_-]+ pattern clause, got the `.*\\S.*` clause.

Cause 6 — config-put-external-evaluation-rule-name-pattern-edges#task#2, PutExternalEvaluation, 400/400:
  $.__type: expected 'ValidationException', got 'NoSuchConfigRuleException'
  $.message: expected the [A-Za-z0-9_-]+ pattern clause for a space-padded name, got "The ConfigRule '<space-padded name>' provided in the request is invalid. Please check the configRule name."

Cause 7 — config-aggregate-compliance-rule-name-filter-length-bound#task#4, DescribeAggregateComplianceByConfigRules, 400/400:
  $.message: expected "2 validation errors detected: Value '' at 'filters.configRuleName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'filters.configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+", got the same two clauses with "... pattern: .*\\S.*" as the second.

Model evidence (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): ConfigRuleName = string @length 1..128 @pattern "\\S"; DeleteConfigRule.ConfigRuleName and PutExternalEvaluation.ConfigRuleName are required members of that shape, GetCustomRulePolicy.ConfigRuleName is optional; all three model NoSuchConfigRuleException (httpError 400, defaulted); ConfigRuleComplianceFilters.ConfigRuleName targets ConfigRuleName and DescribeAggregateComplianceByConfigRules models ValidationException (httpError 400). The model's `\S` matches neither rendering exactly, so which regex the wire quotes per operation is recorded behavior.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: config-delete-rule-name-whitespace-pattern#task#1 — DeleteConfigRule with ConfigRuleName='   '; compare the regular expression quoted in the ValidationException message ([A-Za-z0-9_-]+ expected).
4. Cause 2: config-delete-rule-name-whitespace-pattern#task#2 — DeleteConfigRule with a non-blank name containing a space; expect ValidationException, not NoSuchConfigRuleException.
5. Causes 3/4: config-get-custom-rule-policy-rule-name-whitespace-pattern#task#1 and #task#2 — GetCustomRulePolicy with a whitespace-only name, then with a dotted name.
6. Causes 5/6: config-put-external-evaluation-rule-name-pattern-edges#task#1 and #task#2 — PutExternalEvaluation with a whitespace-only name, then with a valid name padded with spaces.
7. Cause 7: config-aggregate-compliance-rule-name-filter-length-bound#task#4 — DescribeAggregateComplianceByConfigRules with Filters.ConfigRuleName='' ; expect both the length>=1 clause and the [A-Za-z0-9_-]+ pattern clause.
