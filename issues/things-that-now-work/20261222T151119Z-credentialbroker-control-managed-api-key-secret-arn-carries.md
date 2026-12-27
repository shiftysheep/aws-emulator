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
Issue-Commit: 43abe768c1c4d420a78eae5bbf37fc7a71cbcf34

# credentialbroker-control: managed API-key secret ARN carries an extra service-minted discriminator segment

> _Note: this issue was identified against the code base at commit `43abe768c1c4d420a78eae5bbf37fc7a71cbcf34`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCredentialProvider

## Description
ONE net-new root cause in the CredentialBroker Control emulator (crate services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane, AWSTesseraControlPlane, restJson1), grounded in a mismatch cluster of the simparity-wire-aws-v1 corpus. This is a SUCCESS-path (HTTP 202) projection defect, not a refusal defect: the status, the shape of the response and every other member match; only the reported Secrets Manager ARN of the service-managed API-key secret has a name the service never mints.

Related open issues that do NOT cover this cluster (the replay report attributes this failure to no open issue — its owned_by is empty, and none of these carries this fixture#step): 20261217T105943Z-credentialbroker-control-pool-creates-omit-the-default-encryption.md covers pool-level encryptionConfiguration and timestamp precision on POOL projections; 20261222T005648Z-credentialbroker-control-update-and-pool-list-projections-mint.md covers timestamps and encryptionConfiguration on update/pool-list projections; neither touches providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.

=== Cause 1 of 1: CreateCredentialProvider reports an apiKeySecretArn whose secret name has an extra service-minted discriminator between the provider name and Secrets Manager's own suffix ===

AWS: Smithy (com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json): CreateCredentialProvider is POST /CreateCredentialProvider with success status 202; its output member providerConfiguration targets the CredentialProviderConfigurationOutput union, whose apiKeyConfiguration member targets ApiKeyCredentialProviderConfigurationOutput -> ApiKeySecretOutput. ApiKeySecretOutput$apiKeySecretArn is @required and targets SecretArn, pattern ^arn:(aws|aws-us-gov|aws-cn|aws-iso|aws-iso-b|aws-iso-e|aws-iso-f|aws-eusc):secretsmanager:[a-zA-Z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$, documented as "The Amazon Resource Name (ARN) of the AWS Secrets Manager secret holding the API key. Returned instead of the key itself", with apiKeySecretSource = MANAGED meaning "one the service created and owns". The model constrains the ARN's prefix but says nothing about the layout of the secret NAME after `:secret:`, so for the name itself this is recorded behavior only. The recorded response asserts that name as a SHAPE (the corpus marks the field '<shaped-not-asserted>' because the random tail is per-run): a service-owned secret name of the form <arnNamespace>!<poolId>/apikey/<providerName> with exactly ONE trailing dash-separated token appended to it — the six characters Secrets Manager itself appends when it creates a secret. The fixed parts of that template are the literal service namespace prefix, the '!' separator AWS uses for a secret a service owns, the literal purpose segment 'apikey' and the '/' separators; the variable parts are the parent pool's id, the provider's name as the request spelled it, and Secrets Manager's own six-character suffix. The emulator's value fails that shape.

Emulator: the response is 202 and every other member matches, but apiKeySecretArn names a secret with TWO trailing dash-separated tokens: the service's own eight-hex-character discriminator AND Secrets Manager's six-character suffix, i.e. <arnNamespace>!<poolId>/apikey/<providerName>-<8 hex>-<6 chars>. This is deliberate in the code and documented there as such: crate::state::managed_secrets::MANAGED_SECRET_DISCRIMINATOR_LEN = 8 and managed_secret_name() format the name as "{prefix}!{pool_id}/{purpose}/{provider_name}-{discriminator}", with the comment "the name carries TWO values after the provider's own". Secrets Manager then appends its own suffix on CreateSecret, producing the third token. The discriminator is minted per provider by store.mint_managed_secret_discriminator() in the CreateCredentialProvider handler and recorded on the provider, so every subsequent read of the same provider reports the same over-long name.

Why: apiKeySecretArn is the only handle a client is given to the key material — the key value is never returned, so a client that needs it reads the provider and then calls Secrets Manager. Clients and infrastructure code routinely derive or assert the secret NAME from the resource rather than round-tripping the ARN: an IAM policy or a resource policy written against the service-owned name pattern (Secrets Manager's own documented service-owned form is <service>!<path>, and the extra token lengthens the path), a tag/ownership audit that reconstructs the expected name from the pool id, provider name and purpose, or a test asserting the reported secret belongs to this provider. All of those see a name AWS never produces and either fail to match or fail to authorize. The per-provider discriminator also makes two providers that AWS would name identically carry different secret paths, so name-derived policy is not stable across recreate.

Hypothesis: the discriminator exists so that two providers created under the same name in the same pool get distinct secret names (the code comment says exactly that). On AWS that collision is already handled by Secrets Manager's own six-character suffix and by the fact that a provider name is unique within its pool while the provider lives, so no second discriminator is needed.

Fix: the managed-secret naming in this crate's state layer — crate::state::managed_secrets::managed_secret_name (services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/state/managed_secrets.rs, lines 116-126, with MANAGED_SECRET_DISCRIMINATOR_LEN at line 59) and the discriminator it is fed from the CreateCredentialProvider handler (src/ops/create_credential_provider.rs, lines 188-197, carried on as PoolContext::secret_discriminator and stored as NewProvider::managed_secret_discriminator at line 221). Name the secret from the resource alone — namespace prefix, pool id, purpose segment and provider name — and let Secrets Manager's own suffix be the only per-secret token, so the reported apiKeySecretArn and every later read of the same provider carry a name of AWS's shape. The same naming feeds the OAuth clientsecret and exchangeclientsecret purposes, so the change is one place.

Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#5 (representative), and the same cluster's credentialbroker-control-provider-names-type-and-pool-updates#setup#3 and credentialbroker-control-provider-names-type-and-pool-updates#task#13.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 9 fixtures replayed, 131 steps, 104 passed, 27 mismatched, score 79.4%, 13 divergence clusters. Twelve of the thirteen clusters are attributed to open issues (owned_by non-empty); this cluster is the only one with no owner.

Cluster divergence_key: service=credentialbroker-control|CreateCredentialProvider|status=202->202|keys=$.providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn
expected_status 202, actual_status 202 (the status and the rest of the body match).

Failing assertion, verbatim from the replay report:
  $.providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:secretsmanager:us-west-2:000000000000:secret:credentialbroker!cpp0000000000001/apikey/sim2real-probe-cbc-apikey-d7217570-d4304702-F34OsL')

Reading the actual value against the emulator's own naming function (managed_secret_name = "{MANAGED_SECRET_PREFIX}!{pool_id}/{purpose}/{provider_name}-{discriminator}"):
  namespace prefix 'credentialbroker' + '!'  -- fixed text, matches AWS
  pool id          'cpp0000000000001'        -- variable, from state
  purpose          'apikey'                  -- fixed text, matches AWS
  provider name    'sim2real-probe-cbc-apikey-d7217570' -- variable, from the request
  '-d4304702'                                -- EXTRA: the emulator's own 8-hex discriminator, which AWS does not emit
  '-F34OsL'                                  -- Secrets Manager's own 6-character suffix, which AWS does emit

The recorded shape has exactly one trailing token after the provider name; the emulator's has two. The ARN still satisfies SecretArn's modeled pattern, so this is a name-layout divergence inside an otherwise well-formed ARN rather than a malformed ARN.

The region us-west-2, the account 000000000000, the pool id cpp0000000000001, the provider name sim2real-probe-cbc-apikey-d7217570, the hex 'd4304702' and the suffix 'F34OsL' above are this run's values filling the template's variable slots. The requirement is the TEMPLATE -- namespace!poolId/apikey/providerName plus Secrets Manager's single six-character suffix -- not those characters.

Same cluster, same cause, 3 affected steps:
  credentialbroker-control-api-key-provider-bounds-and-ready#task#5
  credentialbroker-control-provider-names-type-and-pool-updates#setup#3
  credentialbroker-control-provider-names-type-and-pool-updates#task#13

## Steps to Reproduce
Replay the wire corpus simparity-wire-aws-v1 against the emulator (service credentialbroker-control), or reproduce by hand:
1. POST /CreateCredentialProviderPool and poll GetCredentialProviderPool until the pool reports status READY. Note the pool's id.
2. POST /CreateCredentialProvider against that pool with name = <providerName> and providerConfigurationInput = {"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "<any key within the 65536-character bound>"}}}.
3. Read providerConfiguration.apiKeyConfiguration.apiKeySecretOutput of the 202 response. apiKeySecretSource must be MANAGED, and apiKeySecretArn must name a secret whose name is exactly "credentialbroker!<poolId>/apikey/<providerName>" followed by ONE dash and Secrets Manager's own six-character suffix. Today it carries a second dash-separated token -- eight lower-case hex characters minted by the service -- between <providerName> and that suffix.
4. GetCredentialProvider for the same provider and confirm the same (corrected) ARN is reported, since the name is recorded on the provider at create time.
5. Re-replay fixture credentialbroker-control-api-key-provider-bounds-and-ready step task#5 and fixture credentialbroker-control-provider-names-type-and-pool-updates steps setup#3 and task#13 and confirm all three pass.
