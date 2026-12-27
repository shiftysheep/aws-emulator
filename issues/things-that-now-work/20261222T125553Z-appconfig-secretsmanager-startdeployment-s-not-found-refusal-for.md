Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__secretsmanager.deployment-of-a-version-id-the-secret-never-had-rejected
Issue-Key: appconfig__secretsmanager.deployment-of-a-version-id-the-secret-never-had-rejected|run#33|AssertionError|assert message.startswith("Secret secretsmanager://") and message.endswith(" not found"), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 182649e7fb82b86b25205ee4569c045663df50b8

# appconfig__secretsmanager: StartDeployment's not-found refusal for a secret version the secret never had is worded as 'Configuration version ... not found at secretsmanager://...' instead of AWS's 'Secret secretsmanager://... not found' (1 cause)

> _Note: this issue was identified against the code base at commit `182649e7fb82b86b25205ee4569c045663df50b8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
One net-new root cause under `### appconfig__secretsmanager`.

Cause 1 of 1: StartDeployment on a `secretsmanager://` profile now does resolve ConfigurationVersion against the secret's version ids and refuses an id the secret never minted with the right code (ResourceNotFoundException), but the refusal Message is worded in the emulator's own terms rather than AWS's.

AWS: Smithy: StartDeployment errors {BadRequestException 400, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404}; ConfigurationVersion required (@length 1..1024) and, for a secret-backed profile, is the secret's VersionId. The model does not word the message, so: recorded behavior only — the refusal is code ResourceNotFoundException with a Message that begins with the fixed text "Secret secretsmanager://", then the secret the profile's LocationUri names, and ends with the fixed text " not found". AppConfig words the failure as the source not being resolvable at all, not as a version lookup inside it.

Emulator: code ResourceNotFoundException (correct) with Message "Configuration version '<the requested VersionId>' not found at secretsmanager://<secret name>" — an entirely different template: it leads with "Configuration version", quotes the requested version id, and puts the source after "not found at" instead of ending the sentence with " not found". (The uuid and secret name in the recording are per-run values filling the template.)

Why: a client or operator matching AppConfig's documented/recorded not-found wording for an external-source configuration — including the harness check here, which tests `startswith("Secret secretsmanager://")` and `endswith(" not found")` — sees a message it cannot classify, so error-handling branches keyed on AppConfig's source-not-found refusal never fire even though the status and code are right.

Fix: StartDeployment's secret-backed-profile validation path in the AppConfig handler — the message construction for the ResourceNotFoundException raised when ConfigurationVersion does not resolve against the secret must use AWS's "Secret <LocationUri> not found" template.

Related: 20261216T193947Z-appconfig-secretsmanager-a-secretsmanager-profile-is-created-without.md (still open) reported this same call being ACCEPTED; the call is now refused, and this issue is only about the wording of that refusal — it does not cover the other causes in that issue.

Traces: appconfig__secretsmanager.deployment-of-a-version-id-the-secret-never-had-rejected.

## Evidence
Check appconfig__secretsmanager.deployment-of-a-version-id-the-secret-never-had-rejected, assertion at line 184:

AssertionError: the not-found refusal is worded differently: "Configuration version '5d8f59f6-2b51-5f07-b8eb-8c443872e084' not found at secretsmanager://sim2real-xsvc-acver-67cb74d598d7"

The check first asserts code == 'ResourceNotFoundException' (passes), then asserts the Message starts with 'Secret secretsmanager://' and ends with ' not found' (fails). Fixed text expected: 'Secret secretsmanager://' ... ' not found'; the only variable part is the secret name, taken from the profile's LocationUri. The emulator instead emits the template "Configuration version '<VersionId from the request>' not found at secretsmanager://<secret name from state>". The uuid and the `sim2real-xsvc-acver-...` name above are this run's values, not requirements.

## Steps to Reproduce
1. CreateSecret with SecretString '{"retries": 3}'; note its VersionId; create an IAM role trusting appconfig.amazonaws.com with secretsmanager:GetSecretValue on that secret.
2. CreateApplication, CreateEnvironment, and a zero-duration/zero-bake deployment strategy.
3. CreateConfigurationProfile with LocationUri='secretsmanager://<secret name>', RetrievalRoleArn=<that role>, Type='AWS.Freeform'.
4. StartDeployment with ConfigurationVersion=<the secret's real VersionId> and poll to COMPLETE.
5. StartDeployment with ConfigurationVersion=<a uuid the secret never minted> (confirm via ListSecretVersionIds that it is not a version of the secret).
6. Inspect the refusal: code is ResourceNotFoundException as expected, but the Message is "Configuration version '<uuid>' not found at secretsmanager://<name>" instead of "Secret secretsmanager://<name> not found".
