Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported|_make#10|AssertionError|assert event["OperationStatus"] == "SUCCESS", f"create of {type_name} ended {event!r}"
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 6851abf894d7727601292f1c7614520c64d34d2c

# cloudcontrol: CreateResource for AWS::AppConfig::DeploymentStrategy returns the strategy Name as the Identifier instead of the service-minted Id, so AWS::AppConfig::Deployment cannot be created from it

> _Note: this issue was identified against the code base at commit `6851abf894d7727601292f1c7614520c64d34d2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
Cause 1 of 1: Cloud Control's create handler for AWS::AppConfig::DeploymentStrategy projects the caller-supplied Name into the ProgressEvent Identifier (and into the resource model's Id) instead of the Id AppConfig mints for the strategy. Every downstream use of that identifier as a DeploymentStrategyId is then refused by AppConfig's own input validation, so AWS::AppConfig::Deployment can never be created through Cloud Control.

AWS: the AWS::AppConfig::DeploymentStrategy resource type's primaryIdentifier is /properties/Id, and AppConfig mints that Id itself — Smithy (com-amazonaws-appconfig-amazonappconfig): CreateDeploymentStrategy output DeploymentStrategy$Id targets Id with @pattern ^[a-z0-9]{4,7}$, while Name is a separate member with @length 1-64 and no such pattern. A strategy id is therefore a short minted token (or one of the AWS-managed aliases), never the user-chosen name. Consistently, StartDeployment.DeploymentStrategyId is constrained to @pattern ^(^[a-z0-9]{4,7}$|^AppConfig\.[A-Za-z0-9]{9,40}$)$ and AppConfig refuses anything else with BadRequestException / HTTP 400, whose message AppConfig words as the standard constraint-violation template: the fixed text "1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", where <value> is the rejected request value, <memberName> is the input member ('deploymentStrategyId') and <pattern> is the member's modeled pattern. So a Cloud Control CreateResource on AWS::AppConfig::DeploymentStrategy must return as its Identifier a value that satisfies ^[a-z0-9]{4,7}$, and feeding that Identifier back as a Deployment's DeploymentStrategyId must succeed.

Emulator: CreateResource on AWS::AppConfig::DeploymentStrategy settles SUCCESS but reports an Identifier equal to the Name the DesiredState supplied (the replay shows the 29-character unique name the check generated, e.g. a 'sim2real-cc-acfg-<suffix>' stem), which does not match ^[a-z0-9]{4,7}$. The very next CreateResource for AWS::AppConfig::Deployment, carrying that identifier as DeploymentStrategyId exactly as AWS requires, settles OperationStatus FAILED with ErrorCode 'InvalidRequest' and a StatusMessage relaying AppConfig's pattern refusal for 'deploymentStrategyId' — i.e. the emulator's own AppConfig layer correctly rejects the identifier its own Cloud Control layer handed out. The sibling AppConfig types in the same check (Application, Environment, ConfigurationProfile, HostedConfigurationVersion) return usable identifiers, so this is specific to DeploymentStrategy's identifier projection.

Why: a client that does exactly what AWS prescribes — create a deployment strategy through Cloud Control, read its Identifier, pass it as a Deployment's DeploymentStrategyId — gets a FAILED create instead of a deployment. The whole AWS::AppConfig::Deployment surface (and, by extension, any negative-class assertion about UPDATE being unsupported on it) is unreachable through Cloud Control, and the strategy's Identifier is also unusable for GetResource/UpdateResource/DeleteResource round-trips and for CloudFormation Ref/Fn::GetAtt on the same type.

Fix: belongs in Cloud Control's AWS::AppConfig::DeploymentStrategy create handler and the identifier/primary-identifier projection it uses — it must take the Id AppConfig returns from CreateDeploymentStrategy as the resource's primary identifier rather than echoing the DesiredState Name. If the leak is upstream (the emulator's AppConfig CreateDeploymentStrategy itself returning Id = Name), the id-minting in that operation's handler/state is the component to correct, and the Cloud Control handler should still read Id rather than Name.

Note: no open issue covers this. The nearest Cloud Control identifier issue, 20261217T020047Z-cloudcontrol-lambda-createresource-for-aws-lambda-layerversionpermission-returns.md, is about AWS::Lambda::LayerVersionPermission returning a bare UUID and does not name AppConfig.

Traces: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported.

## Evidence
Failing check: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported (verdict: mismatch).

Expected (AWS): CreateResource for AWS::AppConfig::DeploymentStrategy returns a ProgressEvent whose Identifier matches ^[a-z0-9]{4,7}$ (Smithy: DeploymentStrategy$Id, @pattern ^[a-z0-9]{4,7}$); the subsequent CreateResource for AWS::AppConfig::Deployment using that Identifier as DeploymentStrategyId settles OperationStatus=SUCCESS with an Identifier whose first two '|'-separated parts are the application id and the environment id.

Actual (emulator): the DeploymentStrategy Identifier is the DesiredState Name verbatim (replay shows the check's generated 'sim2real-cc-acfg-<suffix>' stem — the suffix is per-run and is not part of the requirement; what matters is that it is the 1-64-char Name, not a 4-7-char minted Id). The dependent create then ends:

  {'TypeName': 'AWS::AppConfig::Deployment', 'Operation': 'CREATE', 'OperationStatus': 'FAILED',
   'ErrorCode': 'InvalidRequest',
   'StatusMessage': "1 validation error detected: Value '<strategy name>' at 'deploymentStrategyId' failed to satisfy constraint: Member must satisfy regular expression pattern: (^[a-z0-9]{4,7}$|^AppConfig\\.[A-Za-z0-9]{9,40}$) (Service: AppConfig, Status Code: 400, Request ID: <id>) (SDK Attempt Count: 1)"}

assertion raised: `AssertionError: create of AWS::AppConfig::Deployment ended {...'OperationStatus': 'FAILED'...}` at check_cloudcontrol_update_resource_of_appconfig_deployment_refused_as_unsupported.py line 55 (_make), reached from line 94.

Message analysis: in that StatusMessage the fixed text is "1 validation error detected: Value '...' at '...' failed to satisfy constraint: Member must satisfy regular expression pattern: ..."; the variable parts are the rejected value (taken from the request), the member name 'deploymentStrategyId' (the modeled input member) and the pattern (the member's modeled @pattern). The trailing Request ID and SDK Attempt Count are per-run values, not requirements. The refusal itself is correct AppConfig behavior for that input — the defect is that Cloud Control produced that input by handing back the Name as the strategy identifier.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. cloudcontrol.create_resource(TypeName='AWS::AppConfig::Application', DesiredState=json.dumps({'Name': <stem>})) and poll get_resource_request_status until terminal; keep the Identifier as app_id.
3. create_resource(TypeName='AWS::AppConfig::Environment', DesiredState=json.dumps({'ApplicationId': app_id, 'Name': 'live', 'Description': 'first'})); env_id = Identifier.split('|')[1].
4. create_resource(TypeName='AWS::AppConfig::ConfigurationProfile', DesiredState=json.dumps({'ApplicationId': app_id, 'Name': 'flags', 'LocationUri': 'hosted'})); profile_id = Identifier.split('|')[1].
5. create_resource(TypeName='AWS::AppConfig::HostedConfigurationVersion', DesiredState=json.dumps({'ApplicationId': app_id, 'ConfigurationProfileId': profile_id, 'Content': '{"enabled": true}', 'ContentType': 'application/json'})); version = Identifier.split('|')[2].
6. create_resource(TypeName='AWS::AppConfig::DeploymentStrategy', DesiredState=json.dumps({'Name': <stem>, 'DeploymentDurationInMinutes': 0, 'GrowthFactor': 100, 'FinalBakeTimeInMinutes': 0, 'ReplicateTo': 'NONE'})) and poll to terminal. Observe the terminal ProgressEvent's Identifier: it is <stem> (the Name), not a token matching ^[a-z0-9]{4,7}$.
7. create_resource(TypeName='AWS::AppConfig::Deployment', DesiredState=json.dumps({'ApplicationId': app_id, 'EnvironmentId': env_id, 'ConfigurationProfileId': profile_id, 'ConfigurationVersion': version, 'DeploymentStrategyId': <the Identifier from step 6>, 'Description': 'rollout one'})) and poll to terminal. Observe OperationStatus='FAILED', ErrorCode='InvalidRequest' and the AppConfig pattern-violation StatusMessage for 'deploymentStrategyId', instead of SUCCESS with a '<app_id>|<env_id>|<deployment number>' identifier.
