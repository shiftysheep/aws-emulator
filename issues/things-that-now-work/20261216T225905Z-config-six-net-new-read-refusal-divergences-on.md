Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.configuration-recorder-status-two-recorder-names-rejected config.describe-recorder-status-naming-two-recorders-rejected config.recorder-status-without-a-name-lists-the-account-recorder config.describe-configuration-recorders-two-names-rejected config.describe-aggregators-with-one-unknown-name-rejected config.compliance-by-resource-id-without-resource-type-rejected config.compliance-by-config-rule-reports-function-verdicts-and-type-filter config.get-compliance-details-by-resource-insufficient-data-filter-rejected
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.configuration-recorder-status-two-recorder-names-rejected|run#18|AssertionError|assert got == ("ValidationException", "Only one recorder name may be specified."), f"two recorder names: got {got!r}"
Issue-Key: config.describe-recorder-status-naming-two-recorders-rejected|run#21|AssertionError|assert got == ("ValidationException", "Only one recorder name may be specified."), f"naming two recorders answered {got!r}"
Issue-Key: config.recorder-status-without-a-name-lists-the-account-recorder|run#24|AssertionError|assert got == ("ValidationException", "Only one recorder name may be specified."), f"naming two recorders gave {got!r}"
Issue-Key: config.describe-configuration-recorders-two-names-rejected|run#11|AssertionError|assert linked not in unnamed, "no names given must leave the service-linked recorder out"
Issue-Key: config.describe-aggregators-with-one-unknown-name-rejected|run#11|AssertionError|assert got == ("NoSuchConfigurationAggregatorException", _MISSING), (
Issue-Key: config.compliance-by-resource-id-without-resource-type-rejected|run#11|AssertionError|assert got == (
Issue-Key: config.compliance-by-config-rule-reports-function-verdicts-and-type-filter|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {got!r}")
Issue-Key: config.get-compliance-details-by-resource-insufficient-data-filter-rejected|run#17|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# config: six net-new read/refusal divergences on recorder, aggregator and compliance reads (6 causes)

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationRecorderStatus

## Description
SIX distinct net-new root causes on AWS Config's recorder/aggregator/compliance READ path, all grounded in failing behavioral checks under service heading `config`. SIX CAUSES must be closed before submitting.

None is covered by an open issue. Nearest neighbours were checked and do NOT cover them: 20261216T214057Z-config-validationexception-messages-render-collection-and-enum-violations-unlike.md names DescribeRemediationExceptions / DescribeRemediationExecutionStatus / DescribeConfigRuleEvaluationStatus / ListConfigurationRecorders only; 20261216T214057Z-config-rule-name-resource-type-and-recorder-preconditions-return.md covers the error CLASS of rule/resource-type/recorder preconditions, not the multi-name recorder message, the service-linked listing, or any compliance filter; 20261216T214057Z-config-aggregator-reads-and-remediation-failure-lists-are-served.md covers aggregate reads served from wrong state, not the partial-unknown-name refusal message; 20261022T190340Z-config-putconfigrule-and-putdeliverychannel-are-overly-permissive-inconsistent.md is a write-path issue.

--- Cause 1 of 6: DescribeConfigurationRecorderStatus (and DescribeConfigurationRecorders) refuse more than one recorder name with emulator-authored message text.
AWS: naming two recorders is refused HTTP 400 `ValidationException` with the whole message being fixed text and naming no value: "Only one recorder name may be specified." Smithy: DescribeConfigurationRecorderStatus.ConfigurationRecorderNames targets ConfigurationRecorderNameList and the operation models ValidationException (httpError 400); DescribeConfigurationRecorders has the identical input and error set. The message itself is recorded behavior.
Emulator: same status and error code, but the message is "you have specified more than one configuration recorder: ConfigurationRecorderNames carries 2 names" — emulator wording that additionally interpolates the member name and the submitted count, neither of which AWS echoes.
Why: a client asserting on, logging or matching the refusal text (the only thing distinguishing this validation failure from the others ValidationException covers) diverges on every multi-name read.
Fix: the ValidationException message selected by the DescribeConfigurationRecorderStatus and DescribeConfigurationRecorders handlers' multi-name validation.
Traces: config.configuration-recorder-status-two-recorder-names-rejected, config.describe-recorder-status-naming-two-recorders-rejected, config.recorder-status-without-a-name-lists-the-account-recorder (the same assertion in three flows; config.describe-configuration-recorders-two-names-rejected asserts it too but fails earlier on Cause 2).

