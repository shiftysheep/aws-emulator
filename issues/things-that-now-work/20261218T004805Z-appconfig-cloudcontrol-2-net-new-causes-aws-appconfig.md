Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudcontrol.cloud-control-deployment-of-version-failing-json-schema-rejected appconfig__cloudcontrol.cloud-control-hosted-version-on-pipeline-profile-rejected
Issue-Key: appconfig__cloudcontrol.cloud-control-deployment-of-version-failing-json-schema-rejected|run#21|IndexError|good_number = int(good["Identifier"].split("|")[2])
Issue-Key: appconfig__cloudcontrol.cloud-control-hosted-version-on-pipeline-profile-rejected|run#16|AssertionError|assert (refused["OperationStatus"], refused.get("ErrorCode")) == ("FAILED", "InvalidRequest"), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 975dd9ae589cf498a4b7a64d13d722301a5d833e

# appconfig__cloudcontrol: 2 net-new causes — AWS::AppConfig::Deployment gets a non-composite Identifier, and a hosted version is stored on a profile whose LocationUri is not 'hosted'

> _Note: this issue was identified against the code base at commit `975dd9ae589cf498a4b7a64d13d722301a5d833e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
Two net-new root causes under `### appconfig__cloudcontrol` (2/4 passing). Both checks are listed on the open issue 20261216T193947Z-appconfig-cloudcontrol-aws-appconfig-hostedconfigurationversion-gets-a-single.md, but the failures they show now are NOT the causes that issue describes: its Cause 1 was the HostedConfigurationVersion Identifier having a single part, and that part now passes (both checks get past `parts[:2] == [app_id, profile_id] and len(parts) == 3`). The two causes below are what the emulator diverges on today and neither is named by that issue (nor by its Cause 2, ConfigurationProfile identifier lookup, or Cause 3, the delete that never settles).

Cause 1 of 2: Cloud Control CreateResource for AWS::AppConfig::Deployment hands back a primary identifier that is not the resource's composite id.
AWS: recorded behavior only — AWS::AppConfig::Deployment's primary identifier is the three-part composite "<ApplicationId>|<EnvironmentId>|<DeploymentNumber>", which is why the recording splits ProgressEvent.Identifier on '|' and reads the deployment number from element 2 to then call AppConfig GetDeployment with it. Sibling AppConfig types in the same recording behave this way (HostedConfigurationVersion's identifier is "<ApplicationId>|<ConfigurationProfileId>|<VersionNumber>" and that assertion passes).
Emulator: the SUCCESS ProgressEvent for a Deployment create carries an Identifier with fewer than three '|'-separated parts — splitting it and indexing element 2 raises IndexError: list index out of range.
Why: a Cloud Control client cannot address the deployment it just created: GetResource/DeleteResource for AWS::AppConfig::Deployment take that composite identifier, and the deployment number — the only way to reach the resource through AppConfig's own GetDeployment/ListDeployments — is undiscoverable from the create's response.
Fix: the AWS::AppConfig::Deployment handler's primary-identifier construction in the Cloud Control resource registry (and the matching identifier parsing on read/delete).
Traces: appconfig__cloudcontrol.cloud-control-deployment-of-version-failing-json-schema-rejected.

