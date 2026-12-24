Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__secretsmanager.secret-location-naming-a-secret-that-does-not-exist-rejected appconfig__secretsmanager.secret-profile-through-a-role-without-get-secret-value-rejected appconfig__secretsmanager.secret-profile-with-a-role-appconfig-cannot-assume-rejected appconfig__secretsmanager.deployment-of-a-version-id-the-secret-never-had-rejected appconfig__secretsmanager.secret-backed-profile-serves-the-deployed-secret-version
Issue-Key: appconfig__secretsmanager.secret-location-naming-a-secret-that-does-not-exist-rejected|run#24|AssertionError|assert got == not_found, f"a location naming a secret that does not exist gave {got!r}"
Issue-Key: appconfig__secretsmanager.secret-profile-through-a-role-without-get-secret-value-rejected|run#23|AssertionError|assert isinstance(got, tuple), f"a retrieval role without GetSecretValue was accepted: {got!r}"
Issue-Key: appconfig__secretsmanager.secret-profile-with-a-role-appconfig-cannot-assume-rejected|_refused_with#18|AssertionError|raise AssertionError(f"expected the request to be refused; AWS answered {value!r}")
Issue-Key: appconfig__secretsmanager.deployment-of-a-version-id-the-secret-never-had-rejected|_code_and_message#30|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {accepted!r}")
Issue-Related: 20261216T193947Z-appconfig-version-labels-are-never-resolved-duplicate-labels.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__secretsmanager: a secretsmanager:// profile is created without resolving the secret or its retrieval role, deployed at a version id the secret never had, and never served (3 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationProfile, StartDeployment, GetLatestConfiguration

## Description
Three net-new root causes under `### appconfig__secretsmanager`.

Cause 1 of 3: CreateConfigurationProfile accepts a `secretsmanager://` LocationUri without resolving the secret or exercising the retrieval role.
AWS: recorded behavior only — the create resolves the secret through RetrievalRoleArn, so it is refused when the secret does not exist, when the retrieval role lacks secretsmanager:GetSecretValue, and when AppConfig cannot assume the named role (no appconfig.amazonaws.com trust). The missing-secret refusal is ResourceNotFoundException with the message "Secret secretsmanager://<secret name> not found" — fixed text "Secret secretsmanager://" / " not found", the secret name taken from the request's LocationUri.
Emulator: all three creates answer 201 with a configuration profile (one recorded reply carries Id, Name, LocationUri, RetrievalRoleArn and Type and no refusal at all).
Why: the profile looks wired up while nothing behind it resolves; the fail-fast refusal clients rely on at deploy-pipeline time never arrives, and a trust-policy or GetSecretValue mistake surfaces only as an unserved configuration later.
Fix: CreateConfigurationProfile's validation for `secretsmanager://` locations — assume RetrievalRoleArn (refusing when the trust policy forbids it), resolve the secret, and surface the Secrets Manager refusal.
Traces: appconfig__secretsmanager.secret-location-naming-a-secret-that-does-not-exist-rejected, appconfig__secretsmanager.secret-profile-through-a-role-without-get-secret-value-rejected, appconfig__secretsmanager.secret-profile-with-a-role-appconfig-cannot-assume-rejected.

Cause 2 of 3: StartDeployment accepts a ConfigurationVersion that is not a version id the secret ever had.
AWS: recorded behavior only — for a secret-backed profile the ConfigurationVersion is the secret's VersionId, and a deployment naming a uuid the secret never minted is refused; only the real VersionId's deployment is recorded in the environment's history.
Emulator: answers 201 with DeploymentNumber 2, State COMPLETE and ConfigurationVersion set to the fabricated uuid.
Why: a typo'd or stale secret version id produces a deployment the environment reports as complete at a version that does not exist, which no subsequent read can honour.
Fix: StartDeployment's validation for secret-backed profiles — resolve ConfigurationVersion against the secret's version ids before admitting the deployment.
Traces: appconfig__secretsmanager.deployment-of-a-version-id-the-secret-never-had-rejected.

Cause 3 of 3: the data plane cannot serve a deployed secret-backed configuration.
AWS: recorded behavior only — after a COMPLETE deployment of a secret-backed profile, StartConfigurationSession + GetLatestConfiguration return the secret's value for the deployed VersionId.
Emulator: GetLatestConfiguration is refused 404 ResourceNotFoundException "Configuration version '<VersionId>' of configuration profile '<profileId>' could not be retrieved from secretsmanager://<secret name>: Configuration version '<VersionId>' could not be retrieved from secretsmanager://<secret name>." — the version id, profile id and secret name come from request/state; the sentence is duplicated inside itself.
Why: every consumer of a secret-backed configuration is served nothing; the whole external-source data path is unavailable.
Fix: the data plane's external-source retrieval for `secretsmanager://` profiles (the GetLatestConfiguration source-content path), plus the duplicated message construction.
Traces: appconfig__secretsmanager.secret-backed-profile-serves-the-deployed-secret-version.

The same data-plane failure is reported separately under `### appconfig__appconfigdata__secretsmanager`; both check lists must be re-replayed.

## Evidence
Cause 1:
  "AssertionError: a location naming a secret that does not exist gave '<profile id>'" — expected ('ResourceNotFoundException', 'Secret secretsmanager://<name> not found').
  "AssertionError: a retrieval role without GetSecretValue was accepted: '<profile id>'"
  "AssertionError: expected the request to be refused; AWS answered {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'Id': '<id>', 'Name': 'foreign-role', 'LocationUri': 'secretsmanager://<secret>', 'RetrievalRoleArn': 'arn:aws:iam::<account>:role/<role AppConfig cannot assume>', 'Type': 'AWS.Freeform'}"

Cause 2:
  "AssertionError: expected a refusal, the call was accepted: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'DeploymentNumber': 2, 'ConfigurationLocationUri': 'secretsmanager://<secret>', 'ConfigurationVersion': '<uuid the secret never minted>', 'State': 'COMPLETE', ...}"

Cause 3:
  "botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetLatestConfiguration operation: Configuration version '<uuid>' of configuration profile '<profile id>' could not be retrieved from secretsmanager://<secret>: Configuration version '<uuid>' could not be retrieved from secretsmanager://<secret>."

Smithy: CreateConfigurationProfile LocationUri required, RetrievalRoleArn @pattern role ARN, errors {BadRequestException 400, ResourceNotFoundException 404}; StartDeployment ConfigurationVersion required (@length 1..1024), errors {BadRequestException 400, ResourceNotFoundException 404}.

## Steps to Reproduce
1. CreateConfigurationProfile with LocationUri='secretsmanager://<name of a secret that does not exist>' and a valid retrieval role — accepted 201.
2. Create the secret but give the retrieval role no secretsmanager:GetSecretValue — CreateConfigurationProfile accepted 201.
3. Point RetrievalRoleArn at a role whose trust policy does not allow appconfig.amazonaws.com — CreateConfigurationProfile accepted 201.
4. With a working secret-backed profile, StartDeployment with ConfigurationVersion=<random uuid> — accepted 201, State COMPLETE.
5. Deploy the secret's real VersionId, wait for COMPLETE, then StartConfigurationSession + GetLatestConfiguration — 404 ResourceNotFoundException instead of the secret value.