--- Cause 2 of 6: DescribeConfigurationRecorders with NO names returns the service-linked recorder alongside the customer-managed one.
AWS: an unnamed DescribeConfigurationRecorders lists only the account's CUSTOMER-MANAGED recorders. A service-linked recorder is reachable only by naming it — through ServicePrincipal (Smithy: DescribeConfigurationRecorders.ServicePrincipal, @length 1..128, @pattern ^[\w+=,.@-]+$), by its Arn, or by its name — and the entry returned that way carries `servicePrincipal`; the unnamed listing omits it entirely (recorded behavior; the model gives the service principal its own filter member precisely because those recorders are not part of the default listing).
Emulator: the unnamed read includes the service-linked recorder in ConfigurationRecorders, so the check's assertion that the service-linked name is absent from the unnamed listing fails (`AssertionError: no names given must leave the service-linked recorder out`).
Why: a client enumerating "my recorders" to stop, delete or re-put them picks up a recorder it does not own and must not touch; the operations on it then fail or disturb another service's recording.
Fix: the DescribeConfigurationRecorders handler's listing filter — exclude recorders that carry a servicePrincipal unless the request names them by ServicePrincipal, Arn or name.
Traces: config.describe-configuration-recorders-two-names-rejected.

--- Cause 3 of 6: DescribeConfigurationAggregators naming a mix of existing and absent aggregators returns the SINGULAR not-found message.
AWS: when ConfigurationAggregatorNames holds more than one name and at least one does not exist, the refusal is HTTP 400 `NoSuchConfigurationAggregatorException` with the PLURAL, value-free text "At least one of the configuration aggregators does not exist. Check the configuration aggregator names and try again." — the whole message is fixed text; no name is interpolated. The singular form ("The configuration aggregator does not exist. Check the configuration aggregator name and try again.") is the text AWS uses for a single-name request. Smithy: DescribeConfigurationAggregators.ConfigurationAggregatorNames is a list @length 0..10 and the operation models NoSuchConfigurationAggregatorException (httpError 400); the per-cardinality wording is recorded behavior.
Emulator: returns the singular message for the multi-name request, in both orders (existing-then-absent and absent-then-existing).
Why: AWS deliberately keeps the list-input message generic and plural; the singular text tells a caller a single aggregator was asked for, and any client matching the refusal text for a batch read diverges.
Fix: the NoSuchConfigurationAggregatorException message selected by the DescribeConfigurationAggregators handler — choose the plural text whenever the request names more than one aggregator.
Traces: config.describe-aggregators-with-one-unknown-name-rejected.

--- Cause 4 of 6: DescribeComplianceByResource refuses a ResourceId without a ResourceType with emulator-authored text.
AWS: HTTP 400 `InvalidParameterValueException` with the fixed message "ResourceType should not be null when resourceId is provided." (no value from the request appears in it). Smithy: DescribeComplianceByResource takes ResourceType and ResourceId as independent optional members and models InvalidParameterValueException (httpError 400), so the pairing rule and its wording are recorded behavior.
Emulator: same status and code, message "If you specify a resource ID, you must also specify a type for ResourceType."
Why: message-level assertions and operator-facing logs diverge for the most common misuse of this read.
Fix: the InvalidParameterValueException message in DescribeComplianceByResource's input validation.
Traces: config.compliance-by-resource-id-without-resource-type-rejected.

