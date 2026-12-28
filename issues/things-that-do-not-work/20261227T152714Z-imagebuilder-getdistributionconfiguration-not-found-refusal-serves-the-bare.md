Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-distribution-config-multi-region
Issue-Step: teardown#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-distribution-config-multi-region
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|GetDistributionConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 4f92545a3b937b9235c3248796b7f0235c141038

# imagebuilder: GetDistributionConfiguration not-found refusal serves the bare-ARN text where the wire fixture requires AWS's resource-labelled template

> _Note: this issue was identified against the code base at commit `4f92545a3b937b9235c3248796b7f0235c141038`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
ONE net-new root cause (Cause 1 of 1) found replaying wire corpus simparity-wire-aws-v1. The divergence cluster carries an EMPTY stub_path and an EMPTY owned_by, so no unimplemented-operation issue is filed for it and no open issue carries its replay key (fixture imagebuilder-distribution-config-multi-region, step teardown#6).

RELATED OPEN ISSUES, named up front because this exact wording has been flipped globally more than once and a blanket flip will re-break something that passes today. 20261225T014942Z-ec2-iam-imagebuilder-imagebuilder-getdistributionconfiguration-on-an-absent-arn-serves-the.md records the OPPOSITE requirement for this very operation (the bare-ARN sentence) from two behavioral checks. 20261225T004945Z-ec2-imagebuilder-getdistributionconfiguration-on-a-name-that-was.md and 20261201T123631Z-ec2-iam-imagebuilder-distribution-configuration-not-found-refusal.md record the SAME requirement as this issue, but all three are BEHAVIORAL issues keyed to behavioral check ids — none of them carries this wire fixture/step, so none covers this divergence. Reconcile, do not flip the shared formatter a further time.

Cause 1 of 1: GetDistributionConfiguration on a distribution-configuration ARN this Region holds nothing under is refused with the right status and code but the wrong message template. Fixture imagebuilder-distribution-config-multi-region, step teardown#6.
  AWS: recorded behavior only for the message text. Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json) models GetDistributionConfiguration as GET /GetDistributionConfiguration, success code 200, input one required @httpQuery member distributionConfigurationArn (@pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$); its modelled errors are CallRateLimitExceededException (429), ClientException (400), ForbiddenException (403), InvalidRequestException (400), ServiceException (500) and ServiceUnavailableException (503). ResourceNotFoundException is NOT bound to this operation, so the model states nothing about this refusal and the requirement comes from the recording. The recording requires HTTP 404 with message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." The FIXED text is "The following required resource '", the kind label DistributionConfiguration, "' cannot be found: '" and "'."; the ONLY variable part is the distribution-configuration ARN echoed back from the request. Inside that ARN the partition, the Region, the 12-digit account id and the generated configuration name are per-run values filling the template and are not part of the requirement.
  Emulator: the status (404) and the error code are correct; only the message diverges. For an ARN it holds nothing under, the emulator answers "The resource ARN '<distributionConfigurationArn>' was not found." — the bare-ARN sentence, naming no resource kind. The handler takes that text unconditionally: the not-found branch builds its ResourceNotFoundException from crate::state::resource_arn_not_found_message(&input.distribution_configuration_arn), and the module doc states the choice deliberately, claiming a configuration's OWN read (this one and the sibling infrastructure configuration's) quotes the ARN alone while only routes that RESOLVE a configuration for something else name the kind. The recorded teardown read contradicts that split for this operation.
  Why: an HTTP status, an error code and an error message are all requirements. A teardown reconciler, deployment tool or operator that matches AWS's fixed not-found text — or that tells "a required reference is missing" apart from a plain read miss by that wording — sees a mismatch on an otherwise correct 404, and error text produced against the emulator is not portable back to real AWS. Because the divergence lands in a multi-region teardown read, a client verifying that a distribution configuration is gone by its refusal wording concludes wrongly about the resource's state.
  Fix: the not-found branch of the GetDistributionConfiguration handler in the imagebuilder service crate, and the shared not-found message formatter it selects — the template must be chosen so that both this recorded requirement and the contradicting recordings named above can hold, rather than by one unconditional global choice. Re-check the behavioral checks named in 20261225T014942Z before changing the shared helper.
  Traces: wire fixture imagebuilder-distribution-config-multi-region, step teardown#6 (the post-delete multi-region teardown read). Code: services/service-com-amazonaws-imagebuilder-imagebuilder/src/ops/get_distribution_configuration.rs:193-212 (the ResourceNotFoundException branch) and :205-207 (the resource_arn_not_found_message call), with the contrasting required_resource_not_found_message named in the same module's doc at lines 9-18.

