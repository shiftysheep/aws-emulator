Issue-Source: trace-sweep-divergence
Issue-Trace: create-sampling-rule-service-name-past-model-length-accepted
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-sampling-rule-service-name-past-model-length-accepted
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|CreateSamplingRule|2xx->4xx|$.SamplingRuleRecord
Issue-Key: xray|CreateSamplingRule|2xx->4xx|status
Issue-Key: xray|UpdateSamplingRule|2xx->4xx|$.SamplingRuleRecord
Issue-Key: xray|UpdateSamplingRule|2xx->4xx|status
Issue-Key: xray|DeleteSamplingRule|2xx->4xx|$.SamplingRuleRecord
Issue-Key: xray|DeleteSamplingRule|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 4c8c8e2c7684dfc7bf2abe1bfcdab55d03d4830c

# X-Ray refuses a sampling rule whose ServiceName is past the modeled length, which AWS accepts, breaking the rule's whole lifecycle

> _Note: this issue was identified against the code base at commit `4c8c8e2c7684dfc7bf2abe1bfcdab55d03d4830c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSamplingRule

## Description
The X-Ray emulator refuses a CreateSamplingRule whose SamplingRule.ServiceName is longer than the value the Smithy model's @length maximum allows, even though the recorded service ACCEPTS such a rule and stores the over-long name verbatim. Because the rule is never created, every later operation in that rule's lifecycle (UpdateSamplingRule, DeleteSamplingRule) is refused as well. Three causes, all on the xray service, all in the CreateSamplingRule/UpdateSamplingRule/DeleteSamplingRule path.

Cause 1 of 3: CreateSamplingRule answers 400 for a ServiceName past the modeled @length maximum, where AWS answers 200 and stores it.
AWS: Smithy com.amazonaws.xray#SamplingRule.ServiceName targets ServiceName with @length min 0 max 64; CreateSamplingRule (POST /CreateSamplingRule, success 200) models InvalidRequestException (400), RuleLimitExceededException (400) and ThrottledException (429). Recorded behavior only for this member: the recorded response to a CreateSamplingRule carrying a ServiceName longer than that modeled maximum (the recorded request pads 'svcname-bound-' with filler past 64 characters) is HTTP 200 with a full SamplingRuleRecord whose SamplingRule.ServiceName is the submitted over-long string echoed back unchanged, alongside the rule's minted RuleARN, CreatedAt and ModifiedAt. In other words real X-Ray does not apply the ServiceName length bound at the service boundary, however it applies the bounds on other members of the same shape.
Emulator: answers HTTP 400 and no body member SamplingRuleRecord at all (replay: 'status: expected 200, got 400; $.SamplingRuleRecord: missing ... got None'), so the rule is never stored.
Why: a client that submits a service name longer than the modeled bound — which real X-Ray accepts, so SDK-side validation is not the only gate — is told its rule configuration is invalid and gets no rule. Code that creates a sampling rule at start-up and then samples against it never gets a rule to sample against, and the failure appears only against the emulator, not against AWS.
Fix: the request-validation step for CreateSamplingRule in the xray service crate — the ServiceName @length bound must not be enforced as a 400 refusal on this path; the operation handler must store the submitted name and echo it in SamplingRuleRecord.SamplingRule.ServiceName.
Traces: create-sampling-rule-service-name-past-model-length-accepted#task#2.

Cause 2 of 3: UpdateSamplingRule on that rule answers 400 instead of returning the updated record.
AWS: Smithy UpdateSamplingRule (POST /UpdateSamplingRule, success 200) takes a required SamplingRuleUpdate and returns SamplingRuleRecord; its modeled errors are InvalidRequestException (400) and ThrottledException (429). Recorded behavior: the update of the rule created in Cause 1 — changing FixedRate from 0.2 to 0.35 — returns HTTP 200 with the whole SamplingRuleRecord, FixedRate 0.35, and SamplingRule.ServiceName still the over-long name, i.e. the rule exists and is editable with that name in place.
Emulator: answers HTTP 400 with no SamplingRuleRecord ('status: expected 200, got 400; $.SamplingRuleRecord: missing'). Hypothesis: downstream of Cause 1 — the named rule was never stored, so the update is refused for an absent rule; SamplingRuleUpdate.ServiceName carries the same @length max 64, so this path may additionally over-enforce the bound in its own right and must be checked separately.
Why: a client cannot adjust the sampling rate of a rule AWS let it create; the edit path reports the rule's configuration as invalid rather than applying it, and the FixedRate a service samples at stays at its old value.
Fix: the UpdateSamplingRule path in the xray service crate — its own ServiceName length enforcement must be removed for the same reason as Cause 1, and the operation must resolve and mutate the rule stored by Cause 1. Must be re-replayed on its own step after Cause 1 is fixed, not assumed closed.
Traces: create-sampling-rule-service-name-past-model-length-accepted#task#3.

Cause 3 of 3: DeleteSamplingRule on that rule answers 400 instead of returning the deleted record.
AWS: Smithy DeleteSamplingRule (POST /DeleteSamplingRule, success 200) takes RuleName/RuleARN and returns SamplingRuleRecord; modeled errors InvalidRequestException (400) and ThrottledException (429). Recorded behavior: deleting the rule created in Cause 1 by its RuleName returns HTTP 200 with the SamplingRuleRecord of the deleted rule, including SamplingRule.ServiceName as the over-long name and FixedRate 0.35 from the preceding update.
Emulator: answers HTTP 400 with no SamplingRuleRecord ('status: expected 200, got 400; $.SamplingRuleRecord: missing'). Hypothesis: downstream of Cause 1 — there is nothing stored under that RuleName to delete, so the delete is refused instead of succeeding.
Why: cleanup of a rule AWS created cannot complete, and a caller that keys teardown off the 200 and the returned record (archiving it, or re-creating from it) takes the error branch for a rule that on AWS exists and is deletable.
Fix: the DeleteSamplingRule path in the xray service crate must find and remove the rule stored by Cause 1 and return its record; re-replay this step after Cause 1 rather than assuming the cascade is closed.
Traces: create-sampling-rule-service-name-past-model-length-accepted#task#5.

Relation to open issues: 20261221T064357Z-xray-x-ray-sampling-rule-string-length-constraints-unenforced.md reports the OPPOSITE direction for other members of the same shapes (ResourceARN 501, Host 65, HTTPMethod 11 accepted where AWS refuses). It does not cover these steps — the replay reports no owned_by for them — and the two findings must be reconciled: the recorded service enforces those members but NOT ServiceName, so a blanket @length gate over SamplingRule/SamplingRuleUpdate satisfies that issue while causing this one. 20261217T092056Z-xray-x-ray-getsamplingtargets-drops-statistics-documents-synthesizes-quota.md owns GetSamplingTargets only.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 83 fixtures, 430 steps, 411 passed, 19 mismatched, 13 divergence clusters, score 95.6%, emulator_up true, bootstrap_signal false. Three clusters carry neither stub_path nor owned_by; all three are in fixture create-sampling-rule-service-name-past-model-length-accepted and are bundled here.

Cause 1 — create-sampling-rule-service-name-past-model-length-accepted#task#2, operation CreateSamplingRule, verdict mismatch, divergence_key 'service=xray|CreateSamplingRule|status=200->400|keys=$.SamplingRuleRecord,status'. Expected status 200, actual 400. Detail: '$.SamplingRuleRecord: missing (expected {CreatedAt: <shaped-not-asserted>, ModifiedAt: <shaped-not-asserted>, SamplingRule: {Attributes: {}, FixedRate: 0.2, HTTPMethod: GET, Host: *, Priority: 9627, ReservoirSize: 0, ResourceARN: *, RuleARN: arn:aws:xray:<region>:<account>:sampling-rule/<RuleName>, RuleName: <RuleName>, ServiceName: svcname-bound-nnn…n (longer than the modeled 64-char maximum), ServiceType: *, URLPath: /limits/*, Version: 1}}, got None)'. The recorded SamplingRuleRecord echoes the submitted over-long ServiceName verbatim; the RuleARN, RuleName, CreatedAt and ModifiedAt in it are per-environment values and are not part of the requirement.

Cause 2 — create-sampling-rule-service-name-past-model-length-accepted#task#3, operation UpdateSamplingRule, divergence_key 'service=xray|UpdateSamplingRule|status=200->400|keys=$.SamplingRuleRecord,status'. Expected 200, actual 400; '$.SamplingRuleRecord: missing' with the expected record carrying FixedRate 0.35 and the same over-long ServiceName.

Cause 3 — create-sampling-rule-service-name-past-model-length-accepted#task#5, operation DeleteSamplingRule, divergence_key 'service=xray|DeleteSamplingRule|status=200->400|keys=$.SamplingRuleRecord,status'. Expected 200, actual 400; '$.SamplingRuleRecord: missing' with the expected record carrying FixedRate 0.35 and the same over-long ServiceName.

Model evidence (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json): SamplingRule.ServiceName -> ServiceName, required, @length min 0 max 64; SamplingRuleUpdate.ServiceName -> ServiceName, @length min 0 max 64; CreateSamplingRule http POST /CreateSamplingRule code 200, errors InvalidRequestException(400)/RuleLimitExceededException(400)/ThrottledException(429); UpdateSamplingRule and DeleteSamplingRule http POST, code 200, errors InvalidRequestException(400)/ThrottledException(429). The recorded 200 for an over-long ServiceName is therefore recorded behavior that contradicts enforcing that bound at the wire boundary.

Code context: services/service-com-amazonaws-xray-awsxray/src/ops/create_sampling_rule.rs handle() contains no explicit ServiceName length check (its own refusals are duplicate-name, rule-limit and tag validation), so the 400 originates in the centralized deserialize -> validate step over CREATE_SAMPLING_RULE_INPUT_SCHEMA (see the operation's INPUT_SCHEMA at create_sampling_rule.rs:180) or in crate::state's sampling-rule rejection rules.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus; fixture create-sampling-rule-service-name-past-model-length-accepted diverges deterministically at task#2, task#3 and task#5.
3. By hand against the emulator's xray endpoint:
   a. POST /CreateSamplingRule with a SamplingRule whose required members are all valid except ServiceName, which is longer than the modeled 64-character maximum (e.g. 'svcname-bound-' padded past 64 chars). Emulator answers HTTP 400 with no SamplingRuleRecord; AWS answers HTTP 200 with a SamplingRuleRecord whose SamplingRule.ServiceName is the submitted string echoed verbatim.
   b. POST /UpdateSamplingRule for that RuleName changing only FixedRate. Emulator answers HTTP 400 with no SamplingRuleRecord; AWS answers HTTP 200 with the record carrying the new FixedRate and the unchanged over-long ServiceName.
   c. POST /DeleteSamplingRule for that RuleName. Emulator answers HTTP 400 with no SamplingRuleRecord; AWS answers HTTP 200 with the deleted rule's SamplingRuleRecord.
4. After fixing, re-replay create-sampling-rule-service-name-past-model-length-accepted#task#2 AND both fixture#step entries in trace_ids (task#3, task#5): causes 2 and 3 are later steps of the same lifecycle and are only exercised by replaying their own steps.
