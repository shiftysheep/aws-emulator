Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-create-extension-association-identifier-length-edges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-create-extension-association-identifier-length-edges appconfig-start-deployment-path-id-length-edges
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|CreateExtensionAssociation|4xx->4xx|$.Message
Issue-Key: appconfig|StartDeployment|4xx->4xx|$.Message
Issue-Related: 20261217T004948Z-appconfig-admits-requests-aws-refuses-across-extension-and.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: 531fca75a8c3b49abc392aa6b6f05974fcbadb0c

# AppConfig lookup ordering reports the wrong fault for a bad identifier

> _Note: this issue was identified against the code base at commit `531fca75a8c3b49abc392aa6b6f05974fcbadb0c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExtensionAssociation

## Description
Two net-new root causes with one shared shape: the emulator resolves a resource before it checks the thing the request actually got wrong, so the response names the wrong fault. In one case it answers the wrong error CLASS, in the other the right class with the wrong resource named in the message.

Cause 1 of 2: CreateExtensionAssociation resolves the extension before validating ResourceIdentifier's ARN shape.
AWS: Smithy (services/service-com-amazonaws-appconfig-amazonappconfig) CreateExtensionAssociation.ResourceIdentifier targets appconfig#Identifier @length 1..2048 and is @required; the operation models BadRequestException httpError 400 and ResourceNotFoundException httpError 404. The recording shows AWS refusing a ResourceIdentifier that is not an ARN with HTTP 400 and the entirely fixed Message 'Supplied ResourceIdentifier is not a valid ARN.' (no variable parts), i.e. the ARN-shape check on ResourceIdentifier runs before the extension is looked up.
Emulator: answers HTTP 404 with x-amzn-errortype 'ResourceNotFoundException' and Message 'Extension could not be found for account <accountId>.' — fixed text 'Extension could not be found for account ' plus the trailing account id from the caller's credentials — even though the ResourceIdentifier, not the extension, is what is malformed.
Why: the caller is told a resource is missing when its own input is invalid. The status class changes from client-input (400) to not-found (404), which SDK retry/错误 handling and control-flow branch on differently: a client that would correct its ResourceIdentifier on a 400 instead retries or provisions an extension that already exists, and never reaches the branch that fixes the real fault.
Fix: CreateExtensionAssociation's validation ordering in its handler — validate ResourceIdentifier as an ARN before the extension lookup, and emit BadRequestException 400 with the fixed message above.
Traces: appconfig-create-extension-association-identifier-length-edges#task#1 (cluster also covers task#3).

Cause 2 of 2: StartDeployment names the environment as missing when it is the APPLICATION that does not exist.
AWS: Smithy StartDeployment is POST /applications/{ApplicationId}/environments/{EnvironmentId}/deployments, ApplicationId and EnvironmentId both @required httpLabel targeting Name @length 1..64, errors include ResourceNotFoundException httpError 404. With an ApplicationId at the 64-character bound that does not exist, the recording shows AWS answering 404 with Message 'Application with Id <applicationId> could not be found for account <accountId>.' — fixed text 'Application with Id ' / ' could not be found for account ' / '.', with the application id taken from the request path and the account id from the caller. AWS resolves the path's parent resource (the application) first and reports THAT as the missing one.
Emulator: answers 404 (correct class) but with Message 'Environment with Application Id <applicationId> and Environment Id <environmentId> could not be found for account <accountId>.' — it reports the environment as the missing resource and never notices that its parent application does not exist either.
Why: the message is the only thing distinguishing which path segment is wrong. A caller (or an operator reading logs) is pointed at the environment and will create or re-check an environment under an application that does not exist, looping on the wrong resource; tooling that parses the not-found message to decide which resource to provision provisions the wrong one.
Fix: StartDeployment's handler/state lookup ordering — resolve ApplicationId first and raise the application-not-found message when it is absent, only then resolve EnvironmentId within it.
Traces: appconfig-start-deployment-path-id-length-edges#task#4.

Related (does NOT cover these): open issue 20261217T004948Z-appconfig-admits-requests-aws-refuses-across-extension-and.md describes AppConfig accepting requests AWS refuses, and mentions the CreateExtensionAssociation fixture, but its replay keys do not carry the $.Message divergence of Cause 1 and it says nothing about StartDeployment's not-found message ordering (Cause 2).

## Evidence
Cause 1 (CreateExtensionAssociation, fixture appconfig-create-extension-association-identifier-length-edges#task#1, cluster size 2): expected status 400, got 404; $.Message expected 'Supplied ResourceIdentifier is not a valid ARN.', got 'Extension could not be found for account <accountId>.'; $headers.x-amzn-errortype got 'ResourceNotFoundException' where the recording asserts a shaped 400 error type. Fixed text in the expected message is the whole string; it has no request- or state-derived parts.
Cause 2 (StartDeployment, fixture appconfig-start-deployment-path-id-length-edges#task#4): status 404 expected and 404 returned; $.Message expected 'Application with Id <64-char applicationId> could not be found for account <accountId>.', got 'Environment with Application Id <64-char applicationId> and Environment Id <environmentId> could not be found for account <accountId>.' Fixed text: 'Application with Id ' / ' could not be found for account '; variable parts: the ApplicationId from the request path and the account id. The concrete id and account in the recording are that run's values, not requirements.
Smithy cited: CreateExtensionAssociation {input ExtensionIdentifier/ResourceIdentifier -> Identifier @length 1..2048, required; errors BadRequestException 400, ResourceNotFoundException 404}; StartDeployment {POST /applications/{ApplicationId}/environments/{EnvironmentId}/deployments, ApplicationId/EnvironmentId -> Name @length 1..64 httpLabel required; errors BadRequestException 400, ConflictException 409, ResourceNotFoundException 404, InternalServerException 500}.

## Steps to Reproduce
1. Create an extension, then call CreateExtensionAssociation with that existing ExtensionIdentifier and a ResourceIdentifier that is not an ARN -> emulator answers 404 ResourceNotFoundException 'Extension could not be found for account ...' instead of 400 'Supplied ResourceIdentifier is not a valid ARN.' (Cause 1).
2. Call StartDeployment against POST /applications/<64-character application id that does not exist>/environments/<any environment id>/deployments -> emulator answers 404 with the 'Environment with Application Id ... and Environment Id ...' message instead of 404 'Application with Id <applicationId> could not be found for account <accountId>.' (Cause 2).
3. Replay fixtures appconfig-create-extension-association-identifier-length-edges (task#1, task#3) and appconfig-start-deployment-path-id-length-edges (task#4).
