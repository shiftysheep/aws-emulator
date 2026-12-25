Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected ec2__imagebuilder.recipe-repeating-an-ami-watermark-name-rejected ec2__imagebuilder.s3-export-round-trips-vhd-vmdk-and-raw-disk-image-formats ec2__imagebuilder.recipe-version-naming-an-ami-deregistered-in-ec2-rejected
Issue-Key: ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2__imagebuilder.recipe-repeating-an-ami-watermark-name-rejected|run#13|AssertionError|raise AssertionError(f"a recipe naming one watermark twice was created: {made!r}")
Issue-Key: ec2__imagebuilder.s3-export-round-trips-vhd-vmdk-and-raw-disk-image-formats|run#7|KeyError|assert held[0]["accountId"] == ctx.account, (
Issue-Key: ec2__imagebuilder|DescribeImages|InvalidAMIID.NotFound
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# ec2__imagebuilder: 4 net-new divergences — launch template and duplicate-watermark validation missing, launchTemplateConfigurations omits accountId, and DescribeImages refuses a deregistered AMI id instead of returning an empty set

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionConfiguration

## Description
Four independent root causes across the Image Builder / EC2 boundary, each grounded in a failing check of this run.

Cause 1 of 4: CreateDistributionConfiguration does not check launchTemplateConfigurations[].launchTemplateId against EC2.
AWS: LaunchTemplateConfiguration.launchTemplateId is @required with pattern ^lt-[a-z0-9-_]{17}$ (Smithy: LaunchTemplateConfiguration.launchTemplateId) and Image Builder resolves it in EC2 at create time; a template id that was deleted in EC2 is refused with HTTP 400 and EC2's own error code `InvalidLaunchTemplateId.NotFound`, message "The specified launch template, with template ID <launchTemplateId>, does not exist." (recorded behavior only — the operation's modeled error list does not name it). Fixed text apart from the launch template id, which is the one the request named; nothing is stored, and a subsequent GetDistributionConfiguration on the name's ARN answers ResourceNotFoundException.
Emulator: accepts the request, HTTP 200, returning 'arn:aws:imagebuilder:<region>:<account>:distribution-configuration/<name>' for a configuration pointing at a launch template that does not exist.
Traces: ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected.

Cause 2 of 4: CreateImageRecipe accepts the same AMI watermark name twice.
AWS: "A list of AMI watermark names to attach to the output AMI. Names are case-sensitive. The recipe does not allow duplicate names." (Smithy doc: AmiWatermarksList, length 1..5). A recipe naming one watermark twice is refused with HTTP 400 `InvalidParameterValueException` and "The value supplied for parameter 'amiWatermarks[1]' is not valid. Duplicate watermark name: '<name>'." (recorded behavior only). Fixed text apart from the index of the duplicate entry and the duplicated watermark name, both taken from the request; the refused recipe must not be readable (GetImageRecipe answers ResourceNotFoundException).
Emulator: HTTP 200, the recipe is created and readable.
Traces: ec2__imagebuilder.recipe-repeating-an-ami-watermark-name-rejected.

Cause 3 of 4: GetDistributionConfiguration returns launchTemplateConfigurations entries with no accountId.
AWS: LaunchTemplateConfiguration.accountId — "The account ID that this configuration applies to" (Smithy, pattern ^[0-9]{12}$) — is defaulted by the service to the calling account when the create request omits it, so every stored entry reads back with accountId set.
Emulator: the stored entry carries only launchTemplateId; reading accountId raises KeyError, i.e. the member is absent from the response.
Why: a client that reads accountId off a distribution's launch template configuration (to decide whether distribution targets another account) gets nothing where AWS always supplies the owner.
Traces: ec2__imagebuilder.s3-export-round-trips-vhd-vmdk-and-raw-disk-image-formats.

Cause 4 of 4: after DeregisterImage, DescribeImages(ImageIds=[<that id>]) is refused instead of answering an empty Images set.
AWS: a deregistered AMI drops out of the account's describable images, and DescribeImages filtered on that id answers HTTP 200 with an empty `Images` list (recorded behavior: the check polls DescribeImages until `Images` is empty and that poll succeeds against AWS).
Emulator: answers HTTP 400 `InvalidAMIID.NotFound` "The image id '[<ami-id>]' does not exist" — services/service-com-amazonaws-ec2-amazonec2/src/ops/deregister_image.rs removes the record from `store.images` outright, so every later read of that id reads as a never-existing id.
Why: any client that confirms a deregistration by describing the AMI (including the EC2 waiters) sees a hard client error where AWS reports the image simply gone, so deregistration-confirmation loops fail instead of completing.
Fix: Cause 1 and 2 in the respective Image Builder create handlers' validation (ahead of the first write), Cause 3 in the distribution-configuration state/serializer that stores launch template configurations, Cause 4 in the EC2 DeregisterImage/DescribeImages state handling of a deregistered image id.
Traces: ec2__imagebuilder.recipe-version-naming-an-ami-deregistered-in-ec2-rejected.

## Evidence
Cause 1 expected: code 'InvalidLaunchTemplateId.NotFound', message "The specified launch template, with template ID <lt-id>, does not exist."; actual: AssertionError "expected a refusal, but the call succeeded: 'arn:aws:imagebuilder:us-west-2:<account>:distribution-configuration/<name>'".
Cause 2 expected: ('InvalidParameterValueException', "The value supplied for parameter 'amiWatermarks[1]' is not valid. Duplicate watermark name: '<name>'."); actual: AssertionError "a recipe naming one watermark twice was created: 'arn:aws:imagebuilder:us-west-2:<account>:image-recipe/<name>/3.0.0'".
Cause 3 expected: stored launchTemplateConfigurations[0] carries accountId == the caller's account; actual: KeyError 'accountId' on held[0] (member absent).
Cause 4 expected: DescribeImages(ImageIds=[deregistered]) -> 200 with Images == []; actual: ClientError (InvalidAMIID.NotFound) "The image id '[ami-...]' does not exist".

## Steps to Reproduce
1. ec2__imagebuilder.distribution-naming-a-launch-template-deleted-in-ec2-rejected: create an EC2 launch template, delete it, then CreateDistributionConfiguration naming it in launchTemplateConfigurations.
2. ec2__imagebuilder.recipe-repeating-an-ami-watermark-name-rejected: CreateImageRecipe with amiWatermarks listing one name twice.
3. ec2__imagebuilder.s3-export-round-trips-vhd-vmdk-and-raw-disk-image-formats: create a distribution with an s3ExportConfiguration and one launchTemplateConfigurations entry, then GetDistributionConfiguration and read accountId.
4. ec2__imagebuilder.recipe-version-naming-an-ami-deregistered-in-ec2-rejected: RegisterImage, DeregisterImage, then poll DescribeImages(ImageIds=[that id]).
