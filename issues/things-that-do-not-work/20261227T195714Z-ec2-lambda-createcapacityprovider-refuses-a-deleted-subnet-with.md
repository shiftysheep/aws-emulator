Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__lambda.capacity-provider-naming-a-deleted-subnet-rejected
Issue-Key: ec2__lambda.capacity-provider-naming-a-deleted-subnet-rejected|run#32|AssertionError|assert (code, msg) == ("InvalidParameterValueException", _BAD_SUBNETS_MSG), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 1e14d6ef4b11b0042418a8247aa6f6f87c36d95f

# ec2__lambda: CreateCapacityProvider refuses a deleted subnet with the raw DescribeSubnets relay text instead of the published 'One or more subnet IDs are invalid' message

> _Note: this issue was identified against the code base at commit `1e14d6ef4b11b0042418a8247aa6f6f87c36d95f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCapacityProvider

## Description
One net-new root cause under the suite heading `### ec2__lambda`, grounded in the failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: CreateCapacityProvider's refusal message for an invalid/deleted subnet is the relayed EC2 error text rather than Lambda's own wording ===
AWS: CreateCapacityProvider(CapacityProviderName, VpcConfig{SubnetIds,...}, PermissionsConfig) resolves the named subnets and, when one or more of them do not exist (here: a subnet created and then deleted in the same replay), refuses the call with HTTP 400 and error code InvalidParameterValueException carrying the single fixed message `One or more subnet IDs are invalid. Check that the IDs are correct and try again.` (Smithy: CreateCapacityProvider -> errors InvalidParameterValueException [httpError 400], CapacityProviderLimitExceededException, ResourceConflictException, TooManyRequestsException, ServiceException; input VpcConfig target CapacityProviderVpcConfig, @required; http POST /2025-11-30/capacity-providers, success code 202). That message is wholly fixed text: it names no subnet id, no count and no EC2 error code, so there are no variable parts taken from the request or from state. Recorded behavior only for the fact that the subnet's deletion — not merely a malformed id — is what triggers it.
Emulator: the same call is refused with error code InvalidParameterValueException (correct) but the message is the raw relay of its internal EC2 lookup: `Error occurred while DescribeSubnets. EC2 Error Code: InvalidSubnetID.NotFound. EC2 Error Message: The subnet ID '<subnet-id>' does not exist` — a different error-message template that additionally leaks the EC2 operation name, the EC2 error code and the offending id. (The id in the recorded run is a per-run value and is not part of the requirement; the template is.)
Why: a client that branches on, logs, or surfaces the refusal text for a capacity provider whose subnets have gone away sees an EC2-shaped sentence that AWS never emits for this operation. Anything matching AWS's documented sentence — operator runbooks, retry/repair logic that distinguishes 'bad subnet list' from a transient EC2 error, and test assertions — does not match, and the leaked 'Error occurred while DescribeSubnets' wording wrongly implies the EC2 call itself failed rather than that the request named an invalid subnet.
Fix: the Lambda crate's CreateCapacityProvider handler and its VpcConfig/SubnetIds validation — the subnet-resolution step must map any unresolved subnet id to Lambda's own InvalidParameterValueException message instead of propagating the EC2 client's error text into the response body. The HTTP status (400) and the error code are already correct; only the message rendering diverges.
Traces (check ids): ec2__lambda.capacity-provider-naming-a-deleted-subnet-rejected.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3764/4305 passed (87.4%). Under `### ec2__lambda` the single listed failure is the check in trace_ids, and the report marked it neither ALREADY FILED nor OWNED.

- [mismatch] ec2__lambda.capacity-provider-naming-a-deleted-subnet-rejected:
  `assert (code, msg) == ("InvalidParameterValueException", _BAD_SUBNETS_MSG)`
  AssertionError: CreateCapacityProvider with a deleted subnet answered 'InvalidParameterValueException': "Error occurred while DescribeSubnets. EC2 Error Code: InvalidSubnetID.NotFound. EC2 Error Message: The subnet ID 'subnet-0000000000000015b' does not exist"

- Expected (the check's `_BAD_SUBNETS_MSG`, i.e. AWS's text): `One or more subnet IDs are invalid. Check that the IDs are correct and try again.`
- Error code and HTTP status agree (InvalidParameterValueException / 400 per the Smithy model); only the message template diverges.
- The subnet id `subnet-0000000000000015b` in the recorded message is a per-run value of this emulator's id minting and is not a requirement; the requirement is the fixed sentence above, which carries no request- or state-derived parts at all.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. Minimal repro, in one region:
   a. ec2 CreateVpc(CidrBlock=10.73.0.0/16); CreateSubnet(CidrBlock=10.73.1.0/24) -> keep as the live subnet; CreateSubnet(CidrBlock=10.73.2.0/24) -> note its SubnetId, then DeleteSubnet on it.
   b. Create an IAM role Lambda can assume with the capacity-provider operator EC2 permissions (ec2:DescribeSubnets, ec2:RunInstances, ec2:CreateNetworkInterface, ...).
   c. lambda CreateCapacityProvider(CapacityProviderName=<unique>, VpcConfig={SubnetIds:[<live subnet>, <deleted subnet>], SecurityGroupIds:[<sg>]}, PermissionsConfig={...operator role...}).
3. Read the refusal: AWS answers HTTP 400, Error.Code InvalidParameterValueException, Error.Message exactly `One or more subnet IDs are invalid. Check that the IDs are correct and try again.`
4. Observe the emulator answers the same code with `Error occurred while DescribeSubnets. EC2 Error Code: InvalidSubnetID.NotFound. EC2 Error Message: The subnet ID '<id>' does not exist`.
5. Repeat with a syntactically valid but never-created subnet id to confirm the same single message is used for every unresolved-subnet case.
6. After the fix, re-replay the check in trace_ids.
