Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__secretsmanager.api-key-credential-provider-managed-secret-rotates-in-place-and-retires bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-app-secret-referenced-not-copied bedrock-agentcore-control__secretsmanager.payment-credential-provider-managed-secrets-hold-values-and-retire-on-delete bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-private-key-not-p256-rejected
Issue-Key: bedrock-agentcore-control__secretsmanager.api-key-credential-provider-managed-secret-rotates-in-place-and-retires|run#13|AssertionError|assert desc.get("OwningService") == "bedrock-agentcore-identity", (
Issue-Key: bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-app-secret-referenced-not-copied|run#21|AssertionError|assert owner == _OWNER, f"the private-key secret's OwningService was {owner!r}, expected {_OWNER!r}"
Issue-Key: bedrock-agentcore-control__secretsmanager.payment-credential-provider-managed-secrets-hold-values-and-retire-on-delete|run#16|AssertionError|assert desc.get("OwningService") == _OWNER, (
Issue-Key: bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-private-key-not-p256-rejected|_code_and_message#14|AssertionError|raise AssertionError(f"expected a refusal, got a success: {resp!r}")
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# bedrock-agentcore-control: 2 causes — credential-provider managed secrets are not marked service-owned, and an EXTERNAL non-P-256 authorizationPrivateKey is accepted

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePaymentCredentialProvider

## Description
Two net-new root causes behind the four failing checks of the bedrock-agentcore-control__secretsmanager suite (none marked ALREADY FILED or OWNED). The open issue 20261109T123922Z-bedrock-agentcore-control-cloudformation-secretsmanager-aws-bedrockagentcore-apikeycredentialprovider.md covers the CloudFormation resource type only and does not cover either cause here; the fixed issues 20261107T023319Z / 20261107T030257Z covered OwningService on RDS-managed secrets, a different service's secrets.

Cause 1 of 2: a secret minted by a credential provider is not marked as owned by the identity service.
AWS: Smithy secretsmanager DescribeSecret output member OwningService — "The ID of the service that created this secret" (service-linked secrets). A secret the token vault mints for a credential provider (an API key provider's MANAGED apiKeySecretArn, a StripePrivy payment provider's MANAGED appSecretArn / authorizationPrivateKeyArn) is service-linked, so DescribeSecret on it reports OwningService "bedrock-agentcore-identity".
Emulator: the secret is created and holds the right value, but DescribeSecret omits OwningService entirely (the checks read None for the api-key secret, the payment app secret and the payment private-key secret).
Why: a client cannot tell a service-linked secret from a customer-owned one, so it cannot predict which secrets it may rename, rotate or delete itself, and tooling that branches on OwningService treats a vault-owned secret as its own.
Fix: the secret-minting path of the credential-provider handlers (CreateApiKeyCredentialProvider / CreatePaymentCredentialProvider) must stamp the owning service onto the created secret, and secretsmanager's DescribeSecret serializer must emit it.
Traces: bedrock-agentcore-control__secretsmanager.api-key-credential-provider-managed-secret-rotates-in-place-and-retires, bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-app-secret-referenced-not-copied, bedrock-agentcore-control__secretsmanager.payment-credential-provider-managed-secrets-hold-values-and-retire-on-delete.

Cause 2 of 2: CreatePaymentCredentialProvider never validates the EXTERNAL authorizationPrivateKey it is told to read from the caller's secret.
AWS: Smithy CreatePaymentCredentialProvider declares ValidationException (HTTP 400) and answers 201 only for an accepted create. With authorizationPrivateKeySource=EXTERNAL and authorizationPrivateKeyConfig={secretId, jsonKey}, the service reads that JSON key out of the secret at create time and, when the value is not a base64-encoded EC P-256 PKCS#8 private key, refuses with ValidationException and the message "Invalid authorizationPrivateKey format: Expected base64-encoded EC P-256 private key" (fixed text; it carries no request-specific value), creating nothing — a following GetPaymentCredentialProvider for that name is ResourceNotFoundException "PaymentCredentialProvider not found".
Emulator: the identical call answers HTTP 201 and creates the provider, with providerConfigurationOutput.stripePrivyConfiguration.authorizationPrivateKeySource=EXTERNAL pointing at the secret whose named key holds a non-key string.
Why: a request AWS refuses is persisted, so a caller gets a provider that can never sign; the negative class is unobservable and the refused-create-leaves-nothing invariant is broken.
Fix: the CreatePaymentCredentialProvider handler's validation step — resolve the referenced secret's JSON key and decode it as a PKCS#8 EC P-256 key before any state is written.
Traces: bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-private-key-not-p256-rejected.

## Evidence
Cause 1: AssertionError: OwningService was None (api-key managed secret); "the private-key secret's OwningService was None, expected 'bedrock-agentcore-identity'"; "the app secret secret's OwningService was None, expected 'bedrock-agentcore-identity'". Expected DescribeSecret.OwningService == "bedrock-agentcore-identity".
Cause 2: AssertionError: expected a refusal, got a success: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'name': 'sim2real-xsvc-paykeybad-…', 'credentialProviderVendor': 'StripePrivy', 'providerConfigurationOutput': {'stripePrivyConfiguration': {... 'authorizationPrivateKeySource': 'EXTERNAL' ...}}} after the referenced secret's walletSigningKey key was set to the literal "not-a-signing-key". Expected ('ValidationException', 'Invalid authorizationPrivateKey format: Expected base64-encoded EC P-256 private key').

## Steps to Reproduce
Cause 1: CreateApiKeyCredentialProvider(name, apiKey) (or CreatePaymentCredentialProvider with appSecretSource MANAGED), take the returned apiKeySecretArn/appSecretArn and call secretsmanager DescribeSecret on it — OwningService is absent.
Cause 2: CreateSecret with SecretString {"walletSigningKey": "<base64 PKCS#8 P-256 key>"}; CreatePaymentCredentialProvider(credentialProviderVendor=StripePrivy, stripePrivyConfiguration={appId, authorizationId, appSecret, authorizationPrivateKeySource: EXTERNAL, authorizationPrivateKeyConfig: {secretId, jsonKey: walletSigningKey}}) — accepted, as it must be. PutSecretValue the same key as "not-a-signing-key", then repeat the create under a new name — the emulator answers 201 instead of ValidationException.
