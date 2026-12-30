Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__lambda.signature-validation-errors-meters-warn-deploys-not-enforce-refusals-rejected
Issue-Key: cloudwatch__lambda.signature-validation-errors-meters-warn-deploys-not-enforce-refusals-rejected|_latency#32|AssertionError|raise AssertionError(f"SignatureValidationErrors had no datapoint within {cap:.0f}s")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# cloudwatch__lambda: the AWS/Lambda SignatureValidationErrors metric is never published, so a code-signing WARN deploy emits no datapoint

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
Cause 1 of 1: a function whose code-signing configuration is in WARN mode deploys an unsigned/invalid-signature package, which AWS meters but does not refuse — and the meter never appears.
AWS: recorded behavior only (the metric is not described by the Smithy model). When a code-signing configuration's UntrustedArtifactOnDeployment is Warn, CreateFunction/UpdateFunctionCode with a failing signature SUCCEEDS and Lambda publishes the AWS/Lambda metric SignatureValidationErrors (dimension FunctionName) for that deployment; Enforce mode instead refuses the call. The check reads the metric back through CloudWatch and requires at least one datapoint.
Emulator: no datapoint is ever returned for SignatureValidationErrors within the poll window, so the WARN-vs-Enforce differential cannot be observed (AssertionError: SignatureValidationErrors had no datapoint within 5s).
Why: a client that monitors signature failures on warn-mode functions sees a permanently empty metric and will conclude every deployment was correctly signed; dashboards and alarms built on SignatureValidationErrors never fire.
Fix: the Lambda code-signing deployment path must emit the AWS/Lambda SignatureValidationErrors datapoint into the emulator's CloudWatch metric state when a Warn-mode signature check fails.
Traces: cloudwatch__lambda.signature-validation-errors-meters-warn-deploys-not-enforce-refusals-rejected.

## Evidence
AssertionError: SignatureValidationErrors had no datapoint within 5s — the CloudWatch read for namespace AWS/Lambda, metric SignatureValidationErrors, dimension FunctionName=<function> returned no datapoints after a Warn-mode deploy of a package with a failing signature.

## Steps to Reproduce
1. Create a code-signing configuration with UntrustedArtifactOnDeployment=Warn and attach it to a function.
2. Deploy a package whose signature does not validate (the call should succeed).
3. Poll CloudWatch GetMetricStatistics/GetMetricData for AWS/Lambda SignatureValidationErrors with dimension FunctionName=<function>.
