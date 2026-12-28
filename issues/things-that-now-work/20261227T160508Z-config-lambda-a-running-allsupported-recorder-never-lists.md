Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types
Issue-Key: config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types|_discovered#19|AssertionError|raise AssertionError(f"the recorder did not list the check's own {rtype} in "
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 3f8859bc68d1cba372f8f31cedb5d9c8566159d7

# config__lambda: a running allSupported recorder never lists the check's own S3 bucket, so the scoped custom-rule scenario can never reach its evaluation legs

> _Note: this issue was identified against the code base at commit `3f8859bc68d1cba372f8f31cedb5d9c8566159d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDiscoveredResources

## Description
ONE net-new root cause, grounded in a failing behavioral check of simparity-behavioral-aws-v1 that is marked neither 'ALREADY FILED' nor 'OWNED by'.

Cause 1 of 1: a configuration recorder that reports recording with lastStatus 'Success' never lists a resource that exists in the account, so ListDiscoveredResources answers empty for the bucket the check just created and the custom-rule scoping legs are unreachable.
AWS: Smithy — ListDiscoveredResources(resourceType required) returns resourceIdentifiers and models no error for 'exists but not recorded'; DescribeConfigurationRecorderStatus reports lastStatus/lastErrorCode per recorder. Recorded behavior: with an allSupported recorder started and reporting lastStatus Success, a bucket created afterwards appears in ListDiscoveredResources(resourceType='AWS::S3::Bucket') within minutes, and a newly created change-triggered CUSTOM_LAMBDA rule then evaluates every in-scope recorded resource — and only those in its Scope.ComplianceResourceTypes.
Emulator: the recorder claims success and lists nothing. The check fails with 'AssertionError: the recorder did not list the check's own AWS::S3::Bucket in -243s; recorder status (last, error): [('Success', None)]' — the recorder status pair is ('Success', None) while resourceIdentifiers stays empty, and the negative elapsed figure shows the preceding bring-up had already consumed the budget. The same empty-inventory symptom is filed for the plain config service in this same sweep and, for other service combinations, in open issues 20261227T133756Z-config-s3-ssm-aws-config-never-produces-a.md and 20261225T003443Z-config-sqs-the-unrecorded-vs-recorded-read-path--r3.md; the two open config__lambda issues 20261224T102631Z-config-lambda-config-lambda-iam-s3-bring-up.md and 20261224T102734Z-config-lambda-the-config-recorder-custom-rule-setup.md describe the budget exhaustion of this pair. All four are named for overlap and NOT relied on as cover: none carries this check id (the suite marks the sibling check, not this one, as OWNED).
Why: a client cannot tell a successful recorder from a non-recording one — the status says Success while the inventory is empty — so no custom rule can ever be shown to evaluate in-scope resources or to skip out-of-scope ones, and the scoping guarantee that limits a rule's blast radius is unverifiable.
Fix: the recorder's discovery pipeline in the Config service (what StartConfigurationRecorder arms must enumerate existing resources of the supported types and write a ConfigurationItem per resource, which the ListDiscoveredResources handler reads), and the recorder status it publishes must not report Success while nothing has been recorded. The bring-up latency that leaves this check with no budget belongs to the same path.
Traces: config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving, bootstrap_signal false; 197/237 checks passed; config__lambda 2/4). The check id is in the failing list under '### config__lambda' and is marked neither 'ALREADY FILED' nor 'OWNED by' (the sibling check config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it IS marked OWNED and is excluded here).

[mismatch] config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types:
  File "check_config__lambda_scoped_custom_rule_never_evaluates_a_recorded_resource_outside_its_types.py", line 355, in run -> _discovered (line 319)
  AssertionError: the recorder did not list the check's own AWS::S3::Bucket in -243s; recorder status (last, error): [('Success', None)]
Expected: ListDiscoveredResources(resourceType='AWS::S3::Bucket') eventually contains the created bucket's resourceId, after which the CUSTOM_LAMBDA rule scoped to one resource type evaluates that bucket and leaves a recorded resource of another type unevaluated. Observed: the list stays empty while DescribeConfigurationRecorderStatus reports lastStatus 'Success' with no lastErrorCode. (The bucket name, the -243s figure and the account are this run's values; the requirement is that a recorded resource is listed.)

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; replay simparity-behavioral-aws-v1 and re-replay config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types.
2. `config put-configuration-recorder` with recordingGroup allSupported=true, `config put-delivery-channel`, `config start-configuration-recorder`; confirm `config describe-configuration-recorder-status` reports recording=true and lastStatus Success.
3. Create an S3 bucket (and a resource of a second supported type), then poll `config list-discovered-resources --resource-type AWS::S3::Bucket` — the bucket is never listed although the recorder reports Success.
4. Deploy a Lambda-backed CUSTOM_LAMBDA rule with Scope.ComplianceResourceTypes limited to one of the two types and `config put-config-rule`; `config get-compliance-details-by-config-rule` never yields a result for the in-scope resource, so the out-of-scope exclusion cannot be observed either.
