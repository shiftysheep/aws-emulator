Issue-Source: trace-sweep-divergence
Issue-Trace: datasync-azure-blob-location-update
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datasync-azure-blob-location-update
Issue-Shape-Id: com.amazonaws.datasync#FmrsService
Issue-Key: datasync|DescribeLocationAzureBlob|2xx->2xx|$.ManagedSecretConfig.SecretArn
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService
Issue-Commit: 8628b5353ec2d7614ee19799ddf4446edcda75b8

# DataSync DescribeLocationAzureBlob returns a non-conforming ManagedSecretConfig.SecretArn after a location update

> _Note: this issue was identified against the code base at commit `8628b5353ec2d7614ee19799ddf4446edcda75b8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLocationAzureBlob

## Description
Cause 1 of 1 — DescribeLocationAzureBlob read-back after an Azure Blob location update (fixture datasync-azure-blob-location-update, step task#3).
AWS: Smithy: DescribeLocationAzureBlob returns ManagedSecretConfig, a structure whose single member SecretArn targets SecretArn with @length min 0 max 2048 and @pattern ^(arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):secretsmanager:[a-z\-0-9]+:[0-9]{12}:secret:.*|)$ — note the alternation permits the EMPTY string, so an absent managed secret is expressible as "". Beyond that the model states nothing about the managed secret's name or lifetime, so this is recorded behavior only: the recording captures this slot as a shaped, per-run value (rendered '<shaped-not-asserted>'), i.e. the exact ARN is environment-specific but its shape is part of the contract, and the DataSync-managed secret belongs to the location — it is minted once when DataSync takes over the credential and the same ARN is read back on every subsequent Describe, including after an UpdateLocationAzureBlob.
Emulator: HTTP 200, so the operation is wired up, but $.ManagedSecretConfig.SecretArn comes back as a value that does not satisfy the recording's shape for that slot — 'arn:aws:secretsmanager:us-west-2:000000000000:secret:datasync!019f0663-4998-5ca7-839a-589b0a3ab050-oae5GL' in this run. Hypothesis: the handler synthesises a managed-secret ARN at response-serialisation time from a freshly generated identifier rather than reading a managed secret recorded on the location's state at create/update time, so the shape (and the stability) of the value is whatever the generator produces rather than what DataSync records.
Why: a client that reads the managed secret ARN out of DescribeLocationAzureBlob and uses it against Secrets Manager — to inspect, tag, or key an access policy on the DataSync-managed credential — gets an ARN that does not name a secret the emulator's Secrets Manager holds, and one that need not be the same value the previous Describe of the same location returned, so change-detection and drift checks on the location flag a difference on every poll.
Fix: DescribeLocationAzureBlob's response serializer and the Azure Blob location state it reads — the managed secret ARN must be persisted on the location when the managed secret is created and echoed unchanged thereafter, not regenerated per read. Where the location has no DataSync-managed secret, the modeled empty-string form is the representable value.
Traces: datasync-azure-blob-location-update#task#3.

Not covered by any open issue: the open DataSync issues cover task read state, CloudFormation resource types, a CreateLocationFsxLustre stub and the transfer/list surface; none mentions ManagedSecretConfig or Azure Blob locations.

## Evidence
Fixture datasync-azure-blob-location-update, step task#3 (DescribeLocationAzureBlob, expected 200 / actual 200 — the divergence is in the body):
  $.ManagedSecretConfig.SecretArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:secretsmanager:us-west-2:000000000000:secret:datasync!019f0663-4998-5ca7-839a-589b0a3ab050-oae5GL')

All other asserted members of the response matched; this is the only diverging key in the cluster (affected_count 1).

Model grounding (services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json): DescribeLocationAzureBlob output members LocationArn, LocationUri, AuthenticationType, FederatedIdentity, BlobType, AccessTier, AgentArns, CreationTime, ManagedSecretConfig, CmkSecretConfig, CustomSecretConfig; ManagedSecretConfig.SecretArn -> SecretArn @length 0..2048 @pattern ^(arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):secretsmanager:[a-z\-0-9]+:[0-9]{12}:secret:.*|)$.

The region us-west-2, account 000000000000, the uuid 019f0663-4998-5ca7-839a-589b0a3ab050 and the suffix oae5GL are this run's generated values, not requirements; the requirement is that the slot carries the location's own persisted DataSync-managed secret ARN in AWS's shape (or the modeled empty value when there is none).

## Steps to Reproduce
1. Boot the emulator and point a DataSync client at it.
2. Create an Azure Blob location whose credential DataSync manages (CreateLocationAzureBlob), then update it (UpdateLocationAzureBlob) as fixture datasync-azure-blob-location-update does.
3. Call DescribeLocationAzureBlob on that LocationArn and read $.ManagedSecretConfig.SecretArn. Observe an ARN synthesised at read time rather than the location's persisted managed-secret ARN; the value does not satisfy the recorded shape for that slot.
4. Call DescribeLocationAzureBlob again and compare the two SecretArn values to confirm the value is not stable per location.
5. Equivalent: replay fixture datasync-azure-blob-location-update, step task#3.
