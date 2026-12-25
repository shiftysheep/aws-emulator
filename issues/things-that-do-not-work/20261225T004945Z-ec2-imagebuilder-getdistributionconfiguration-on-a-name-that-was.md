Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected
Issue-Key: ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected|run#16|AssertionError|assert message == ("The following required resource 'DistributionConfiguration' cannot be"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b

# ec2__imagebuilder: GetDistributionConfiguration on a name that was never stored answers the bare-ARN not-found text where this check requires AWS's resource-labelled template

> _Note: this issue was identified against the code base at commit `0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
ONE net-new root cause (Cause 1 of 1) observed on behavioral corpus simparity-behavioral-aws-v1 under the suite heading `### ec2__imagebuilder`. The failing check was not marked "ALREADY FILED" (no unimplemented scaffold stub blocks it) and was not marked "OWNED by" an open issue, so nothing already filed carries its replay key.

RELATED OPEN ISSUES, named up front so the fixer reconciles rather than flips the wording a further time. Open issue 20261201T123631Z-ec2-iam-imagebuilder-distribution-configuration-not-found-refusal.md records the SAME requirement (the resource-labelled template for a distribution configuration) but carries only the ec2__iam__imagebuilder check ids ibp-delete-resources-referenced-by-a-pipeline-rejected and ibp-e2e-ec2-image-builder-pipeline-lifecycle, so it does not carry the check id below. Open issues 20261219T195451Z-imagebuilder-reopens-distribution-configuration-not-found-refusal-serves-the.md and 20261220T094001Z-imagebuilder-multi-region-distribution-configuration-teardown-read-serves.md record it from the `imagebuilder` headings. Resolved issues 20261219T041118Z, 20261206T102800Z and 20261125T084656Z asserted the OPPOSITE (bare-ARN) wording for this very operation, and that wording has now been flipped globally several times — so do NOT flip a single shared formatter again: this check and 20261201T123631Z both require the labelled template from a call whose ARN names a distribution configuration, while the recorded bare-ARN wording belongs to other call sites (e.g. GetInfrastructureConfiguration), which pins the distinction to the call site, not to a global switch.

=== Cause 1 of 1: the not-found refusal for a distribution-configuration ARN uses "The resource ARN '<arn>' was not found." instead of "The following required resource 'DistributionConfiguration' cannot be found: '<arn>'." ===
Failing check: ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected

AWS: recorded behavior only for the message text. Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): GetDistributionConfiguration is GET /GetDistributionConfiguration (success 200) with required httpQuery member distributionConfigurationArn (@pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$); ResourceNotFoundException is NOT bound to this operation in the model, so the model states nothing about this refusal and the requirement comes from the recording. The recording requires error code ResourceNotFoundException with the message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." — fixed text "The following required resource '", the resource label DistributionConfiguration, "' cannot be found: '" and "'."; the only variable part is the ARN echoed from the request. The partition, region, 12-digit account id and the lower-cased configuration name inside that ARN are per-run values filling the template, not part of the requirement.

Emulator: the error code is correct (ResourceNotFoundException) and the preceding EC2-relayed refusal in the same check is correct too (CreateDistributionConfiguration naming a deleted launch template is refused InvalidLaunchTemplateId.NotFound with "The specified launch template, with template ID <lt-id>, does not exist."). Only the message of the distribution-configuration read diverges: the emulator serves the bare-ARN template, "The resource ARN '<distributionConfigurationArn>' was not found."

Why: an HTTP status, an error code and an error message are requirements. A client, deployment tool or operator that matches AWS's fixed not-found text — or that tells "a required reference is missing" apart from a plain read miss by that wording — sees a mismatch on an otherwise correct refusal, and text produced against the emulator is not portable back to real AWS. The check aborts on this assertion, so everything it grades afterwards (the control create naming a live launch template, the stored launchTemplateConfigurations reading back exactly that template, and the name appearing in ListDistributionConfigurations) is never exercised.

Fix: the not-found branch of the GetDistributionConfiguration handler in the imagebuilder service crate and the shared not-found message formatter it calls — selecting the template per call site, so this requirement and the contradicting recordings named above can both hold. File and line citations belong under Traces, not a patch.

Traces: ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected (AssertionError at check line 180, the read of the never-stored distribution-configuration ARN; the code assertion one line earlier passes).

## Evidence
One replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 2377/3271 passed (72.7%), 699 mismatched, 195 errored, 0 skipped, 0 unloadable; bootstrap_signal false. The heading `### ec2__imagebuilder` lists exactly one failure, the one below, and it is marked neither ALREADY FILED nor OWNED — so these services answer and this is a fidelity divergence, not a bootstrap gap.

[mismatch] ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected
  AssertionError: reading the refused name answered message "The resource ARN 'arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-xsvc-dist-5a738155c9f9' was not found."
  assert message == ("The following required resource 'DistributionConfiguration' cannot be" f" found: '{never_stored}'.")

  Expected: ('ResourceNotFoundException', "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'.")
  Actual:   ('ResourceNotFoundException', "The resource ARN '<distributionConfigurationArn>' was not found.")
  The status and error code are correct; only the message text diverges. In both templates the ARN echoed from the request is the only variable part — the region us-west-2, the account id 000000000000 and the generated name sim2real-xsvc-dist-5a738155c9f9 in the raw output are per-run values and are not part of the requirement.
  Assertions in the same check that PASS before this one, and bound the cause: CreateDistributionConfiguration naming a launch template deleted in EC2 is refused with code InvalidLaunchTemplateId.NotFound and message "The specified launch template, with template ID <lt-id>, does not exist." — so the EC2 relay is right and the defect is confined to the distribution-configuration not-found wording.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Create two EC2 launch templates (LaunchTemplateData {InstanceType: t3.micro}); delete the second and poll DescribeLaunchTemplates by launch-template-name until it is gone.
3. Call imagebuilder CreateDistributionConfiguration with a fresh name and distributions=[{region, s3ExportConfiguration {roleName, diskImageFormat RAW, s3Bucket}, launchTemplateConfigurations [{launchTemplateId: the DELETED template}]}].
   Expected: refused with code InvalidLaunchTemplateId.NotFound and message "The specified launch template, with template ID <lt-id>, does not exist." (this already matches).
4. Call GetDistributionConfiguration with distributionConfigurationArn = arn:<partition>:imagebuilder:<region>:<account>:distribution-configuration/<that name lower-cased> — an ARN nothing was ever stored under.
   Expected (this recording): code ResourceNotFoundException and message "The following required resource 'DistributionConfiguration' cannot be found: '<that ARN>'."
   Observed: code ResourceNotFoundException and message "The resource ARN '<that ARN>' was not found."
5. Before changing anything, reconcile with open issues 20261201T123631Z, 20261219T195451Z and 20261220T094001Z (same requirement, other replay keys) and with resolved issues 20261219T041118Z / 20261206T102800Z / 20261125T084656Z (opposite wording for this operation): select the template per call site rather than flipping one shared formatter again.
6. Re-replay ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected, and re-replay the checks named by the issues above to confirm the reconciliation holds both ways.
