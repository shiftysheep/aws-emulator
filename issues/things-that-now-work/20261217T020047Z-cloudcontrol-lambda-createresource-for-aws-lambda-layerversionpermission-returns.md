Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__lambda.cloudcontrol-patch-of-layer-version-permission-rejected-and-lambda-policy-kept
Issue-Key: cloudcontrol__lambda.cloudcontrol-patch-of-layer-version-permission-rejected-and-lambda-policy-kept|run#14|AssertionError|assert isinstance(grant_id, str) and grant_id.startswith(version_arn), (
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol__lambda: CreateResource for AWS::Lambda::LayerVersionPermission returns a bare UUID as Identifier instead of an id naming the layer version

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
ONE net-new root cause.

Cause 1 of 1: the grant's primary identifier does not name the layer version it is attached to.
AWS: ProgressEvent.Identifier is "the primary identifier for the resource" (Smithy: com.amazonaws.cloudcontrol#ProgressEvent.Identifier, target Identifier, @length(1,1024), @pattern ^.+$). For AWS::Lambda::LayerVersionPermission that identifier is built from the layer version ARN the grant was made on — it begins with arn:<partition>:lambda:<region>:<account>:layer:<layer name>:<version> — because the grant has no existence apart from that layer version and the ARN is the only way to address it.
Emulator: the create reports a bare UUID ('b095df3b-27f3-4f18-8600-dd5c44152641'), which carries neither the layer version ARN nor the statement id.
Why: the identifier is the handle every later GetResource/DeleteResource uses and the value callers store alongside the layer. A UUID that names no layer version cannot be correlated with the Lambda resource policy the grant lives in, so a caller holding several grants cannot tell which layer version each belongs to, and nothing outside the emulator's own store can resolve it.
Fix: the AWS::Lambda::LayerVersionPermission create handler's identifier projection, which must derive the primary identifier from the LayerVersionArn in the desired state (and the statement id it creates).
Traces: cloudcontrol__lambda.cloudcontrol-patch-of-layer-version-permission-rejected-and-lambda-policy-kept.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1). The layer name, version and uuid below are per-run fill-ins of the template.

cloudcontrol__lambda.cloudcontrol-patch-of-layer-version-permission-rejected-and-lambda-policy-kept: AssertionError "the grant's identifier does not name its layer version: 'b095df3b-27f3-4f18-8600-dd5c44152641'". The check publishes a layer version with lambda.publish_layer_version, asserts its ARN has the form arn:<partition>:lambda:<region>:<account>:layer:<layer>:<version>, then requires the Identifier of the Cloud Control create to start with that ARN. The check's later assertion — that UpdateResource on the grant is ('UnsupportedActionException', 'Resource type AWS::Lambda::LayerVersionPermission does not support UPDATE action') and the Lambda policy keeps its statement — is not reached.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), lam = boto3.client("lambda", endpoint_url=<emulator>).

1. arn = lam.publish_layer_version(LayerName="<layer>", Content={"ZipFile": <zip>})["LayerVersionArn"].
2. cc.create_resource(TypeName="AWS::Lambda::LayerVersionPermission", DesiredState=json.dumps({"LayerVersionArn": arn, "Action": "lambda:GetLayerVersion", "Principal": "<account>"})) and poll to SUCCESS → the ProgressEvent Identifier must start with that layer version ARN; observed a bare UUID.
