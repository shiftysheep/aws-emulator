Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.deploy-lambda-layerversionpermission-round-trip
Issue-Key: lambda|GetLayerVersionPolicy|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: b12b0c59b1cc420da0ebfea8f6a90cc08bba06bb

# cloudformation__lambda: a CREATE_COMPLETE stack's AWS::Lambda::LayerVersionPermission writes no layer-version policy, and GetLayerVersionPolicy's no-policy refusal carries the wrong message (2 causes)

> _Note: this issue was identified against the code base at commit `b12b0c59b1cc420da0ebfea8f6a90cc08bba06bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLayerVersionPolicy

## Description
Two net-new root causes, both grounded in the single failing check cloudformation__lambda.deploy-lambda-layerversionpermission-round-trip. Neither is covered by an open issue: 20261217T020047Z-cloudcontrol-lambda-createresource-for-aws-lambda-layerversionpermission-returns.md is about Cloud Control's Identifier for the same resource type (not CloudFormation, and not the policy being written at all), and 20261220T045021Z-cloudcontrol-cloudformation-lambda-describetype-for-aws-lambda-layerversion.md is about DescribeType's Schema member. Both causes must be closed before this issue is submitted.

Cause 1 of 2: AWS::Lambda::LayerVersionPermission reaches CREATE_COMPLETE but never adds the statement to the layer version's resource policy.
AWS: a stack that declares AWS::Lambda::LayerVersion plus AWS::Lambda::LayerVersionPermission (LayerVersionArn = Fn::GetAtt of the layer, Action "lambda:GetLayerVersion", Principal = an account id) performs the equivalent of lambda:AddLayerVersionPermission on that layer version while creating the resource. Smithy (lambda): AddLayerVersionPermission binds PUT /2018-10-31/layers/{LayerName}/versions/{VersionNumber}/policy and GetLayerVersionPolicy binds GET on the same path, returning Policy as the JSON policy document. After CREATE_COMPLETE, GetLayerVersionPolicy(LayerName, VersionNumber) succeeds and its Policy holds exactly one Statement whose Action is "lambda:GetLayerVersion", whose Principal is {"AWS": "arn:<partition>:iam::<account-id>:root"} when the template's Principal is a bare 12-digit account id, and whose Effect is "Allow"; recorded behavior only for the physical id: Ref of the LayerVersionPermission resource is "<LayerVersionArn>#<Sid>" of that statement.
Emulator: the stack does reach CREATE_COMPLETE and the layer itself reads back correctly (ListLayerVersions shows exactly the one version, GetLayerVersionByArn returns the declared Description and CompatibleRuntimes, and the GetAtt LayerVersionArn matches), but the very next GetLayerVersionPolicy on that layer version is refused with HTTP 404 ResourceNotFoundException — no statement was ever written. The resource is therefore reported created while its only effect was skipped.
Why: a client that grants cross-account or in-account access to a published layer through CloudFormation gets a stack that reports success and a layer nobody can actually GetLayerVersion on; every downstream read of the grant (GetLayerVersionPolicy, and the Ref used to address the statement) fails, and the subsequent update that is supposed to *drop* only the grant cannot be distinguished from the create that never made it.
Fix: the CloudFormation resource handler for AWS::Lambda::LayerVersionPermission — its create action must write the statement into the Lambda layer-version policy state (the same state GetLayerVersionPolicy/AddLayerVersionPermission read and write) and return the "<LayerVersionArn>#<Sid>" physical id as Ref; its delete action must remove just that statement, leaving the layer version untouched.
Traces: cloudformation__lambda.deploy-lambda-layerversionpermission-round-trip (the check errors at the first GetLayerVersionPolicy, immediately after the CREATE_COMPLETE assertion and the layer read-back both pass).

Cause 2 of 2: GetLayerVersionPolicy's refusal for a layer version that has no resource policy uses the wrong error message.
AWS: GetLayerVersionPolicy on a layer version with no resource policy answers HTTP 404 with error code ResourceNotFoundException and the message "Layer version <layerVersionArn> does not have any resource policy." — the fixed text is "Layer version " … " does not have any resource policy." and the only variable part is the layer version ARN, built from the request's LayerName and VersionNumber together with the partition, region and account of the caller. (Recorded behavior; Smithy models ResourceNotFoundException with httpError 404 for this operation but does not fix the message text.)
Emulator: same status and code, but the message is the generic "No policy is associated with the given resource." — none of AWS's fixed text, and it names no layer version at all.
Why: clients and the CDK/CloudFormation layers above them match on this message to tell "this layer version has no policy yet" apart from "this layer version does not exist"; a generic message that omits the ARN breaks that discrimination and breaks log/alarm matching on the documented wording.
Fix: the GetLayerVersionPolicy handler's not-found path in the Lambda service — render the message from the resolved layer version ARN instead of a static string.
Traces: cloudformation__lambda.deploy-lambda-layerversionpermission-round-trip (the emulator's wording is the text of the ResourceNotFoundException the check reports; the AWS wording is the one the same check asserts later, after the permission-dropping update).

## Evidence
Failing check: [error] cloudformation__lambda.deploy-lambda-layerversionpermission-round-trip

Replay output:
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetLayerVersionPolicy operation: No policy is associated with the given resource.

Cause 1 — expected vs actual:
  expected: GetLayerVersionPolicy(LayerName=<layer>, VersionNumber=1) -> 200 with Policy whose Statement == [ {Action: "lambda:GetLayerVersion", Principal: {"AWS": "arn:<partition>:iam::<account>:root"}, Effect: "Allow"} ], and stack output Ref(LayerPermission) == "<LayerVersionArn>#<Sid>"
  actual:   GetLayerVersionPolicy -> 404 ResourceNotFoundException (no policy exists), although the stack reported CREATE_COMPLETE and GetLayerVersionByArn/ListLayerVersions returned the layer version itself correctly.

Cause 2 — expected vs actual (message text for the no-policy case):
  expected: 404 ResourceNotFoundException, message "Layer version <layerVersionArn> does not have any resource policy."  (fixed text: "Layer version " / " does not have any resource policy."; variable: the layer version ARN derived from the request's LayerName + VersionNumber and the caller's partition/region/account)
  actual:   404 ResourceNotFoundException, message "No policy is associated with the given resource."

## Steps to Reproduce
1. Create an S3 bucket and put a zip containing python/<file>.py at key layer.zip.
2. CreateStack with a template declaring:
   - Layer: AWS::Lambda::LayerVersion { LayerName: <name>, Description: "sim2real layer", CompatibleRuntimes: [python3.13], Content: {S3Bucket, S3Key: layer.zip} }
   - LayerPermission: AWS::Lambda::LayerVersionPermission { LayerVersionArn: Fn::GetAtt [Layer, LayerVersionArn], Action: "lambda:GetLayerVersion", Principal: <caller account id> }
   - Outputs: LayerArnOut = GetAtt Layer.LayerVersionArn, PermissionIdOut = Ref LayerPermission
3. Wait for CREATE_COMPLETE (it is reached).
4. Call lambda GetLayerVersionPolicy(LayerName=<name>, VersionNumber=1).
   Cause 1: it is refused 404 ResourceNotFoundException instead of returning the one Allow statement; Ref(LayerPermission) cannot be checked against the statement Sid.
   Cause 2: the refusal message is "No policy is associated with the given resource." instead of "Layer version <layerVersionArn> does not have any resource policy."
5. (Rest of the check, unreached) UpdateStack with the same template minus LayerPermission -> UPDATE_COMPLETE, GetLayerVersionPolicy must then be refused with the AWS message above while GetLayerVersionByArn still returns the same version and CreatedDate; DeleteStack then removes the layer version.
