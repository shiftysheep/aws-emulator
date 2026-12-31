Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.deployment-under-a-key-that-denies-generate-data-key-rejected
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig.deployment-under-a-key-that-denies-generate-data-key-rejected|run#30|AssertionError|assert code == "BadRequestException" and message.startswith(head) and message.endswith(tail), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: 07d08a49f6a55313fc82799263c7fe9ec01050e4

# appconfig StartDeployment's relayed KMS access-denied message keeps the sentence's terminating full stop before the '(Service: AWSKMS; ...)' clause

> _Note: this issue was identified against the code base at commit `07d08a49f6a55313fc82799263c7fe9ec01050e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
One cause.

Cause 1 of 1: StartDeployment under a customer managed key whose key policy explicitly denies kms:GenerateDataKey is correctly refused with BadRequestException/400, but the relayed key-service sentence it carries is terminated with a full stop before the wrapped-call clause, so the message text diverges from AWS's. Failing check: appconfig.deployment-under-a-key-that-denies-generate-data-key-rejected.

AWS: Smithy (services/service-com-amazonaws-appconfig-amazonappconfig/smithy-model/com-amazonaws-appconfig-amazonappconfig.json): StartDeployment errors = BadRequestException (client, httpError 400), ConflictException 409, ResourceNotFoundException 404, InternalServerException 500; StartDeploymentRequest$KmsKeyIdentifier is documented as "The KMS key identifier (key ID, key alias, or key ARN). AppConfig uses this ID to encrypt the configuration data using a customer managed key." The model says nothing about the message text, so for the message this is recorded behavior only: the recording refuses the deployment with HTTP 400, error code BadRequestException and a message that relays the key service's own answer, worded
  User: <caller-arn> is not authorized to perform: kms:GenerateDataKey on resource: <key-arn> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)
Fixed text of that template: "User: ", " is not authorized to perform: ", " on resource: ", " with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ", "; Proxy: null)" — with NO full stop between "resource-based policy" and " (Service:". Variable parts taken from the request/state: the caller principal ARN, the key ARN the request's KmsKeyIdentifier resolves to, and the per-answer request id (a per-run value the check deliberately does not pin).

Emulator: the same request is refused with BadRequestException/400 but the message reads "... with an explicit deny in a resource-based policy. (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)" — an extra '.' after "resource-based policy", i.e. the relayed sentence's terminating full stop is kept when the wrapped-call clause is appended. Everything else in the message (principal, key ARN, service name, status, code, Proxy clause) matches.

Why: the status and error code are right, so a client that reads the message — log scrapers, support tooling, tests and operators matching AWS's documented access-denied wording, and any code that splits the relayed sentence from the "(Service: ...)" clause — sees text that never appears in AWS. The same relay wording is what every AppConfig operation that performs a cryptographic operation on a customer managed key reports, so the divergence is not confined to one denial class.

Fix: the AppConfig side of the key relay, where a key-service sentence is composed into the refusal message — KeyRefusal::relayed in services/service-com-amazonaws-appconfig-amazonappconfig/src/state/configuration_key.rs (and the shared ::service_common::relayed_refusal::caught_exception_message it calls) must drop the relayed sentence's terminating full stop before appending the " (Service: ...; Proxy: null)" clause, rather than concatenating the KMS sentence verbatim. The KMS-side sentence itself (explicit_deny_message in services/service-com-amazonaws-kms-trentservice/src/state/authorization.rs, which intentionally ends with a stop for a DIRECT KMS answer) is not what changes; the relay is.

Note: because the assertion fails on the message, the rest of the check (lifting the deny and deploying the same request to COMPLETE) was never exercised, and nothing is claimed about it here. No open AppConfig issue covers this wording; the related KMS-gating issues 20261216T193947Z and 20261218T004805Z are both resolved and concerned whether the key is consulted at all, not the relayed message text.

## Evidence
Failing check appconfig.deployment-under-a-key-that-denies-generate-data-key-rejected (mismatch):

Expected (recorded AWS), code BadRequestException, message head:
  'User: <caller> is not authorized to perform: kms:GenerateDataKey on resource: <key-arn> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: '
and tail '; Proxy: null)'.

Actual (emulator), code BadRequestException, message:
  'User: <caller> is not authorized to perform: kms:GenerateDataKey on resource: arn:aws:kms:us-west-2:<account>:key/<key-id> with an explicit deny in a resource-based policy. (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)'

Assertion: check_appconfig_deployment_under_a_key_that_denies_generate_data_key_rejected.py line 156 — `assert code == "BadRequestException" and message.startswith(head) and message.endswith(tail)`. Only divergence: the '.' after 'resource-based policy'. (Key id, account and request id above are per-run values, not part of the requirement.)

## Steps to Reproduce
1. kms:CreateKey with a key policy that allows kms:* to arn:aws:iam::<account>:root and adds a Deny statement for kms:GenerateDataKey on Resource '*' for that same root principal.
2. appconfig:CreateApplication, CreateEnvironment, CreateConfigurationProfile (LocationUri='hosted'), CreateDeploymentStrategy (DeploymentDurationInMinutes=0, FinalBakeTimeInMinutes=0, GrowthFactor=100, ReplicateTo=NONE), CreateHostedConfigurationVersion.
3. appconfig:StartDeployment with ApplicationId/EnvironmentId/DeploymentStrategyId/ConfigurationProfileId/ConfigurationVersion and KmsKeyIdentifier=<the key's ARN>.
4. Observe the refusal: code is BadRequestException/400 as expected, but Error.Message contains 'resource-based policy. (Service: AWSKMS;' where AWS has 'resource-based policy (Service: AWSKMS;'.
