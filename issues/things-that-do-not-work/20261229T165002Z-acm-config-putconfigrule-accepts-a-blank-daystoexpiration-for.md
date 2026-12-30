Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__config.expiration-rule-with-a-blank-days-to-expiration-rejected acm__config.expiration-rule-without-days-to-expiration-flags-within-fourteen-days
Issue-Key: acm__config.expiration-rule-with-a-blank-days-to-expiration-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: acm__config.expiration-rule-without-days-to-expiration-flags-within-fourteen-days|_poll#16|AssertionError|raise AssertionError(f"{what} not reached within {cap:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 2de79975b426de8e504ffa1585d2ea6282e1c02f

# acm__config: PutConfigRule accepts a blank daysToExpiration for ACM_CERTIFICATE_EXPIRATION_CHECK, and the managed rule produces no evaluation results at all (2 causes)

> _Note: this issue was identified against the code base at commit `2de79975b426de8e504ffa1585d2ea6282e1c02f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
THIS ISSUE CARRIES 2 CAUSES in the AWS Config surface exercised with ACM certificates. Both must be closed before it is submitted.

Cause 1 of 2: PutConfigRule accepts the AWS managed rule ACM_CERTIFICATE_EXPIRATION_CHECK with a blank daysToExpiration input parameter instead of refusing it, and creates the rule. Failing check: acm__config.expiration-rule-with-a-blank-days-to-expiration-rejected.
AWS: Smithy com.amazonaws.config#PutConfigRule declares the modeled error InvalidParameterValueException (client, HTTP 400); the managed rule's own parameter validation is service-side (recorded behavior for the text). Recorded behavior: PutConfigRule with ConfigRule.Source={Owner: AWS, SourceIdentifier: ACM_CERTIFICATE_EXPIRATION_CHECK} and InputParameters='{"daysToExpiration": ""}' is refused with code InvalidParameterValueException and message 'Blank spaces are not acceptable for input parameter: daysToExpiration.' — fixed text is 'Blank spaces are not acceptable for input parameter: ' and the terminating '.'; the variable part is the offending parameter name taken from the request's InputParameters. Nothing is created: DescribeConfigRules for that name then answers NoSuchConfigRuleException 'One or more ConfigRules provided in the request are invalid. Please check the configRule names.'
Emulator: HTTP 200 with an empty body ({'ResponseMetadata': {'HTTPStatusCode': 200, 'content-length': '2', ...}}) — the blank parameter is stored and a rule that cannot exist on AWS is left behind.
Why: a client that mis-renders its InputParameters (a very common templating mistake — an unset variable becomes "") gets a rule the emulator reports as healthy, while AWS refuses the call. The caller never learns its threshold is missing, and later evaluations in the emulator are keyed on a parameter value AWS would never accept.
Fix: PutConfigRule's input validation for AWS managed rules — validate the managed rule's declared input parameters (reject blank/whitespace-only values) and raise InvalidParameterValueException with the message template above before the rule is written to state.

Cause 2 of 2: the AWS managed rule ACM_CERTIFICATE_EXPIRATION_CHECK produces no evaluation results, so GetComplianceDetailsByConfigRule returns an empty EvaluationResults list for recorded AWS::ACM::Certificate resources. Failing check: acm__config.expiration-rule-without-days-to-expiration-flags-within-fourteen-days.
AWS: Smithy GetComplianceDetailsByConfigRule -> EvaluationResults (list of EvaluationResult{EvaluationResultIdentifier.EvaluationResultQualifier{ResourceType, ResourceId}, ComplianceType}); StartConfigRulesEvaluation (modeled, 200) re-evaluates the named rules. Recorded behavior for the rule semantics (https://docs.aws.amazon.com/config/latest/developerguide/acm-certificate-expiration-check.html): with no daysToExpiration the rule uses a 14-day default, so a recorded certificate 13 days from expiry evaluates NON_COMPLIANT and one 15 days out evaluates COMPLIANT; with daysToExpiration '30' both evaluate NON_COMPLIANT, and DescribeComplianceByConfigRule reports both rules NON_COMPLIANT.
Emulator: after both rules are created (200) and StartConfigRulesEvaluation returns, GetComplianceDetailsByConfigRule(ConfigRuleName=<rule>, ComplianceTypes=[COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE]) yields {} — no EvaluationResult at all for either imported certificate, for the whole polling window.
Why: the compliance verdict is the entire product of a Config rule. A client that creates a managed rule and reads its evaluations sees an empty result set that is indistinguishable from 'nothing in scope', so no expiry alerting, remediation or compliance report can ever fire, and the default-threshold semantics (14 days) are unobservable.
Nearby open issues record the same engine gap on other resource types and should be fixed together or cross-closed: 20261229T145018Z-config-s3-aws-config-over-s3-rules-never-evaluate-the.md ('rules never evaluate') and 20261229T114633Z-config-datasync-the-aws-managed-rule-datasync-task.md ('the AWS managed rule DATASYNC_TASK_LOGGING_ENABLED produces no evaluation results'). Neither is listed as the owner of this check, and neither names ACM_CERTIFICATE_EXPIRATION_CHECK or AWS::ACM::Certificate.
Fix: the Config rule-evaluation engine and the ACM_CERTIFICATE_EXPIRATION_CHECK managed-rule implementation — evaluate recorded AWS::ACM::Certificate configuration items against daysToExpiration (default 14) on StartConfigRulesEvaluation and on recorder changes, and store EvaluationResults so GetComplianceDetailsByConfigRule and DescribeComplianceByConfigRule serve them.

Traces: the two failing checks listed in trace_ids.

## Evidence
Cause 1 — acm__config.expiration-rule-with-a-blank-days-to-expiration-rejected:
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}
  Call: config.put_config_rule(ConfigRule={'ConfigRuleName': '<unique>', 'Source': {'Owner': 'AWS', 'SourceIdentifier': 'ACM_CERTIFICATE_EXPIRATION_CHECK'}, 'Scope': {'ComplianceResourceTypes': ['AWS::ACM::Certificate']}, 'InputParameters': '{"daysToExpiration": ""}'}, Tags=[...])
  Expected (recorded AWS): ('InvalidParameterValueException', 'Blank spaces are not acceptable for input parameter: daysToExpiration.'), HTTP 400, and DescribeConfigRules for that name then ('NoSuchConfigRuleException', 'One or more ConfigRules provided in the request are invalid. Please check the configRule names.').

Cause 2 — acm__config.expiration-rule-without-days-to-expiration-flags-within-fourteen-days:
  AssertionError: default-threshold verdicts {'arn:aws:acm:us-west-2:000000000000:certificate/3057a677-...': ('AWS::ACM::Certificate', 'NON_COMPLIANT'), 'arn:aws:acm:us-west-2:000000000000:certificate/95aa7a83-...': ('AWS::ACM::Certificate', 'COMPLIANT')} not reached; last read {}
  i.e. GetComplianceDetailsByConfigRule(ConfigRuleName=<default rule>, ComplianceTypes=['COMPLIANT','NON_COMPLIANT','NOT_APPLICABLE']) returned EvaluationResults=[] throughout. The certificate ARNs and the resource ids are per-run values; the requirement is that each recorded AWS::ACM::Certificate in scope gets an EvaluationResult whose ComplianceType is NON_COMPLIANT when it expires within the threshold (14 days by default) and COMPLIANT otherwise. PutConfigRule (both rules), StartConfigRulesEvaluation and ListDiscoveredResources all answered 200 in this run — only the verdicts are missing.

Smithy (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json):
  PutConfigRule(ConfigRule required, Tags) -> Unit; errors InsufficientPermissionsException, InvalidParameterValueException, MaxNumberOfConfigRulesExceededException, NoAvailableConfigurationRecorderException, ResourceInUseException (all client, httpError 400).
  StartConfigRulesEvaluation(ConfigRuleNames) -> {}; errors include NoSuchConfigRuleException.
  GetComplianceDetailsByConfigRule(ConfigRuleName required, ComplianceTypes, Limit, NextToken) -> EvaluationResults, NextToken (paginated).

## Steps to Reproduce
1. Boot the emulator; start a configuration recorder and delivery channel recording AWS::ACM::Certificate (as the checks do), then acm.import_certificate two self-signed certificates expiring in 13 and 15 days and wait until ListDiscoveredResources(resourceType='AWS::ACM::Certificate') shows both.
2. Cause 1: config.put_config_rule(ConfigRule={'ConfigRuleName': '<name>', 'Source': {'Owner': 'AWS', 'SourceIdentifier': 'ACM_CERTIFICATE_EXPIRATION_CHECK'}, 'Scope': {'ComplianceResourceTypes': ['AWS::ACM::Certificate']}, 'InputParameters': '{"daysToExpiration": ""}'}) -> observed HTTP 200; expected HTTP 400 InvalidParameterValueException 'Blank spaces are not acceptable for input parameter: daysToExpiration.' and no rule created.
3. Cause 2: create the same managed rule WITHOUT InputParameters and a second one with '{"daysToExpiration": "30"}', call config.start_config_rules_evaluation(ConfigRuleNames=[both]), then poll config.get_compliance_details_by_config_rule(ConfigRuleName=<each>, ComplianceTypes=['COMPLIANT','NON_COMPLIANT','NOT_APPLICABLE']) -> EvaluationResults stays empty. Expected: the 13-day certificate NON_COMPLIANT and the 15-day one COMPLIANT under the default rule, both NON_COMPLIANT under the 30-day rule, and DescribeComplianceByConfigRule reporting both rules NON_COMPLIANT.
4. Re-replay the two checks in trace_ids.
