Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.amazon-managed-retention-storage-with-configuration-rejected bedrock.customer-managed-retention-storage-without-configuration-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.amazon-managed-retention-storage-with-configuration-rejected|run#12|AssertionError|assert got == (
Issue-Key: bedrock.customer-managed-retention-storage-without-configuration-rejected|run#9|AssertionError|assert got == missing, f"a customer_managed write with no storageConfiguration gave {got!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: a797f995f9c4d913f538f9ccc38e91d51b428ad6

# bedrock: PutProjectDataRetentionStorage destination/configuration ValidationException messages are worded differently from AWS (2 causes)

> _Note: this issue was identified against the code base at commit `a797f995f9c4d913f538f9ccc38e91d51b428ad6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProjectDataRetentionStorage

## Description
Two net-new root causes on the Bedrock control plane's project data-retention-storage write. Both are refusals with the CORRECT error class and status (400 ValidationException) whose MESSAGE text diverges from AWS, so each is a separate sentence a fixer must correct; a fixer must close both before submitting.

Related but NOT covering these: open issue 20261223T143902Z-bedrock-5-net-new-causes-archived-project-scope.md describes the same two sentences under its Cause 5, but it is keyed on the checks bedrock.default-project-retention-storage-rejected and bedrock.retention-storage-destination-mismatch-outranks-archived-project only; this replay reports the two checks below as unowned, so they are filed here with their own replay keys. Closing that issue without re-replaying these two checks leaves them failing.

=== Cause 1 of 2: the amazon_managed-with-storageConfiguration refusal sentence ===
Failing check: bedrock.amazon-managed-retention-storage-with-configuration-rejected
AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) binds PutProjectDataRetentionStorage to PUT /v1/projects/{projectIdentifier}/data_retention/storage/{modelProvider} with storageDestination (@required, DataRetentionStorageDestination enum) and an optional storageConfiguration (DataRetentionStorageConfiguration), and models ValidationException with httpError 400. The model states no cross-member rule, so the sentence is recorded behavior only: a write naming storageDestination=amazon_managed that ALSO carries a storageConfiguration is refused 400 ValidationException with the message "storageConfiguration must not be provided when storageDestination is amazon_managed." Every word of that sentence is fixed text: the only names in it are the modelled member names (storageConfiguration, storageDestination) and the modelled enum value (amazon_managed); no bucket ARN, key ARN, account id or project id from the request appears in it.
Emulator: refuses the same call with 400 ValidationException but the message reads "You must not provide a storage configuration when the storage destination is amazon_managed." — a paraphrase of the rule in prose instead of AWS's sentence naming the modelled members.
Why: the message is part of the contract a client sees. Code (and SDK-level assertions, retry/branching logic and operator-facing surfaces) that matches on AWS's sentence does not match the emulator's, so a check that holds in production fails against the emulator and vice versa. The class and status are right, so nothing else signals the divergence.
Fix: the message constant in PutProjectDataRetentionStorage's destination/configuration consistency validation, in the bedrock control-plane crate's retention-storage validation module. The surrounding behavior is already correct and must stay: the refusal leaves the provider's storage unset (a following GetProjectDataRetentionStorage answers ResourceNotFoundException "No retention storage configuration exists for this scope and provider."), and the same amazon_managed write WITHOUT a storageConfiguration still passes validation.
Traces: bedrock.amazon-managed-retention-storage-with-configuration-rejected.

=== Cause 2 of 2: the customer_managed-without-storageConfiguration refusal sentence ===
Failing check: bedrock.customer-managed-retention-storage-without-configuration-rejected
AWS: same operation and same modelled errors as Cause 1 (ValidationException, httpError 400); recorded behavior only for the rule. A write naming storageDestination=customer_managed with NO storageConfiguration is refused 400 ValidationException with the message "storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when storageDestination is customer_managed." The whole sentence is fixed text naming modelled member names (storageConfiguration, s3BucketArn, kmsKeyArn, s3BucketOwner, storageDestination) and the modelled enum value customer_managed; it carries no value from the request.
Emulator: refuses with 400 ValidationException and the message "You must provide a storage configuration when the storage destination is customer_managed." — again a prose paraphrase, and it additionally drops the three member names AWS enumerates, which are the only part of the message that tells a caller WHAT to supply.
Why: same contract loss as Cause 1, plus a caller that reads the emulator's sentence is not told which members of storageConfiguration are required, so the remediation AWS's message hands it is lost.
Fix: the second message constant in the same destination/configuration consistency validation. It is a distinct cause from Cause 1 because it is a distinct sentence on a distinct branch: correcting only the amazon_managed wording leaves this one diverging. The surrounding behavior must stay as it is: the refusal leaves the provider's storage unset, DeleteProjectDataRetentionStorage on a never-set provider answers 200 with an empty body, and the same customer_managed write carrying s3BucketArn, kmsKeyArn and s3BucketOwner is not refused for a missing configuration.
Traces: bedrock.customer-managed-retention-storage-without-configuration-rejected.

## Evidence
Cause 1 — bedrock.amazon-managed-retention-storage-with-configuration-rejected
  Request: PutProjectDataRetentionStorage(projectIdentifier=<project arn>, modelProvider="openai", storageDestination="amazon_managed", storageConfiguration={kmsKeyArn, s3BucketArn, s3BucketOwner})
  Expected: ('ValidationException', 'storageConfiguration must not be provided when storageDestination is amazon_managed.')
  Actual:   ('ValidationException', 'You must not provide a storage configuration when the storage destination is amazon_managed.')
  Replay assertion: "AssertionError: an amazon_managed write carrying a bucket and key gave ('ValidationException', 'You must not provide a storage configuration when the storage destination is amazon_managed.')"
  Status and error code agree (400 / ValidationException); only the message text diverges. The bucket name, key uuid and account id in the request are per-run values and are NOT part of the required message.

Cause 2 — bedrock.customer-managed-retention-storage-without-configuration-rejected
  Request: PutProjectDataRetentionStorage(projectIdentifier=<proj_...>, modelProvider="anthropic", storageDestination="customer_managed") with no storageConfiguration
  Expected: ('ValidationException', 'storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when storageDestination is customer_managed.')
  Actual:   ('ValidationException', 'You must provide a storage configuration when the storage destination is customer_managed.')
  Replay assertion: "AssertionError: a customer_managed write with no storageConfiguration gave ('ValidationException', 'You must provide a storage configuration when the storage destination is customer_managed.')"

Both checks reached the refusal (no stub, no NotImplemented, no 5xx), and both passed every earlier step — CreateProject, DeleteProjectDataRetentionStorage (200, empty body) and the unset read refusing ResourceNotFoundException with 'No retention storage configuration exists for this scope and provider.' — so the only divergence each check reports is the sentence.

## Steps to Reproduce
Cause 1 (amazon_managed carrying a storageConfiguration):
  1. CreateProject(name=<unique>, tags=[{key:sim2real, value:...}]) -> note `id` (proj_<20 chars>) and `arn`.
  2. DeleteProjectDataRetentionStorage(projectIdentifier=<id>, modelProvider="openai") -> 200, body {}.
  3. GetProjectDataRetentionStorage(projectIdentifier=<id>, modelProvider="openai") -> ResourceNotFoundException 'No retention storage configuration exists for this scope and provider.'
  4. PutProjectDataRetentionStorage(projectIdentifier=<arn>, modelProvider="openai", storageDestination="amazon_managed", storageConfiguration={kmsKeyArn:<any kms key arn>, s3BucketArn:<any bucket arn>, s3BucketOwner:<account>}).
     Expected 400 ValidationException 'storageConfiguration must not be provided when storageDestination is amazon_managed.'; the emulator answers 400 ValidationException 'You must not provide a storage configuration when the storage destination is amazon_managed.'
  5. GetProjectDataRetentionStorage(projectIdentifier=<id>, modelProvider="openai") must still answer the same ResourceNotFoundException as step 3.
  6. PutProjectDataRetentionStorage(projectIdentifier=<arn>, modelProvider="openai", storageDestination="amazon_managed") with NO storageConfiguration must not fail validation.

Cause 2 (customer_managed with no storageConfiguration):
  1. CreateProject(name=<unique>) -> note `id` and `arn`.
  2. GetProjectDataRetentionStorage(projectIdentifier=<arn>, modelProvider="anthropic") -> ResourceNotFoundException 'No retention storage configuration exists for this scope and provider.'
  3. PutProjectDataRetentionStorage(projectIdentifier=<id>, modelProvider="anthropic", storageDestination="customer_managed") with no storageConfiguration.
     Expected 400 ValidationException 'storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when storageDestination is customer_managed.'; the emulator answers 400 ValidationException 'You must provide a storage configuration when the storage destination is customer_managed.'
  4. Re-read the provider's storage -> unchanged ResourceNotFoundException; DeleteProjectDataRetentionStorage on the never-set provider -> 200 {}.
  5. The same write carrying storageConfiguration={s3BucketArn, kmsKeyArn, s3BucketOwner} must not be refused as missing the configuration.
