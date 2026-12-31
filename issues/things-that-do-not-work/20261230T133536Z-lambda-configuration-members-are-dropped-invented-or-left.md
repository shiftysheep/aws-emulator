Issue-Source: trace-sweep-divergence
Issue-Trace: esm-sqs-to-tenant-isolated-function
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: esm-sqs-to-tenant-isolated-function lambda-ephemeral-storage-minimum-publish-on-create-and-environment-clearing lambda-existing-function-runtime-updates-to-python37-and-ruby33 lambda-runtime-changes-across-families-and-to-deprecated-runtimes lambda-function-code-from-versioned-s3-bucket-and-missing-sources lambda-update-configuration-absent-network-refusals lambda-configuration-members-bounds-and-revision-preconditions
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LoggingConfig.ApplicationLogLevel
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LoggingConfig.LogFormat
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LoggingConfig.SystemLogLevel
Issue-Key: lambda|UpdateFunctionConfiguration|2xx->2xx|$.Environment
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.Environment
Issue-Key: lambda|UpdateFunctionConfiguration|2xx->2xx|$.RuntimeVersionConfig.RuntimeVersionArn
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.RuntimeVersionConfig
Issue-Key: lambda|GetFunction|2xx->2xx|$.Configuration.RuntimeVersionConfig.RuntimeVersionArn
Issue-Key: lambda|UpdateFunctionConfiguration|2xx->2xx|$.VpcConfig.VpcId
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.VpcConfig.VpcId
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|$.Type
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|$.message
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: configuration members are dropped, invented or left unvalidated on write and read

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFunctionConfiguration

## Description
9 causes. Several FunctionConfiguration members are not round-tripped faithfully: some requested members are discarded, some response members are synthesised where AWS omits them, and one documented refusal is not applied at all. All of these are read back through GetFunctionConfiguration / GetFunction, so a client cannot trust the configuration it reads.

Cause 1 of 9: LoggingConfig is not applied.
AWS: Smithy: CreateFunction/UpdateFunctionConfiguration take LoggingConfig {LogFormat (enum Text|JSON), ApplicationLogLevel, SystemLogLevel, LogGroup}; GetFunctionConfiguration returns it. With LogFormat 'JSON' the response carries LogFormat 'JSON', ApplicationLogLevel 'INFO' and SystemLogLevel 'INFO'.
Emulator: returns LogFormat 'Text' and omits ApplicationLogLevel and SystemLogLevel.
Why: the function's log format and levels are a configured behaviour; a client reading the configuration back believes its JSON-logging request was not applied (and it was not).
Fix: the CreateFunction/UpdateFunctionConfiguration handlers' LoggingConfig persistence.
Traces: esm-sqs-to-tenant-isolated-function#task#7.

Cause 2 of 9: UpdateFunctionConfiguration drops an Environment it accepted.
AWS: the response carries Environment {Variables: {<name>: <value>}, Error: null} as applied.
Emulator: omits `Environment` entirely.
Why: the caller cannot confirm its variables were stored, and a subsequent read shows none (cause 3).
Fix: the UpdateFunctionConfiguration handler's Environment persistence/serialization.
Traces: lambda-ephemeral-storage-minimum-publish-on-create-and-environment-clearing#task#20.

Cause 3 of 9: GetFunctionConfiguration reads back no Environment.
AWS: Environment {Variables: {...}, Error: null}.
Emulator: `Environment` absent.
Why: the variables the function runs with are invisible; an operator cannot audit them.
Fix: the function configuration state / GetFunctionConfiguration serializer.
Traces: lambda-ephemeral-storage-minimum-publish-on-create-and-environment-clearing#task#21 (cluster of 2: also task#22).

Cause 4 of 9: UpdateFunctionConfiguration invents a RuntimeVersionConfig for a runtime that has none.
AWS: Smithy: FunctionConfiguration.RuntimeVersionConfig {RuntimeVersionArn, Error}. For a function moved to a deprecated runtime the recorded response has RuntimeVersionConfig.RuntimeVersionArn absent.
Emulator: emits a synthesised 'arn:aws:lambda:<region>::runtime:<hash>'.
Why: the member is how a client tells a managed-runtime-version-pinned function from one without; inventing it makes every function look pinned.
Fix: the UpdateFunctionConfiguration response serializer - only emit RuntimeVersionConfig where the runtime has a managed version.
Traces: lambda-existing-function-runtime-updates-to-python37-and-ruby33#task#5 (cluster of 4: also lambda-runtime-changes-across-families-and-to-deprecated-runtimes#task#39,#41,#43).

