Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-api-key-provider-bounds-and-ready
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-api-key-provider-bounds-and-ready credentialbroker-control-provider-names-type-and-pool-updates
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->2xx|$.providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 7d142652c65ff666f1aace7f715a2920c55f414e

# credentialbroker-control: CreateCredentialProvider's managed API-key secret name still diverges from the recorded shape

> _Note: this issue was identified against the code base at commit `7d142652c65ff666f1aace7f715a2920c55f414e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCredentialProvider

## Description
ONE net-new root cause in the CredentialBroker Control emulator (crate services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane, com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane, restJson1, sdkId 'CredentialBroker Control'), grounded in the only unowned mismatch cluster of the simparity-wire-aws-v1 wire corpus. This is a SUCCESS-path (HTTP 202) projection defect, not a refusal defect: the status, the body shape and every other member match; only the reported name of the service-managed Secrets Manager secret inside providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn diverges.

Related issues that do NOT cover this cluster: the replay report attributes this failure to no open issue (owned_by is empty, stub_path is empty). The RESOLVED issue 20261222T151119Z-credentialbroker-control-managed-api-key-secret-arn-carries.md described the SAME field and the same divergence_key and attributed it solely to an extra 8-hex 'discriminator' token; that token has since been removed from the code (managed_secret_name no longer appends it), yet the cluster still diverges with the identical divergence_key, so that resolved issue does not cover what remains. The open issue 20261219T171417Z-credentialbroker-control-2-net-new-causes-a-pool.md is behavioral (pool-delete conflict, resourceArn length message) and touches no provider configuration projection.

=== Cause 1 of 1: the MANAGED API-key secret's name, as reported in apiKeySecretArn, does not match the name shape the recording asserts ===

AWS: Smithy (services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json): CreateCredentialProvider is POST /CreateCredentialProvider with success status 202; its output member providerConfiguration targets the union CredentialProviderConfigurationOutput, whose apiKeyConfiguration member targets ApiKeyCredentialProviderConfigurationOutput -> ApiKeySecretOutput. ApiKeySecretOutput$apiKeySecretArn is @required and targets SecretArn, @pattern ^arn:(aws|aws-us-gov|aws-cn|aws-iso|aws-iso-b|aws-iso-e|aws-iso-f|aws-eusc):secretsmanager:[a-zA-Z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$, documented as 'The Amazon Resource Name (ARN) of the AWS Secrets Manager secret holding the API key. Returned instead of the key itself, so reads never expose the value.'; apiKeySecretSource = MANAGED is documented as 'one the service created and owns'. ApiKeySecretInput is documented as 'give the key value and let the service store it in a secret it owns ... reads return only the ARN of the secret, never the key.' The service's awsService.arnNamespace is 'credentialbroker'. The model constrains the ARN's PREFIX only and says NOTHING about the layout of the secret NAME after ':secret:', so for the name this is recorded behavior only: the corpus asserts this member as a SHAPE rather than a literal ('<shaped-not-asserted>', because a Secrets Manager secret name ends in a per-run token), and the emulator's value fails that shape. The recorded response's status is 202 and the rest of its body matches, so the requirement at issue is exclusively the composition of the secret name: which fixed literals it contains (the service-owned-secret namespace prefix and its '!' separator, the purpose segment, the '/' separators) and which parts are variable (taken from the request and from the service's own state: the parent pool, the provider, and Secrets Manager's own trailing token).

Emulator: it composes the name itself as '<arnNamespace>!<poolId>/<purpose>/<providerName>' (crate::state::managed_secrets::managed_secret_name) and hands it to Secrets Manager's CreateSecret, which appends its own six-character token, so the reported value has the form arn:aws:secretsmanager:<region>:<account>:secret:credentialbroker!<poolId>/apikey/<providerName>-<6 chars>. The replay reports that value as a value_mismatch against the asserted shape. Since the previously-filed extra discriminator token is gone, the parts of the name still chosen by this emulator are the only candidates left: the namespace prefix spelling, the '!' separator, the parent-pool segment, the literal spelling of the purpose segment ('apikey'), and whether the final resource segment is the provider's NAME (ProviderName, ^[a-zA-Z0-9_.-]{1,128}$) or its ID (CredentialProviderId, ^[a-z0-9]{1,64}$).
Hypothesis: AWS names this secret from a different composition of those same parts — most plausibly a different purpose-segment spelling and/or the provider's id rather than its name — but neither the model nor this replay line states which, so the fixer must re-derive the template from the recorded step itself (the shape the corpus asserts for this member) rather than from this paragraph. What IS established by the replay is that the current composition is not AWS's.

Why: apiKeySecretArn is the only handle a client is ever given to the key material, because the key value is never returned — a client that needs it reads the provider and then calls Secrets Manager. Clients and infrastructure code routinely derive or assert the secret NAME from the resource instead of round-tripping the ARN: an IAM or resource policy written against the service-owned name form (<service>!<path>), an ownership/tag audit that reconstructs the expected name from the parent pool, the purpose and the provider, or a test asserting the reported secret belongs to this provider. Against this emulator all of those see a name AWS never mints, so they fail to match or fail to authorize, and the failure is attributed to the client's policy rather than to the emulator.

Fix: the managed-secret naming in this crate's state layer — the single composition point crate::state::managed_secrets::managed_secret_name, which also feeds the 'clientsecret' and 'exchangeclientsecret' purposes, reached from the CreateCredentialProvider handler through crate::state::provider_configuration::resolve. The ARN itself is correctly whatever Secrets Manager answered with (managed_secrets::reported_arn), so nothing in the ARN assembly or the serializer needs to change: only the name the service asks Secrets Manager to create. Because the name is recorded on the provider at create time, every later read of the same provider reports it too, so correcting the composition fixes the create and the reads together.

Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#5 (representative), and the same cluster's credentialbroker-control-provider-names-type-and-pool-updates#setup#3 and credentialbroker-control-provider-names-type-and-pool-updates#task#13.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, 9 fixtures replayed, 131 steps, 128 passed, 3 mismatched, 0 errored, 0 blocked, score 97.7%, 1 divergence cluster. That single cluster has owned_by empty and stub_path empty, so it is attributed to no open issue.

Cluster divergence_key: service=credentialbroker-control|CreateCredentialProvider|status=202->202|keys=$.providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn
expected_status 202, actual_status 202 (status and the remainder of the body match).

Failing assertion, verbatim from the replay report:
  $.providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:secretsmanager:us-west-2:000000000000:secret:credentialbroker!cpp0000000000001/apikey/sim2real-probe-cbc-apikey-319f8627-ah1rfP')

The actual value decomposed against the emulator's own naming function (services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/state/managed_secrets.rs, managed_secret_name at lines 116-121: format!("{MANAGED_SECRET_PREFIX}{MANAGED_SECRET_NAMESPACE_SEPARATOR}{pool_id}/{purpose}/{provider_name}"), with MANAGED_SECRET_PREFIX = super::ARN_SERVICE at line 42, the '!' separator at line 53 and MANAGED_SECRET_API_KEY = "apikey" at line 56):
  'credentialbroker' + '!'  -- emulator-chosen fixed text (the service's arnNamespace)
  '<poolId>'                -- variable, from this service's state
  'apikey'                  -- emulator-chosen fixed text (the purpose segment)
  '<providerName>'          -- variable, the provider name as the request spelled it
  '-<6 chars>'              -- appended by the emulated Secrets Manager on CreateSecret
The region, the account, the pool id 'cpp0000000000001', the provider name 'sim2real-probe-cbc-apikey-319f8627' and the token 'ah1rfP' in the quoted value are THIS run's values filling the template's variable slots; they are not the requirement. The requirement is the template, and it is the template that the recorded shape rejects.

The value still satisfies SecretArn's modeled @pattern, so this is a name-layout divergence inside an otherwise well-formed ARN, not a malformed ARN — which is why the status and every other member pass while this one member mismatches.

Prior-fix note (why this is net-new rather than a re-file): the resolved issue 20261222T151119Z-credentialbroker-control-managed-api-key-secret-arn-carries.md recorded the same divergence_key with the actual value '...apikey/sim2real-probe-cbc-apikey-d7217570-d4304702-F34OsL' and blamed the 8-hex discriminator. managed_secret_name in the current checkout appends no discriminator (MANAGED_SECRET_DISCRIMINATOR_LEN is gone), and the current actual value carries exactly one trailing token after the provider name — yet the same three steps still mismatch on the same key. The remaining divergence therefore lies in the rest of the composition, not in that removed token.

Same cluster, same cause, 3 affected steps:
  credentialbroker-control-api-key-provider-bounds-and-ready#task#5
  credentialbroker-control-provider-names-type-and-pool-updates#setup#3
  credentialbroker-control-provider-names-type-and-pool-updates#task#13

## Steps to Reproduce
Replay the wire corpus simparity-wire-aws-v1 against the emulator (service credentialbroker-control), or reproduce by hand:
1. POST /CreateCredentialProviderPool with a unique name; poll GetCredentialProviderPool until status READY and note the pool's credentialProviderPoolId.
2. POST /CreateCredentialProvider against that pool with name = <providerName> and providerConfigurationInput = {"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "<any key inside the 65536-character bound>"}}}. The response is HTTP 202.
3. Read providerConfiguration.apiKeyConfiguration.apiKeySecretOutput of that 202: apiKeySecretSource is MANAGED and apiKeySecretArn names the secret the service created. Today the secret name after ':secret:' is 'credentialbroker!<poolId>/apikey/<providerName>' plus Secrets Manager's own six-character token; the corpus asserts a different name shape for this member, so the step mismatches while status and all other members match.
4. GetCredentialProvider for the same provider and confirm the same name is reported, since it is recorded on the provider at create time — a corrected composition must fix this read too.
5. Re-replay fixture credentialbroker-control-api-key-provider-bounds-and-ready step task#5 and fixture credentialbroker-control-provider-names-type-and-pool-updates steps setup#3 and task#13; all three must pass, since all three are the same cluster.
