Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-fpga-image-error-paths
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-fpga-image-error-paths ec2-image-store-restore-error-paths ec2-describe-images-malformed-owner-and-executable-by-rejected ec2-network-insights-path-destination-port-bound
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CopyFpgaImage|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CopyFpgaImage|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateStoreImageTask|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateStoreImageTask|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeImages|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateNetworkInsightsPath|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 62c91f1366a03d602b7b1a8c3e830cca4e175faf

# ec2 malformed-identifier and out-of-range refusals answer the wrong error code and wording (4 causes)

> _Note: this issue was identified against the code base at commit `62c91f1366a03d602b7b1a8c3e830cca4e175faf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyFpgaImage

## Description
Four net-new causes where the emulator refuses the right request with the wrong error code or the wrong sentence. The common fault is that syntactic validation of an identifier or a numeric bound is not performed as its own step: the emulator either skips straight to a resource lookup (and reports 'not found' for something that is not even a well-formed id) or emits a generic 'is not valid' sentence in place of AWS's specific one. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: CopyFpgaImage reports a malformed AFI id as not-found instead of malformed.
AWS: Smithy: CopyFpgaImage.SourceFpgaImageId (required, String) and SourceRegion (required); the operation declares no modelled errors, so the refusal is common-error shaped - recorded behavior only for the classification. EC2 checks the id's syntax before it looks anything up. Recorded response: HTTP 400, Code 'InvalidFpgaImageID.Malformed', Message "Image ID 'afi-0000000000deadbee' is invalid." - fixed text "Image ID '" ... "' is invalid.", with the quoted id taken verbatim from SourceFpgaImageId.
Emulator: HTTP 400 with Code 'InvalidFpgaImageID.NotFound' and Message "Image ID 'afi-0000000000deadbee' not found." - same template, but the malformed classification and the 'is invalid.' clause are replaced by the not-found ones.
Why: the two codes mean opposite things to a client. '.Malformed' is permanent and tells the caller to fix the id it constructed; '.NotFound' tells it the AFI was deleted or lives in another Region, so the caller retries, re-resolves, or fails over Regions forever on a request that can never succeed.
Fix: CopyFpgaImage's validation - validate SourceFpgaImageId's syntax (afi- prefix and suffix shape) and refuse with InvalidFpgaImageID.Malformed BEFORE the catalog lookup runs.
Traces: ec2-fpga-image-error-paths#task#1.

Cause 2 of 4: CreateStoreImageTask reports a malformed AMI id as not-found, and its message wraps the id in brackets.
AWS: Smithy: CreateStoreImageTask.ImageId -> ImageId (required). EC2 validates the id's syntax first. Recorded response: HTTP 400, Code 'InvalidAMIID.Malformed', Message "The image ID 'ami-0000000000deadbee' is malformed" - fixed text "The image ID '" ... "' is malformed" (no trailing period), with the quoted id taken verbatim from ImageId.
Emulator: HTTP 400 with Code 'InvalidAMIID.NotFound' and Message "The image id '[ami-0000000000deadbee]' does not exist" - wrong code, different sentence, lowercase 'id', and the id rendered as a bracketed list because the internal lookup takes a collection and its debug formatting leaks into the message.
Why: same permanent-vs-transient confusion as cause 1; additionally the bracketed rendering means a client that parses the id out of the message to log or retry extracts '[ami-...]' rather than the id.
Fix: CreateStoreImageTask's validation - validate ImageId's syntax and refuse with InvalidAMIID.Malformed before the image lookup, and format the id as a single value rather than as a collection.
Traces: ec2-image-store-restore-error-paths#task#1.

Cause 3 of 4: DescribeImages' invalid-owner message quotes the value with the wrong quote character.
AWS: Smithy: DescribeImages.Owners -> OwnerStringList (ec2 Query member name Owner.N); entries must be an account id, 'self', 'amazon' or 'aws-marketplace'. Recorded response: HTTP 400, Code 'InvalidParameterValue' (unchanged by the emulator), Message 'Invalid user id: "sim2real-owner"' - fixed text 'Invalid user id: ' followed by the rejected entry wrapped in DOUBLE quotes, the entry taken verbatim from the Owner.N (or ExecutableBy.N) member.
Emulator: same status and code, but Message "Invalid user id: 'sim2real-owner'" - the value is wrapped in single quotes.
Why: the message text is a requirement. EC2 is not uniform here (most id refusals use single quotes; this one uses double), so an emulator that normalizes every refusal to single quotes diverges exactly on the operations where AWS does not, and clients or conformance suites matching AWS's text fail.
Fix: DescribeImages' validation - the owner/executable-by refusal message in the operation's validation code must use double quotes around the rejected entry.
Traces: ec2-describe-images-malformed-owner-and-executable-by-rejected#task#2 (3 steps in the cluster: task#2, task#3, task#5).

Cause 4 of 4: CreateNetworkInsightsPath's out-of-range DestinationPort refusal drops the range from the message.
AWS: Smithy: CreateNetworkInsightsPath.DestinationPort -> Port with @range min 0 max 65535. Recorded response: HTTP 400, Code 'InvalidParameterValue' (unchanged by the emulator), Message 'DestinationPort (65536) is outside the allowed range of 0-65535' - fixed text '<MemberName> (' ... ') is outside the allowed range of <min>-<max>', where the member name is the rejected input member, the parenthesized number is the submitted value, and the bounds are the member's modelled @range.
Emulator: same status and code, but Message 'DestinationPort (65536) is not valid' - the whole 'is outside the allowed range of <min>-<max>' clause is replaced by a generic 'is not valid'.
Why: the message is a requirement and it is the only place the bound is reported. A caller (or an operator reading a log) is told the value is wrong but not what the legal range is, so it cannot correct the request without consulting the model.
Fix: CreateNetworkInsightsPath's validation - render @range violations with AWS's 'is outside the allowed range of <min>-<max>' clause using the member's modelled bounds, instead of the generic 'is not valid'.
Traces: ec2-network-insights-path-destination-port-bound#task#6 (2 steps in the cluster, with task#7).

Related open issues that do NOT cover these: 20261227T074755Z-ec2-refusals-answer-the-wrong-error-code-and--r2.md, 20261229T034022Z-ec2-parameter-refusal-error-codes-and-messages-do.md and 20261228T162313Z-ec2-elbv2-createnetworkinsightspath-refuses-a-load-balancer-arn.md concern other operations/members; none of these four steps is owned by an open issue.

## Evidence
Cause 1 - ec2-fpga-image-error-paths#task#1 (CopyFpgaImage): expected Code 'InvalidFpgaImageID.Malformed' / Message "Image ID 'afi-0000000000deadbee' is invalid."; actual Code 'InvalidFpgaImageID.NotFound' / Message "Image ID 'afi-0000000000deadbee' not found." (status 400 both sides).
Cause 2 - ec2-image-store-restore-error-paths#task#1 (CreateStoreImageTask): expected Code 'InvalidAMIID.Malformed' / Message "The image ID 'ami-0000000000deadbee' is malformed"; actual Code 'InvalidAMIID.NotFound' / Message "The image id '[ami-0000000000deadbee]' does not exist" (status 400 both sides).
Cause 3 - ec2-describe-images-malformed-owner-and-executable-by-rejected#task#2 (DescribeImages): expected Message 'Invalid user id: "sim2real-owner"' (double quotes); actual Message "Invalid user id: 'sim2real-owner'" (single quotes); status 400 and Code 'InvalidParameterValue' match. 3 affected steps (task#2, task#3, task#5).
Cause 4 - ec2-network-insights-path-destination-port-bound#task#6 (CreateNetworkInsightsPath): expected Message 'DestinationPort (65536) is outside the allowed range of 0-65535'; actual Message 'DestinationPort (65536) is not valid'; status 400 matches. 2 affected steps (task#6, task#7).

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-fpga-image-error-paths step task#1, fixture ec2-image-store-restore-error-paths step task#1, fixture ec2-describe-images-malformed-owner-and-executable-by-rejected step task#2, and fixture ec2-network-insights-path-destination-port-bound step task#6.
4. Each refusal returns the code/message quoted under Evidence instead of the recorded AWS code/message.
