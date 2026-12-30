Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2.replace-root-volume-refresh-with-an-override-lacking-image-id-rejected
Issue-Key: autoscaling__ec2.replace-root-volume-refresh-with-an-override-lacking-image-id-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling__ec2: StartInstanceRefresh accepts a ReplaceRootVolume refresh whose desired-configuration override lacks an ImageId instead of refusing it

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Cause 1 of 1 — a ReplaceRootVolume instance refresh is started for a desired configuration whose mixed-instances overrides are not all image-bearing.
AWS: recorded behavior only. StartInstanceRefresh with Strategy="ReplaceRootVolume" and a DesiredConfiguration.MixedInstancesPolicy whose Overrides list contains any entry without ImageId is refused with HTTP 400, Error.Code "ValidationError", and the message "The request isn't valid. All overrides in the mixed instances policy specified in the desired configuration must contain an image ID. Specify image IDs for each override and try again." The message is entirely fixed text — it interpolates nothing from the request. After the refusal DescribeInstanceRefreshes for the group returns an empty list, and the same call with an ImageId on every override is accepted and settles Successful.
Emulator: the refused call instead succeeds with HTTP 200 and returns an InstanceRefreshId, so the refresh begins.
Why: a client relying on AWS's gate gets a root-volume refresh running against a desired configuration AWS rejects — instance types with no image to replace onto are included, and the caller's error handling for this ValidationError never runs. Because the call succeeds, the group's refresh history also diverges (an extra refresh exists where AWS records none).
Fix: the validation in StartInstanceRefresh's handler must check, for Strategy="ReplaceRootVolume", that every DesiredConfiguration.MixedInstancesPolicy override carries an ImageId, and refuse with the message above before creating any refresh record.
Traces: autoscaling__ec2.replace-root-volume-refresh-with-an-override-lacking-image-id-rejected

Note: the same defect is reached by the autoscaling-only check autoscaling.root-volume-refresh-with-an-override-lacking-an-image-rejected, filed under the autoscaling service in a separate issue because an issue carries one service token; both should close with the same handler fix.

## Evidence
Expected: ('ValidationError', "The request isn't valid. All overrides in the mixed instances policy specified in the desired configuration must contain an image ID. Specify image IDs for each override and try again."), followed by DescribeInstanceRefreshes(AutoScalingGroupName=<group>) == [].
Actual: AssertionError: expected the call to be refused, but it succeeded: {'InstanceRefreshId': <uuid>, 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', ...}, 'RetryAttempts': 0}}

## Steps to Reproduce
1. Create a launch template with an ImageId and an Auto Scaling group from it; wait for one InService instance.
2. Call StartInstanceRefresh(AutoScalingGroupName=<group>, Strategy="ReplaceRootVolume", DesiredConfiguration={"MixedInstancesPolicy": {"LaunchTemplate": {"LaunchTemplateSpecification": <spec>, "Overrides": [{"InstanceType": <t1>, "ImageId": <ami>}, {"InstanceType": <t2>}]}}}) — the second override deliberately has no ImageId.
3. Observe HTTP 200 with an InstanceRefreshId instead of the ValidationError, and a refresh present in DescribeInstanceRefreshes.