Cause 2 of 2: Cloud Control CreateResource for AWS::AppConfig::HostedConfigurationVersion succeeds on a configuration profile whose LocationUri is not 'hosted'.
AWS: recorded behavior only — the hosted configuration store only accepts versions for a profile whose LocationUri is literally 'hosted'. For a profile pointing at a pipeline (LocationUri 'codepipeline://<name>') the Cloud Control create ends with OperationStatus 'FAILED' and ErrorCode 'InvalidRequest', its StatusMessage is the downstream AppConfig refusal "Invalid location URI (must be 'hosted'): <LocationUri>" followed by " (Service: AppConfig, Status Code: 400, ...)", no Identifier is reported, and AppConfig holds no hosted version on that profile. In that message, "Invalid location URI (must be 'hosted'): " is AWS's fixed text and the trailing value is the profile's LocationUri taken from state; the AppConfig envelope's fixed parts are the service name and "Status Code: 400", while the request id in it is a per-run value.
Emulator: the create ends OperationStatus 'SUCCESS' with ErrorCode None — the version is stored on the pipeline-backed profile and an Identifier is reported.
Why: a client gets a hosted configuration version on a profile that can never serve it; the 400 that tells it the profile is externally sourced never arrives, and its stack/resource inventory now contains a resource AWS would not have created. It is also the Cloud-Control-side half of the same missing gate the open appconfig issue 20261216T193947Z-appconfig-version-labels-are-never-resolved-duplicate-labels.md records for the direct CreateHostedConfigurationVersion path.
Fix: the AWS::AppConfig::HostedConfigurationVersion create handler must go through AppConfig's CreateHostedConfigurationVersion validation (profile LocationUri must be 'hosted') and relay that 400 BadRequestException as a FAILED ProgressEvent with ErrorCode InvalidRequest, no Identifier, and the downstream message in StatusMessage.
Traces: appconfig__cloudcontrol.cloud-control-hosted-version-on-pipeline-profile-rejected.

## Evidence
Cause 1 — expected ProgressEvent.Identifier == '<ApplicationId>|<EnvironmentId>|<DeploymentNumber>' for a SUCCESS Deployment create; the emulator's identifier has fewer than 3 parts:
  File "check_appconfig__cloudcontrol_cloud_control_deployment_of_version_failing_json_schema_rejected.py", line 138, in run
    good_number = int(good["Identifier"].split("|")[2])
  IndexError: list index out of range
(The create itself reported OperationStatus SUCCESS, and the HostedConfigurationVersion identifiers in the same check passed the three-part assertion.)

Cause 2 — expected (OperationStatus, ErrorCode) == ('FAILED', 'InvalidRequest') with StatusMessage "Invalid location URI (must be 'hosted'): <LocationUri> (Service: AppConfig, Status Code: 400, ...)" and no Identifier; the emulator answered:
  AssertionError: the pipeline profile's create ended 'SUCCESS' with ErrorCode None, expected FAILED with InvalidRequest
The control create on the sibling 'hosted' profile in the same check succeeded correctly, so the divergence is specifically the missing LocationUri gate.

## Steps to Reproduce
Cause 1:
1. Through AppConfig create an application, a deployment strategy (duration 0, growth 100, bake 0, ReplicateTo NONE), a 'hosted' configuration profile and an environment.
2. Through Cloud Control CreateResource AWS::AppConfig::HostedConfigurationVersion for that profile; note its three-part Identifier.
3. Through Cloud Control CreateResource AWS::AppConfig::Deployment with DesiredState {ApplicationId, EnvironmentId, ConfigurationProfileId, DeploymentStrategyId, ConfigurationVersion}; poll GetResourceRequestStatus until terminal.
4. Read ProgressEvent.Identifier — it is not '<ApplicationId>|<EnvironmentId>|<DeploymentNumber>', so splitting on '|' yields fewer than 3 parts.

Cause 2:
1. Create an AppConfig application and two configuration profiles: one with LocationUri='hosted' and one with LocationUri='codepipeline://<name>'.
2. Through Cloud Control CreateResource AWS::AppConfig::HostedConfigurationVersion with DesiredState naming the PIPELINE profile (Content 'level=info', ContentType 'text/plain'); poll the request token to a terminal ProgressEvent.
3. The emulator reports OperationStatus SUCCESS with an Identifier; AWS reports FAILED / InvalidRequest with StatusMessage "Invalid location URI (must be 'hosted'): codepipeline://<name> (Service: AppConfig, Status Code: 400, ...)" and no Identifier.
4. ListHostedConfigurationVersions on the pipeline profile — the emulator holds a version there; AWS holds none.
