Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.deleting-the-deployed-hosted-version-after-completion
Issue-Key: appconfigdata|StartConfigurationSession|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 1bb98662aff452177dcdf89bae4c94c72075c876

# appconfig: StartConfigurationSession is refused 404 after the deployed hosted configuration version is deleted, so the deployed snapshot stops being served

> _Note: this issue was identified against the code base at commit `1bb98662aff452177dcdf89bae4c94c72075c876`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartConfigurationSession

## Description
One net-new root cause under `### appconfig` (the service's other four failures are already owned by 20261216T193947Z-appconfig-customer-managed-kms-keys-are-neither-reported.md and 20261216T193947Z-appconfig-version-labels-are-never-resolved-duplicate-labels.md and are not re-filed here).

Cause 1 of 1: a configuration session cannot be started once the hosted configuration version a COMPLETE deployment delivered has been deleted.
AWS: recorded behavior only, with the model corroborating the shape. A deployment captures the bytes it delivered, so deleting the hosted version afterwards removes it from the hosted store (GetHostedConfigurationVersion then answers 404 ResourceNotFoundException and ListHostedConfigurationVersions stops listing it) while the environment keeps serving the deployed bytes: a NEW StartConfigurationSession still returns 201 with an InitialConfigurationToken and the following GetLatestConfiguration still serves the deployed payload and its ContentType, and the environment stays in State 'ReadyForDeployment'. Smithy (services/service-com-amazonaws-appconfigdata-appconfigdata): StartConfigurationSession takes only ApplicationIdentifier/EnvironmentIdentifier/ConfigurationProfileIdentifier (plus RequiredMinimumPollIntervalInSeconds), returns only InitialConfigurationToken, and its documentation describes it as "Starts a configuration session used to retrieve a deployed configuration" — the configuration itself is retrieved by GetLatestConfiguration, not by the session start.
Emulator: the session start is refused 404 ResourceNotFoundException with the message "Configuration version '<version number>' of configuration profile '<profile id>' is not held in the AppConfig hosted configuration store." — fixed text "Configuration version '", "' of configuration profile '", "' is not held in the AppConfig hosted configuration store.", with the version number and the profile id taken from the deployment/profile in state. Before the delete the same sequence is served correctly, so the emulator resolves the hosted bytes lazily out of the hosted store at session-start time instead of from what the deployment delivered.
Why: a client that prunes old hosted versions after a successful rollout (a routine lifecycle step, since AWS caps hosted versions) immediately loses its running configuration: every new poller is refused 404 at StartConfigurationSession, an error the operation only uses for a missing application/environment/profile, so the client concludes its profile is gone rather than retrying. On AWS the deployed configuration keeps being served.
Fix: StartConfigurationSession's handler and the deployment state it reads — the session must be started from the environment's deployed configuration record (the bytes/content type/version the COMPLETE deployment delivered) and must not re-resolve the hosted store entry, which DeleteHostedConfigurationVersion legitimately removes. The session start must also not fail for any content-resolution reason at all; content resolution belongs to GetLatestConfiguration.
Traces: appconfig.deleting-the-deployed-hosted-version-after-completion.

## Evidence
Check appconfig.deleting-the-deployed-hosted-version-after-completion, after a COMPLETE deployment of hosted version 1 was verified to be served (the pre-delete StartConfigurationSession + GetLatestConfiguration returned the deployed payload and 'application/json'), then DeleteHostedConfigurationVersion:

  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the StartConfigurationSession operation: Configuration version '1' of configuration profile '<profile id>' is not held in the AppConfig hosted configuration store.

Expected: 201 with an InitialConfigurationToken, GetLatestConfiguration serving the deployed bytes and ContentType 'application/json', and GetEnvironment State 'ReadyForDeployment'. The check never reaches the environment-state assertion because the session start raises.

Smithy StartConfigurationSession: http POST /configurationsessions, code 201; errors {BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429}; output member InitialConfigurationToken only.

## Steps to Reproduce
1. CreateApplication, CreateEnvironment, CreateDeploymentStrategy (duration 0, bake 0, growth 100 LINEAR, ReplicateTo NONE) and CreateConfigurationProfile with LocationUri='hosted', Type='AWS.Freeform'.
2. CreateHostedConfigurationVersion with a JSON payload (VersionNumber 1) and StartDeployment at ConfigurationVersion='1'; poll GetDeployment until State=COMPLETE.
3. StartConfigurationSession + GetLatestConfiguration — the deployed bytes are served (this still works).
4. DeleteHostedConfigurationVersion(VersionNumber=1); confirm GetHostedConfigurationVersion is 404 and ListHostedConfigurationVersions is empty.
5. StartConfigurationSession again for the same application/environment/profile — refused 404 ResourceNotFoundException "Configuration version '1' of configuration profile '<profile id>' is not held in the AppConfig hosted configuration store." instead of returning a token whose poll serves the deployed bytes.