## Evidence
One replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout: 530 steps total, 487 passed (91.9%), 38 mismatched, 0 errored, 5 blocked, 61 fixtures replayed, 0 unreplayable, bootstrap_signal FALSE (emulator_up true — /__admin/health answered 200 and the data listener accepts). The replay reported 2 divergence clusters; the other one (service logs, DeleteLogGroup) is marked owned_by an open issue and is skipped. imagebuilder IS stood up (get_bootstrap_status reports an EMPTY pending set), so this is a fidelity divergence and not a bootstrap gap.

[mismatch] fixture imagebuilder-distribution-config-multi-region, step teardown#6, service imagebuilder, operation GetDistributionConfiguration
  divergence_key: service=imagebuilder|GetDistributionConfiguration|status=404->404|keys=$.message
  detail: $.message: value_mismatch
  Expected: HTTP 404, message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'."
  Actual:   HTTP 404, message "The resource ARN '<distributionConfigurationArn>' was not found."
  The status matches (404 -> 404) and the only diverging key is $.message. In the raw replay output that ARN reads arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-probe-imagebuilder-ib-dist-multi-ecca2561 — the Region us-west-2, the account id 000000000000 and the generated name sim2real-probe-imagebuilder-ib-dist-multi-ecca2561 are per-run values filling the template, never part of the requirement. affected_count 1 (imagebuilder-distribution-config-multi-region#teardown#6).

Model corroboration (smithy_query on services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): GetDistributionConfiguration — http {method GET, uri /GetDistributionConfiguration, code 200}; input {distributionConfigurationArn: required, httpQuery, pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$}; errors [CallRateLimitExceededException 429, ClientException 400, ForbiddenException 403, InvalidRequestException 400, ServiceException 500, ServiceUnavailableException 503]. ResourceNotFoundException is bound to neither this operation nor the structurally identical GetImagePipeline, so the not-found message text is recorded behavior only.

Source corroboration: services/service-com-amazonaws-imagebuilder-imagebuilder/src/ops/get_distribution_configuration.rs:205-207 calls crate::state::resource_arn_not_found_message unconditionally in the not-found branch, which is exactly the bare-ARN sentence observed.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay wire corpus simparity-wire-aws-v1; re-replay fixture imagebuilder-distribution-config-multi-region and inspect step teardown#6.
2. Isolate the refusal directly: imagebuilder.CreateDistributionConfiguration(name=<n>, distributions=[{region: <r>, ...}]) across more than one Region to obtain a distributionConfigurationArn, then imagebuilder.DeleteDistributionConfiguration(distributionConfigurationArn=<arn>).
3. Call imagebuilder.GetDistributionConfiguration(distributionConfigurationArn=<arn>) — an ARN the Region now holds nothing under.
   Expected: HTTP 404, code ResourceNotFoundException, message "The following required resource 'DistributionConfiguration' cannot be found: '<arn>'."
   Observed: HTTP 404, code ResourceNotFoundException, message "The resource ARN '<arn>' was not found."
4. BEFORE changing the shared formatter, read open issue 20261225T014942Z (which records the OPPOSITE, bare-ARN requirement for this same operation from two behavioral checks) together with 20261225T004945Z and 20261201T123631Z (same requirement as this issue, other replay keys). A single unconditional template cannot satisfy both sets; reconcile per call site or escalate the corpus conflict instead of flipping the helper again.
5. Re-replay fixture imagebuilder-distribution-config-multi-region step teardown#6 and confirm it passes, then re-replay the behavioral checks named in step 4 to confirm the reconciliation holds both ways.