Cause 5 of 9: GetFunctionConfiguration reads back that invented RuntimeVersionConfig.
AWS: `RuntimeVersionConfig` absent for such a function.
Emulator: the whole object present with the synthesised ARN.
Why: as cause 4.
Fix: the GetFunctionConfiguration serializer / the stored configuration.
Traces: lambda-existing-function-runtime-updates-to-python37-and-ruby33#task#6 (cluster of 4: also lambda-runtime-changes-across-families-and-to-deprecated-runtimes#task#40,#42,#44).

Cause 6 of 9: GetFunction reports a RuntimeVersionArn that does not correspond to the function's runtime.
AWS: Configuration.RuntimeVersionConfig.RuntimeVersionArn is the managed runtime version ARN for the function's runtime - the same ARN for every function on that runtime in that region.
Emulator: returns a different hash from the one the same runtime reports elsewhere in the corpus.
Why: a client that keys a runtime-version rollout on that ARN sees functions on one runtime reporting different versions.
Fix: the runtime-version ARN derivation shared by the configuration serializers (one ARN per runtime/region, not per function).
Traces: lambda-function-code-from-versioned-s3-bucket-and-missing-sources#task#33.

Cause 7 of 9: UpdateFunctionConfiguration omits VpcConfig.VpcId for a function with no VPC.
AWS: Smithy: VpcConfigResponse {SubnetIds, SecurityGroupIds, VpcId, Ipv6AllowedForDualStack}. When no VPC is attached the response still carries VpcId as the empty string.
Emulator: omits `VpcConfig.VpcId`.
Why: a client that reads VpcConfig.VpcId unconditionally (the member is always present on AWS) gets a null where AWS returns ''.
Fix: the UpdateFunctionConfiguration response serializer - emit VpcId as '' when unset.
Traces: lambda-update-configuration-absent-network-refusals#task#7.

Cause 8 of 9: GetFunctionConfiguration omits the same member.
AWS: VpcConfig.VpcId = ''.
Emulator: absent.
Why: as cause 7.
Fix: the GetFunctionConfiguration response serializer.
Traces: lambda-update-configuration-absent-network-refusals#task#8.

Cause 9 of 9: UpdateFunctionConfiguration accepts a role Lambda cannot assume.
AWS: 400 InvalidParameterValueException with `Type` = 'User' and `message` = 'The role defined for the function cannot be assumed by Lambda.' - fixed text, no request-derived part.
Emulator: 200, and the role is committed (see the state issue filed alongside this one).
Why: the misconfiguration surfaces only at invoke time instead of at configuration time, and the function's stored Role is one AWS would never have accepted.
Fix: the UpdateFunctionConfiguration handler's role validation.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#19.

## Evidence
Cause 1: expected `$.LoggingConfig.LogFormat` 'JSON' with ApplicationLogLevel/SystemLogLevel 'INFO'; actual 'Text' with both absent.
Causes 2-3: expected `$.Environment` {'Variables': {'MODE': 'probe'}, 'Error': None}; actual absent.
Causes 4-5: expected `$.RuntimeVersionConfig`/`.RuntimeVersionArn` absent; actual 'arn:aws:lambda:us-west-2::runtime:<hash>'.
Cause 6: expected `$.Configuration.RuntimeVersionConfig.RuntimeVersionArn` the runtime's managed ARN; actual a different hash.
Causes 7-8: expected `$.VpcConfig.VpcId` ''; actual absent.
Cause 9: expected 400 / `Type` 'User' / 'The role defined for the function cannot be assumed by Lambda.'; actual 200 with no error members.

## Steps to Reproduce
Replay esm-sqs-to-tenant-isolated-function step task#7; lambda-ephemeral-storage-minimum-publish-on-create-and-environment-clearing steps task#20 and task#21; lambda-existing-function-runtime-updates-to-python37-and-ruby33 steps task#5 and task#6; lambda-function-code-from-versioned-s3-bucket-and-missing-sources step task#33; lambda-update-configuration-absent-network-refusals steps task#7 and task#8; lambda-configuration-members-bounds-and-revision-preconditions step task#19.