--- Cause 5 of 6: DescribeComplianceByConfigRule ACCEPTS NOT_APPLICABLE in ComplianceTypes instead of refusing it.
AWS: this read admits only COMPLIANT and NON_COMPLIANT in ComplianceTypes; NOT_APPLICABLE (and INSUFFICIENT_DATA) are refused HTTP 400 `InvalidParameterValueException` "The provided compliance type is not allowed. The valid values allowed are: [COMPLIANT, NON_COMPLIANT]. Provide a valid compliance type." The fixed text is "The provided compliance type is not allowed. The valid values allowed are: [" + the operation's allowed list + "]. Provide a valid compliance type." Smithy: ComplianceTypes targets ComplianceType whose enum is [COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE, INSUFFICIENT_DATA] — the per-operation narrowing below the enum is recorded behavior, and the operation models InvalidParameterValueException (httpError 400).
Emulator: answers 200 with an empty result set (`{}` after the check projects it), so an unsupported filter silently reads as "no rules match".
Why: a caller filtering by NOT_APPLICABLE is told there are no such rules rather than that the filter is not allowed, which turns a programming error into a silent empty answer and hides rules from compliance reporting.
Fix: ComplianceTypes validation in the DescribeComplianceByConfigRule handler (allowed set + the refusal above) before the filter is applied.
Traces: config.compliance-by-config-rule-reports-function-verdicts-and-type-filter.

