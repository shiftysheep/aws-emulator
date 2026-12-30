Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__rds.proactive-mode-for-rds-instance-rules-rejected
Issue-Key: config__rds.proactive-mode-for-rds-instance-rules-rejected|_refusal#18|AssertionError|raise AssertionError(f"the request was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 659f070a46b4938e8a0c6cfc706d1ea5edd6d006

# config__rds: PutConfigRule accepts EvaluationModes [{Mode: PROACTIVE}] for managed rules that support only detective evaluation (RDS_STORAGE_ENCRYPTED, RDS_ENHANCED_MONITORING_ENABLED) instead of refusing with InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `659f070a46b4938e8a0c6cfc706d1ea5edd6d006`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
ONE net-new root cause in the Config (StarlingDoveService) emulator, grounded in a failing behavioral check that is marked neither ALREADY FILED nor OWNED by an open issue. ONE CAUSE must be closed before submitting.

Cause 1 of 1: PutConfigRule does not check the requested EvaluationModes against the modes the named AWS managed rule supports, so a managed rule that is detective-only is happily enabled in PROACTIVE mode.
AWS: Smithy — PutConfigRule(ConfigRule required) models InvalidParameterValueException (errorKind client, httpError 400, 'One or more of the specified parameters are not valid'); ConfigRule.EvaluationModes is a list of EvaluationModeConfiguration whose Mode enum is documented 'The valid values are Detective or Proactive', i.e. the mode a given rule may be enabled in is a per-rule property, not a free choice. Recorded behavior: PutConfigRule with Source {Owner: AWS, SourceIdentifier: RDS_STORAGE_ENCRYPTED} or {…: RDS_ENHANCED_MONITORING_ENABLED}, Scope ComplianceResourceTypes [AWS::RDS::DBInstance] and EvaluationModes [{Mode: PROACTIVE}] is refused with code InvalidParameterValueException and the message 'The AWS Config rule you are enabling does not support the specified evaluation modes. Confirm the evaluation modes for the rule are valid and try again.' — the whole sentence is fixed text, it echoes neither the rule name nor the SourceIdentifier nor the mode. The refused rule is not created (it does not appear among the rules DescribeConfigRules reports with a PROACTIVE evaluation mode), while the same Source in [{Mode: DETECTIVE}] is accepted and reads back with Source unchanged and EvaluationModes [{Mode: DETECTIVE}]. A managed rule that does support proactive evaluation (SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED) is accepted in PROACTIVE mode — the positive control in the same recording.
Emulator: the PROACTIVE request is ACCEPTED — PutConfigRule answers HTTP 200 with an empty body ({}), for both RDS managed rules, so no per-rule supported-mode catalog is consulted at all. (Downstream, the same check also expects a proactive evaluation of a live DB instance to end EvaluationStatus FAILED with FailureReason 'No Config rule is enabled in proactive mode for the given resource type.' and Compliance NOT_APPLICABLE; the emulator never gets there because the rule it should have refused is created.)
Why: a client that enables a managed rule in proactive mode relies on the 400 to learn the rule cannot pre-flight that resource type; here it gets a 200, believes CloudFormation/CDK-time pre-flight is in force for RDS instances, and ships configurations that are never actually evaluated proactively. Infrastructure code that catches InvalidParameterValueException to fall back to DETECTIVE never takes that branch, and DescribeConfigRules then reports a proactive rule AWS would not have.
Fix: the validation in the operation's handler in the configservice crate (src/ops/put_config_rule.rs): for Source.Owner=AWS, the requested ConfigRule.EvaluationModes must be intersected with the modes the named SourceIdentifier supports, and a request naming a mode the rule does not support must be refused with InvalidParameterValueException and the fixed message above, creating no rule.
Traces: config__rds.proactive-mode-for-rds-instance-rules-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this branch (emulator serving, bootstrap_signal false; 217/249 checks passed, 28 mismatched, 4 errored). The check below is in the failing list and is marked neither 'ALREADY FILED' nor 'OWNED by'.

[mismatch] config__rds.proactive-mode-for-rds-instance-rules-rejected:
  File "check_config__rds_proactive_mode_for_rds_instance_rules_rejected.py", line 238, in run
    got = _refusal(lambda n=refused_name, s=source, sc=scope: cfg.put_config_rule(
  File "...", line 55, in _refusal
    raise AssertionError(f"the request was accepted: {result!r}")
  AssertionError: the request was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}, 'RetryAttempts': 0}}

Request (check source, lines 8663-8676 of the replay report), issued once per identifier in (RDS_STORAGE_ENCRYPTED, RDS_ENHANCED_MONITORING_ENABLED):
  config.put_config_rule(ConfigRule={'ConfigRuleName': '<label>-proactive-<i>',
      'Scope': {'ComplianceResourceTypes': ['AWS::RDS::DBInstance']},
      'Source': {'Owner': 'AWS', 'SourceIdentifier': '<identifier>'},
      'EvaluationModes': [{'Mode': 'PROACTIVE'}]}, Tags=[...])
  expected: ClientError ('InvalidParameterValueException', 'The AWS Config rule you are enabling does not support the specified evaluation modes. Confirm the evaluation modes for the rule are valid and try again.')
  observed: HTTP 200, empty JSON body
The check then asserts the refused name is absent from the rules DescribeConfigRules reports as proactive, and that the same Source in DETECTIVE mode is accepted and reads back with EvaluationModes [{'Mode': 'DETECTIVE'}].

The positive control immediately before the divergence passed: PutConfigRule for SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED with EvaluationModes [{Mode: PROACTIVE}] was accepted and the rule became listed as proactive — so the mode plumbing works; only the per-managed-rule supported-mode check is missing. The rule names and the DB instance identifier are per-run values and are not part of the requirement; the requirement is the 400/InvalidParameterValueException refusal with the quoted fixed message and that no rule is created.

Related open issue, named for overlap but NOT relied on as cover (it does not carry this check id): 20261022T190340Z-config-putconfigrule-and-putdeliverychannel-are-overly-permissive-inconsistent.md.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator, replay simparity-behavioral-aws-v1 and re-replay the check id in trace_ids.
2. Stand up a Config recorder recording AWS::RDS::DBInstance.
3. Positive control: `config put-config-rule --config-rule '{"ConfigRuleName":"ctl","Scope":{"ComplianceResourceTypes":["AWS::EC2::Subnet"]},"Source":{"Owner":"AWS","SourceIdentifier":"SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED"},"EvaluationModes":[{"Mode":"PROACTIVE"}]}'` — accepted, and the rule is listed with a PROACTIVE evaluation mode.
4. `config put-config-rule --config-rule '{"ConfigRuleName":"rds-proactive","Scope":{"ComplianceResourceTypes":["AWS::RDS::DBInstance"]},"Source":{"Owner":"AWS","SourceIdentifier":"RDS_STORAGE_ENCRYPTED"},"EvaluationModes":[{"Mode":"PROACTIVE"}]}'`, and again with SourceIdentifier RDS_ENHANCED_MONITORING_ENABLED.
   Observed: HTTP 200 with an empty body; `config describe-config-rules` then lists the rule as proactive.
   Expected: HTTP 400 ClientError InvalidParameterValueException, message 'The AWS Config rule you are enabling does not support the specified evaluation modes. Confirm the evaluation modes for the rule are valid and try again.', and no rule created.
5. `config put-config-rule` with the same Source but EvaluationModes [{"Mode":"DETECTIVE"}] — accepted, and `config describe-config-rules --config-rule-names <name>` reads back Source unchanged with EvaluationModes [{"Mode":"DETECTIVE"}].
