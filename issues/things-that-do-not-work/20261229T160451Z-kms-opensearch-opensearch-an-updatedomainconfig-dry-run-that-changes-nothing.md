Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__opensearch.disable-encryption-at-rest-on-customer-key-domain-rejected
Issue-Key: kms__opensearch.disable-encryption-at-rest-on-customer-key-domain-rejected|run#24|AssertionError|assert deployment == "None", f"a dry run keeping the key named deployment {deployment!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# opensearch: an UpdateDomainConfig dry run that changes nothing reports DeploymentType 'Blue/Green' instead of 'None'

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDomainConfig

## Description
Cause 1 of 1: a Basic dry run that re-sends the domain's current EncryptionAtRestOptions is classified as a blue/green deployment.
AWS: recorded behavior only — UpdateDomainConfig with DryRun=true and DryRunMode="Basic" whose options are identical to the domain's current configuration (Enabled true with the same KmsKeyId) answers with DryRunResults.DeploymentType "None", meaning the change would be a no-op; a value such as "Blue/Green" means the update would recreate the domain's nodes.
Emulator: DryRunResults.DeploymentType is 'Blue/Green' for the unchanged configuration.
Why: DeploymentType is exactly what the dry run exists to tell a client — operators gate maintenance windows on whether an update is a no-op, a dynamic update or a blue/green rollout. Reporting Blue/Green for a no-op makes every re-apply (Terraform/CDK drift checks) look like a disruptive change.
Fix: the UpdateDomainConfig handler's dry-run classification (compare the requested options against the stored configuration and report None when nothing changes).
Traces: kms__opensearch.disable-encryption-at-rest-on-customer-key-domain-rejected

## Evidence
Expected: DryRunResults.DeploymentType == 'None' for a dry run that re-sends the current {'Enabled': True, 'KmsKeyId': '<key arn>'}.
Actual: 'Blue/Green' — AssertionError: a dry run keeping the key named deployment 'Blue/Green'.

## Steps to Reproduce
1. kms:CreateKey; opensearch:CreateDomain with EncryptionAtRestOptions {Enabled: true, KmsKeyId: <key arn>}; wait until the domain settles.
2. opensearch:UpdateDomainConfig with the identical EncryptionAtRestOptions, DryRun=true, DryRunMode='Basic'.
3. Read DryRunResults.DeploymentType — it is 'Blue/Green' instead of 'None'.