--- Cause 6 of 6: GetComplianceDetailsByResource refuses a disallowed ComplianceTypes value with emulator-authored text.
AWS: INSUFFICIENT_DATA is refused HTTP 400 `InvalidParameterValueException` "The provided compliance type is not allowed. The valid values allowed are: [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT]. Provide a valid compliance type." — same fixed frame as Cause 5, with this operation's own allowed list (and in that order). Smithy: GetComplianceDetailsByResource.ComplianceTypes @length 0..3 over the ComplianceType enum; the operation models InvalidParameterValueException (httpError 400).
Emulator: right status and code, but the message is "'INSUFFICIENT_DATA' is not a valid value for ComplianceTypes; the valid values are COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE." — emulator wording that echoes the rejected value, names the member, and prints the allowed values in a different order and without brackets.
Why: clients asserting the documented refusal text diverge, and the emulator's generic enum renderer is being used where AWS has a per-operation compliance-type message.
Fix: the InvalidParameterValueException message for ComplianceTypes in GetComplianceDetailsByResource (share the frame with Cause 5, parameterised by the operation's allowed list).
Traces: config.get-compliance-details-by-resource-insufficient-data-filter-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 193/237 passed, bootstrap_signal false (the emulator was serving — 177/199 `config` checks passed).

Cause 1 — config.configuration-recorder-status-two-recorder-names-rejected [mismatch]:
  DescribeConfigurationRecorderStatus(ConfigurationRecorderNames=[<existing>, <other>])
  expected: ('ValidationException', 'Only one recorder name may be specified.')
  got:      ('ValidationException', 'you have specified more than one configuration recorder: ConfigurationRecorderNames carries 2 names')
  Identical expected/actual pair in config.describe-recorder-status-naming-two-recorders-rejected and config.recorder-status-without-a-name-lists-the-account-recorder.

Cause 2 — config.describe-configuration-recorders-two-names-rejected [mismatch]:
  After a customer-managed recorder and a service-linked recorder both exist (the latter readable by its ServicePrincipal and carrying servicePrincipal in its entry):
  File "check_config_describe_configuration_recorders_two_names_rejected.py", line 190, in run
  AssertionError: no names given must leave the service-linked recorder out
  expected: DescribeConfigurationRecorders() lists the customer-managed recorder only.
  got:      the listing also contains the service-linked recorder.

Cause 3 — config.describe-aggregators-with-one-unknown-name-rejected [mismatch]:
  DescribeConfigurationAggregators(ConfigurationAggregatorNames=[<existing>, <absent>])
  expected: ('NoSuchConfigurationAggregatorException', 'At least one of the configuration aggregators does not exist. Check the configuration aggregator names and try again.')
  got:      ('NoSuchConfigurationAggregatorException', 'The configuration aggregator does not exist. Check the configuration aggregator name and try again.')

Cause 4 — config.compliance-by-resource-id-without-resource-type-rejected [mismatch]:
  DescribeComplianceByResource(ResourceId=<account id>) with no ResourceType
  expected: ('InvalidParameterValueException', 'ResourceType should not be null when resourceId is provided.')
  got:      ('InvalidParameterValueException', 'If you specify a resource ID, you must also specify a type for ResourceType.')

Cause 5 — config.compliance-by-config-rule-reports-function-verdicts-and-type-filter [mismatch]:
  DescribeComplianceByConfigRule(ConfigRuleNames=[<passing>, <failing>], ComplianceTypes=['NOT_APPLICABLE']) — the COMPLIANT and NON_COMPLIANT filters on the same two rules behaved correctly first.
  expected: ('InvalidParameterValueException', 'The provided compliance type is not allowed. The valid values allowed are: [COMPLIANT, NON_COMPLIANT]. Provide a valid compliance type.')
  got:      HTTP 200, empty result — AssertionError: expected a refusal, but the call returned {}

Cause 6 — config.get-compliance-details-by-resource-insufficient-data-filter-rejected [mismatch]:
  GetComplianceDetailsByResource(ResourceType='AWS::::Account', ResourceId=<account id>, ComplianceTypes=['INSUFFICIENT_DATA'])
  expected: ('InvalidParameterValueException', 'The provided compliance type is not allowed. The valid values allowed are: [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT]. Provide a valid compliance type.')
  got:      ('InvalidParameterValueException', "'INSUFFICIENT_DATA' is not a valid value for ComplianceTypes; the valid values are COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE.")

Per-run values (recorder/aggregator/rule names from ctx.unique_name, the account id, request ids, timestamps) are not part of any requirement; the requirements are the statuses, error codes and the message templates above.

Model grounding (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): DescribeConfigurationRecorderStatus/DescribeConfigurationRecorders input {ConfigurationRecorderNames, ServicePrincipal, Arn} with errors NoSuchConfigurationRecorderException + ValidationException (both 400); DescribeConfigurationAggregators.ConfigurationAggregatorNames @length 0..10 with NoSuchConfigurationAggregatorException (400); DescribeComplianceByResource/DescribeComplianceByConfigRule/GetComplianceDetailsByResource all take ComplianceTypes @length 0..3 over enum ComplianceType = [COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE, INSUFFICIENT_DATA] and model InvalidParameterValueException (400).

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator; replay simparity-behavioral-aws-v1.
2. Cause 1: PutConfigurationRecorder for one recorder, then DescribeConfigurationRecorderStatus(ConfigurationRecorderNames=[thatName, 'other']); expect 400 ValidationException 'Only one recorder name may be specified.' Repeat for DescribeConfigurationRecorders.
3. Cause 2: create a customer-managed recorder and a service-linked recorder; call DescribeConfigurationRecorders() with no arguments and confirm only the customer-managed recorder is listed, while DescribeConfigurationRecorders(ServicePrincipal=<principal>) returns the service-linked one with servicePrincipal set.
4. Cause 3: PutConfigurationAggregator one aggregator, then DescribeConfigurationAggregators(ConfigurationAggregatorNames=[thatName, 'absent']) and the reverse order; expect the plural 'At least one of the configuration aggregators does not exist. Check the configuration aggregator names and try again.'
5. Cause 4: DescribeComplianceByResource(ResourceId=<account>) with no ResourceType; expect 'ResourceType should not be null when resourceId is provided.'
6. Cause 5: DescribeComplianceByConfigRule(ConfigRuleNames=[<rule>], ComplianceTypes=['NOT_APPLICABLE']); expect a 400 InvalidParameterValueException naming the allowed list [COMPLIANT, NON_COMPLIANT], not an empty 200.
7. Cause 6: GetComplianceDetailsByResource(ResourceType='AWS::::Account', ResourceId=<account>, ComplianceTypes=['INSUFFICIENT_DATA']); expect the allowed-list message [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT].
8. Re-replay every check id in trace_ids to confirm the fix.
