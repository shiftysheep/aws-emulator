Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-distribution-config-multi-region
Issue-Step: teardown#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-distribution-config-multi-region imagebuilder-ibp-traj-infra-config-before-instance-profile
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|GetDistributionConfiguration|4xx->4xx|$.message
Issue-Key: imagebuilder|CreateInfrastructureConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 377767450de5ffb06deb4260097befd835c1e553

# Image Builder error messages use emulator-invented wording instead of AWS text

> _Note: this issue was identified against the code base at commit `377767450de5ffb06deb4260097befd835c1e553`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
2 causes, both in the EC2 Image Builder error-message formatting used by the operation handlers. In both the HTTP status and the error class are already correct; only the `message` string diverges, because the emulator writes its own sentence instead of AWS's fixed template for that error class.

Cause 1 of 2 - GetDistributionConfiguration's not-found message does not use AWS's required-resource wording.
AWS: Smithy: GetDistributionConfiguration (GET /GetDistributionConfiguration, input member distributionConfigurationArn is @required with pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$); error com.amazonaws.imagebuilder#ResourceNotFoundException, httpError 404, doc 'At least one of the resources referenced by your request does not exist.' For a distribution configuration that does not exist, the recorded response is 404 with message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." The FIXED text of that template is "The following required resource '", then "' cannot be found: '", then "'." - including the single quotes and the trailing period. Its VARIABLE parts are two: the Image Builder resource type name being resolved ('DistributionConfiguration' for this operation) and the ARN taken verbatim from the request's distributionConfigurationArn query parameter. The ARN in any one recording is only a value filling that slot.
Emulator: answers 404 with the message "The resource ARN '<arn>' was not found." - a different sentence entirely. It keeps only the ARN slot and drops the resource-type name, which AWS always names in this error.
Why: a client that distinguishes which referenced resource is missing - Image Builder requests routinely reference an image recipe, an infrastructure configuration and a distribution configuration at once - reads the resource type out of this message, and here there is none to read. Callers matching AWS's message text (retry/cleanup logic that treats 'cannot be found' as already-deleted, test assertions, log scrapers) do not match at all, so the emulator's 404 is unusable for anything but a bare status check.
Fix: the GetDistributionConfiguration handler's resource-lookup path, where its ResourceNotFoundException message is built - it must emit AWS's required-resource template with the resource type and the requested ARN substituted in, not a locally worded sentence.
Traces: imagebuilder-distribution-config-multi-region#teardown#6.

Cause 2 of 2 - CreateInfrastructureConfiguration's invalid-parameter message does not use AWS's 'value supplied for parameter' wording.
AWS: Smithy: CreateInfrastructureConfiguration (PUT /CreateInfrastructureConfiguration, input member instanceProfileName is @required, @length min 1 max 256, pattern ^[\w+=,.@-]+$); error com.amazonaws.imagebuilder#InvalidParameterValueException, httpError 400, doc 'The value that you provided for the specified parameter is invalid.' When the named instance profile does not exist, the recorded response is 400 with message "The value supplied for parameter 'instanceProfileName' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again." The FIXED text is the prefix "The value supplied for parameter '", then "' is not valid. ", followed by the fixed reason sentence for this condition, "The provided instance profile does not exist. Please specify a different instance profile and try again." Its VARIABLE part is the offending input member name, taken from the request - instanceProfileName here, and the same template carries any other member name this operation rejects.
Emulator: answers 400 with "Invalid parameter value for instanceProfileName: The provided instance profile does not exist. Please specify a different instance profile and try again." It reproduces the reason sentence but replaces AWS's fixed prefix with its own 'Invalid parameter value for <member>:' form and drops the quoting around the member name.
Why: this is the error a caller hits when it creates an infrastructure configuration before the IAM instance profile has propagated, which is the normal ordering race in Image Builder setup. Retry logic keyed on AWS's prefix - the part that identifies WHICH parameter was rejected and in AWS's documented phrasing - does not fire, so the caller surfaces a hard failure instead of retrying, and any assertion on the AWS message text fails against a response that is otherwise correct.
Fix: the CreateInfrastructureConfiguration handler's instance-profile validation, where its InvalidParameterValueException message is composed - it must use AWS's 'The value supplied for parameter '<member>' is not valid. <reason>' template with the rejected member name substituted, rather than a local prefix.
Traces: imagebuilder-ibp-traj-infra-config-before-instance-profile#task#1.

Neither cause is covered by an existing open issue; the only related open wire issue in this corpus, 20261103T165236Z-logs-cloudwatch-logs-deleteloggroup-refuses-an-existing-log-group.md, is a CloudWatch Logs status divergence and owns a different replay key.

## Evidence
Cause 1 - imagebuilder-distribution-config-multi-region#teardown#6, GetDistributionConfiguration: status 404 expected and 404 returned, so the divergence is the message alone. $.message: expected "The following required resource 'DistributionConfiguration' cannot be found: '<distribution-configuration ARN from the request>'.", got "The resource ARN '<same ARN>' was not found." (divergence_key service=imagebuilder|GetDistributionConfiguration|status=404->404|keys=$.message). Expected fixed text: "The following required resource '" / "' cannot be found: '" / "'."; variable slots: the resource type name and the requested ARN.

Cause 2 - imagebuilder-ibp-traj-infra-config-before-instance-profile#task#1, CreateInfrastructureConfiguration: status 400 expected and 400 returned, divergence is the message alone. $.message: expected "The value supplied for parameter 'instanceProfileName' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again.", got "Invalid parameter value for instanceProfileName: The provided instance profile does not exist. Please specify a different instance profile and try again." (divergence_key service=imagebuilder|CreateInfrastructureConfiguration|status=400->400|keys=$.message). Expected fixed text: "The value supplied for parameter '" / "' is not valid. " plus the fixed reason sentence; variable slot: the rejected input member name.

Both error classes are modelled with the statuses the emulator already returns - ResourceNotFoundException httpError 404, InvalidParameterValueException httpError 400 - so only the message serialization is at fault.

## Steps to Reproduce
1. Replay fixture imagebuilder-distribution-config-multi-region through to teardown#6: GetDistributionConfiguration is called for a distribution configuration that has been deleted. Observe the 404 body's message is "The resource ARN '<arn>' was not found." where AWS returns "The following required resource 'DistributionConfiguration' cannot be found: '<arn>'."
2. Replay fixture imagebuilder-ibp-traj-infra-config-before-instance-profile to task#1: CreateInfrastructureConfiguration is called with an instanceProfileName that does not yet exist. Observe the 400 body's message is prefixed "Invalid parameter value for instanceProfileName: " where AWS prefixes "The value supplied for parameter 'instanceProfileName' is not valid. "
3. In both, compare only $.message - the HTTP status and error class already match the recording.
