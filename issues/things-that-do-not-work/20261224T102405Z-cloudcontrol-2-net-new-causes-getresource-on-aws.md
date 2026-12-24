Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported|run#19|AssertionError|assert before.get("State") in DEPLOYMENT_STATES, (
Issue-Key: cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete|run#22|AssertionError|assert code == "ResourceNotFoundException" and message.startswith(start) and message.endswith(
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: eaac81278c231a6ecaab7b1d5d562f1c755281a3

# cloudcontrol: 2 net-new causes — GetResource on AWS::AppConfig::Deployment omits the read-only State property, and the AppConfig::Application not-found refusal is worded with Cloud Control's generic text instead of the relayed AppConfig handler message

> _Note: this issue was identified against the code base at commit `eaac81278c231a6ecaab7b1d5d562f1c755281a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
Two independent Cloud Control defects, both on the AppConfig resource handlers. They are separate root causes and must both be closed.

Cause 1 of 2: GetResource on AWS::AppConfig::Deployment serves a model with no State property.
AWS: the AWS::AppConfig::Deployment resource model carries the deployment lifecycle state as a read-only property, taken from the underlying AppConfig GetDeployment answer. Smithy (appconfig): Deployment$State targets the enum DeploymentState with values BAKING, VALIDATING, DEPLOYING, COMPLETE, ROLLING_BACK, ROLLED_BACK, REVERTED, documented as "The state of the deployment." So the Properties JSON a Cloud Control GetResource returns for a deployment always carries State set to one of those SCREAMING_SNAKE tokens (which token depends on how far the rollout has progressed — for a zero-duration/zero-bake strategy it settles at COMPLETE).
Emulator: the Properties document returned by GetResource for a deployment created through CreateResource has no State member at all — the check reads State None. Every neighbouring step passes: the deployment is created, its identifier is correctly the three-part <ApplicationId>|<EnvironmentId>|<DeploymentNumber>, and the sibling AWS::AppConfig::Environment takes a /Description patch and reads back the new value. Only the deployment's State is missing from the serialized model.
Why: a client that polls a deployment through Cloud Control to learn whether a rollout is baking, complete or rolled back gets nothing to poll — `State` is absent rather than an enum value, so any wait-for-COMPLETE or detect-ROLLED_BACK loop either KeyErrors or spins forever, and drift detection against a template that declares the resource sees a model missing a property AWS always returns.
Fix: the AWS::AppConfig::Deployment Cloud Control read handler / its property projection — the place that builds the ResourceDescription.Properties document for that type must project the deployment's lifecycle state onto State using the DeploymentState enum spelling, not omit it.
Traces: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported (fails at the State assertion before it can even reach the UnsupportedActionException assertion it exists to make, so the refusal wording for UPDATE on a type with no update handler is still unverified behind this cause).

Cause 2 of 2: after a successful delete, GetResource for a removed AWS::AppConfig::Application is refused with Cloud Control's own generic not-found text instead of the relayed AppConfig handler message.
AWS: when a Cloud Control read fails because the downstream service does not have the resource, the ResourceNotFoundException Message relays the downstream handler's own failure. For AWS::AppConfig::Application the message reads, with its fixed text exactly: "AWS::AppConfig::Application Handler returned status FAILED: Application with Id <ApplicationId> could not be found for account <AccountId>. (Service: AppConfig, Status Code: 404, Request ID: <request-id>)". Fixed text: "<TypeName> Handler returned status FAILED: Application with Id ", " could not be found for account ", ". (Service: AppConfig, Status Code: 404, Request ID: ", and the closing ")". Variable parts, all taken from the request and from state: the type name, the ApplicationId from the request's Identifier, the caller's account id, and the per-call request id (the request id is minted per call and is not itself a requirement). Error code: ResourceNotFoundException. Recorded behavior confirms the status/code pair.
Emulator: the same call is refused as ResourceNotFoundException but worded "AWS::AppConfig::Application Handler returned status FAILED: Resource of type 'AWS::AppConfig::Application' with identifier '<id>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)" — Cloud Control's own generic phrasing, naming HandlerErrorCode and RequestToken, with no downstream Service/Status Code/Request ID trailer and no "Application with Id ... could not be found for account ..." body.
Why: the message is the only place the downstream fault surfaces. A client that matches on the AppConfig wording, or that parses out the originating service and the HTTP status (Service: AppConfig, Status Code: 404) to decide whether the fault was the resource's or Cloud Control's own, mis-classifies the refusal; log scrapers and retry policies keyed on that trailer see a Cloud Control-internal error instead of a downstream 404.
Why this is not already covered: the secondary-identifier resolution itself works — the read, update and delete by the JSON {"Name": ...} identifier all resolve to the minted ApplicationId and the JSON-naming-both refusal matches. Only the post-delete not-found wording diverges. The open issue 20261224T023756Z-cloudcontrol-createresource-for-aws-appconfig-deploymentstrategy-returns-the.md concerns a DeploymentStrategy identifier, and 20261223T062147Z-appconfig-lookup-ordering-reports-the-wrong-fault-for.md concerns AppConfig's own lookup ordering; neither carries this replay key.
Fix: the Cloud Control AppConfig::Application read handler's not-found error construction — the relay that turns a downstream AppConfig 404 into ResourceNotFoundException must carry the downstream handler's message and its (Service, Status Code, Request ID) trailer rather than substituting Cloud Control's generic "Resource of type ... was not found" text.
Traces: cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete.

## Evidence
Cause 1 — check cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported:
  AssertionError: the deployment reads State None, outside ['BAKING', 'COMPLETE', 'DEPLOYING', 'REVERTED', 'ROLLED_BACK', 'ROLLING_BACK', 'VALIDATING']
  Expected: GetResource(TypeName='AWS::AppConfig::Deployment', Identifier='<app>|<env>|<n>')['ResourceDescription']['Properties'] parses to an object whose 'State' is one of the DeploymentState enum values.
  Actual: the parsed Properties object has no 'State' key (.get('State') is None). The preceding steps all pass, including the sibling AWS::AppConfig::Environment /Description patch reading back as 'second'.

Cause 2 — check cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete:
  AssertionError: after the delete by Name the read by ApplicationId answered ('ResourceNotFoundException', "AWS::AppConfig::Application Handler returned status FAILED: Resource of type 'AWS::AppConfig::Application' with identifier 'ho65pb1' was not found. (HandlerErrorCode: NotFound, RequestToken: 260543c2-59fc-4296-b48c-1929bd765a08)")
  Expected code: ResourceNotFoundException (matches).
  Expected message template: "AWS::AppConfig::Application Handler returned status FAILED: Application with Id <ApplicationId> could not be found for account <AccountId>. (Service: AppConfig, Status Code: 404, Request ID: <request-id>)" — the identifier 'ho65pb1' and the token above are one run's values filling the template, not part of it.
  Actual message: Cloud Control's generic "Resource of type '<TypeName>' with identifier '<id>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)" body — no "Application with Id ... could not be found for account ..." text and no Service/Status Code/Request ID trailer.

Smithy citation for Cause 1: com.amazonaws.appconfig#Deployment member State -> com.amazonaws.appconfig#DeploymentState, enum values [BAKING, VALIDATING, DEPLOYING, COMPLETE, ROLLING_BACK, ROLLED_BACK, REVERTED], doc "The state of the deployment."

## Steps to Reproduce
Cause 1:
1. Through Cloud Control, CreateResource an AWS::AppConfig::Application, then an AWS::AppConfig::Environment, an AWS::AppConfig::ConfigurationProfile (LocationUri 'hosted'), an AWS::AppConfig::HostedConfigurationVersion, and an AWS::AppConfig::DeploymentStrategy with DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=0, ReplicateTo=NONE.
2. CreateResource an AWS::AppConfig::Deployment naming that application, environment, configuration profile, configuration version and deployment strategy, with Description 'rollout one'; wait for the request to reach SUCCESS.
3. Call GetResource(TypeName='AWS::AppConfig::Deployment', Identifier=<the returned three-part identifier>) and json.loads the ResourceDescription.Properties.
4. Observe there is no 'State' member; AWS returns one of the DeploymentState enum values.

Cause 2:
1. Through Cloud Control, CreateResource an AWS::AppConfig::Application with a Name, and note the minted ApplicationId returned as the ProgressEvent Identifier.
2. DeleteResource(TypeName='AWS::AppConfig::Application', Identifier=json.dumps({'Name': <that name>})) and wait for SUCCESS.
3. Call GetResource(TypeName='AWS::AppConfig::Application', Identifier=<the minted ApplicationId>).
4. Observe the ResourceNotFoundException Message uses Cloud Control's generic "Resource of type ... was not found. (HandlerErrorCode: NotFound, RequestToken: ...)" wording instead of AWS's relayed "Application with Id <id> could not be found for account <account>. (Service: AppConfig, Status Code: 404, Request ID: <id>)".
