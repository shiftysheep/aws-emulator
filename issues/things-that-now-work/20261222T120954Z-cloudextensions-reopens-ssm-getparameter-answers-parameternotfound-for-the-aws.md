Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudextensions.extension-role-denies-parameter-outside-its-policy cloudextensions.parameter-served-through-runtime-layer cloudextensions.runtime-rejects-call-after-entry-deleted cloudextensions.runtime-rejects-unknown-profile
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: ssm|GetParameter|ParameterNotFound
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: b973356450f9e73058db4058cedc46e43ed691ef

# REOPENS: SSM GetParameter answers ParameterNotFound for the AWS-published /aws/service/aws-cloudextensions/lambda-layer-x86_64 public parameter, so every CloudExtensions runtime-layer check dies on its first layer lookup

> _Note: this issue was identified against the code base at commit `b973356450f9e73058db4058cedc46e43ed691ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParameter

## Description
REOPENS 20261123T172625Z-iam-lambda-logs-secretsmanager-ssm-reopens-ssm-getparameter-answers-parameternotfound-for-the-aws.md: its fix left the call refused. That issue (Issue-Key ssm|GetParameter|ParameterNotFound) claimed the GetParameter read path and the parameter-store state behind the AWS-published, account-agnostic /aws/service hierarchy would seed and serve the layer-ARN public parameters read-only; a read of another published name in that same hierarchy — the CloudExtensions runtime layer's — is still refused with ParameterNotFound. This is not a new defect, it is that one still open for this name.

Cause 1 of 1: the AWS-published public parameter that carries the CloudExtensions runtime Lambda layer ARN, /aws/service/aws-cloudextensions/lambda-layer-<arch> (the checks read the x86_64 segment), is not served, so no scenario that attaches the CloudExtensions runtime layer to a function can be set up at all. Failing checks: cloudextensions.extension-role-denies-parameter-outside-its-policy, cloudextensions.parameter-served-through-runtime-layer, cloudextensions.runtime-rejects-call-after-entry-deleted, cloudextensions.runtime-rejects-unknown-profile (all verdict: error).

AWS: GetParameter is a read of the AWS-published public-parameter namespace rooted at /aws/service/*, readable by any caller in any account without having written anything. For the CloudExtensions runtime layer AWS answers HTTP 200 with a Parameter whose Type is "String" and whose Value is the Region's current layer-version ARN of the runtime layer — of the form arn:aws:lambda:<region>:<aws-owned-account-id>:layer:<layer-name>:<version>, which is exactly the shape one of the checks asserts (regex arn:aws:lambda:<ctx.region>:\d{12}:layer:[A-Za-z0-9_-]+:\d+) — and that ARN is accepted by Lambda CreateFunction's Layers. The Region, owning account id, layer name and version are per-Region published values filling that template, never literals of one run. Smithy (services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json): GetParameter.Name @required, target PSParameterName @length 1..2048; modeled errors InternalServerError (500), InvalidKeyId (400), ParameterNotFound (httpError 400 / awsQueryError httpResponseCode 404), ParameterVersionNotFound (400). ParameterNotFound is the refusal for a name that does not exist, so AWS never raises it for a name it publishes. AWS publishes no Message for ParameterNotFound, so the empty message is NOT the divergence — the refusal itself is. Recorded behavior only for the exact set of names published under this path.

Emulator: ssm.GetParameter(Name="/aws/service/aws-cloudextensions/lambda-layer-x86_64") is refused with Error.Code ParameterNotFound and an empty Message ("An error occurred (ParameterNotFound) when calling the GetParameter operation:"), exactly as if the caller had asked for a parameter it never created; no Parameter member is returned. In cloudextensions.extension-role-denies-parameter-outside-its-policy this is provably the failing call: it is the check's first GetParameter, reached only after its own put_parameter, IAM role, profile and profile-entry setup have all succeeded (the parameter ARNs it uses earlier are composed, not read). The other three checks fail with the identical signature at the same lookup. Because the lookup dies, nothing downstream of it runs: no function is created with the runtime layer, and the entire CloudExtensions runtime/data plane (parameter served on the runtime's local interface, GetParameters batch with InvalidParameters, the execution role's AccessDeniedException on a parameter outside its policy, the 502 BadGatewayException/PROFILE_NOT_FOUND refusal for an unknown profile, and the refusal after a profile entry is deleted) is never exercised.

Why: resolving the runtime layer from this public parameter is the documented, Region-portable way to attach the CloudExtensions runtime to a function instead of hard-coding a Region- and version-bound layer ARN, and it is what the console snippets, CloudFormation templates and IaC emit. Against the emulator every such client fails on its first call with a not-found for a parameter that exists in every real Region, and cannot distinguish "this Region publishes no such layer" from "this store serves no public parameters at all", so no fallback keyed on that difference can work.

Fix: the ssm crate's parameter state that backs the read-only AWS-published /aws/service hierarchy, plus the GetParameter/GetParameters/GetParametersByPath read paths that resolve against it — seed and serve this name (read-only, not account-owned) with Type "String" and a layer-version ARN the lambda crate's CreateFunction accepts in Layers, and join that ARN to the lambda crate's layer state so GetLayerVersionByArn resolves it. Related but distinct and not covering this name: fixed 20261108T222044Z-autoscaling-ec2-ecs-ssm-getparameter-answers-parameternotfound-for.md and 20261211T223358Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-the-cdk-storage-estate-cannot-deploy-ssm-serves.md (AMI rows), open 20261220T005249Z-ssm-public-parameter-catalog-omits-published-ami-rows.md and 20261216T215252Z-eks-ssm-the-eks-optimized-ami-public-parameter.md (AMI rows again); none names the aws-cloudextensions layer parameter or these checks, and the suite marked none of these four checks as owned.

Traces: cloudextensions.extension-role-denies-parameter-outside-its-policy, cloudextensions.parameter-served-through-runtime-layer, cloudextensions.runtime-rejects-call-after-entry-deleted, cloudextensions.runtime-rejects-unknown-profile.

## Evidence
Replay of simparity-behavioral-aws-v1, service heading '### cloudextensions' (4/13 passed):

[error] cloudextensions.extension-role-denies-parameter-outside-its-policy
  botocore.errorfactory.ParameterNotFound: An error occurred (ParameterNotFound) when calling the GetParameter operation:
[error] cloudextensions.parameter-served-through-runtime-layer
  botocore.errorfactory.ParameterNotFound: An error occurred (ParameterNotFound) when calling the GetParameter operation:
[error] cloudextensions.runtime-rejects-call-after-entry-deleted
  botocore.errorfactory.ParameterNotFound: An error occurred (ParameterNotFound) when calling the GetParameter operation:
[error] cloudextensions.runtime-rejects-unknown-profile
  botocore.errorfactory.ParameterNotFound: An error occurred (ParameterNotFound) when calling the GetParameter operation:

The failing call in each is the runtime-layer lookup, e.g.
  _LAYER_PARAMETER = "/aws/service/aws-cloudextensions/lambda-layer-x86_64"
  layer = ssm.get_parameter(Name=_LAYER_PARAMETER)["Parameter"]["Value"]
  assert re.fullmatch(rf"arn:aws:lambda:{ctx.region}:\d{{12}}:layer:[A-Za-z0-9_-]+:\d+", layer)
whose value is then passed to lam.create_function(..., Layers=[layer]).

Expected (AWS): HTTP 200 with Parameter {Name: the requested path echoed verbatim, Type: "String", Value: the Region's current CloudExtensions runtime layer-version ARN of the form arn:aws:lambda:<region>:<aws-owned-account-id>:layer:<layer-name>:<version>}.
Actual (emulator): a refusal with Error.Code ParameterNotFound and an empty Message, with no Parameter member — the same answer the store gives for a name nobody ever wrote.

The requested Name is the only variable part of the refusal; AWS publishes no fixed Message text for ParameterNotFound, so the requirement violated is that the published name is refused at all, not the wording. The Region, owning account id, layer name and version in the expected Value are per-Region published values filling the ARN template, not literals.

Because the lookup is the gate, the assertions behind it never grade: GetParameter through the runtime's local interface returning Name/Value/Type "String"/Version 1 and the same ARN SSM reports; a batch GetParameters returning only the existing parameter's value with InvalidParameters naming exactly the absent one; the execution-role denial with HTTP 400, code AccessDeniedException and the message template "User: arn:aws:sts::..." + " is not authorized to perform: ssm:GetParameter on resource: arn:aws:ssm:..." + " because no identity-based policy allows the ssm:GetParameter action"; and the unknown-profile refusal with HTTP 502 and body {"__type": "BadGatewayException", "message": "The runtime's profile doesn't exist. Check the profile the runtime is configured with.", "reason": "PROFILE_NOT_FOUND"}.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call ssm.get_parameter(Name="/aws/service/aws-cloudextensions/lambda-layer-x86_64"). Expect HTTP 200 with Parameter.Type "String" and Parameter.Value a lambda layer-version ARN (arn:aws:lambda:<region>:<12-digit aws-owned account>:layer:<name>:<version>); the emulator refuses with ParameterNotFound and an empty message and returns no Parameter.
3. Repeat for the arm64 segment ("/aws/service/aws-cloudextensions/lambda-layer-arm64") and with ssm.get_parameters_by_path(Path="/aws/service/aws-cloudextensions", Recursive=True) — AWS serves the published hierarchy, the emulator serves nothing.
4. With the ARN resolved, pass it in lambda CreateFunction Layers (Runtime python3.12, Architectures ["x86_64"], Environment AWS_CLOUDEXTENSIONS_PROFILE=<a cloudextensions profile with an aws:parameterstore entry approving parameterStoreRead>) and invoke a handler that reads a parameter on the runtime's local interface.
5. Re-replay the checks listed in trace_ids: cloudextensions.extension-role-denies-parameter-outside-its-policy, cloudextensions.parameter-served-through-runtime-layer, cloudextensions.runtime-rejects-call-after-entry-deleted, cloudextensions.runtime-rejects-unknown-profile.
