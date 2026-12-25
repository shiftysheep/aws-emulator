Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-copy-ami-cross-region-workflow
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-copy-ami-cross-region-workflow ec2-copy-image-client-token-length-bound ec2-ami-copy-roundtrip
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CopyImage|4xx->2xx|$.Response
Issue-Key: ec2|CopyImage|4xx->2xx|status
Issue-Key: ec2|DescribeImages|2xx->2xx|$.DescribeImagesResponse.imagesSet.item.bootMode
Issue-Key: ec2|DescribeImages|2xx->2xx|$.DescribeImagesResponse.imagesSet.item.imdsSupport
Issue-Key: ec2|DeregisterImage|2xx->2xx|$.DeregisterImageResponse.deleteSnapshotResultSet
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8e2d8e30b540b02247b46c706613b151a1563434

# EC2 AMI copy and deregister: missing id validation and dropped response members

> _Note: this issue was identified against the code base at commit `8e2d8e30b540b02247b46c706613b151a1563434`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyImage

## Description
The AMI copy path accepts a malformed image id and the AMI it produces loses modeled image attributes, and DeregisterImage drops its snapshot-result member. Three causes, all in the image (AMI) operations.

Cause 1 of 3: CopyImage accepts a malformed SourceImageId instead of refusing it.
AWS: Smithy: CopyImage input SourceImageId is a required String; CopyImage declares no modeled errors, so the fault travels in the EC2 query Response.Errors.Error. The recording shows AWS refusing an id that is not a well-formed AMI id with HTTP 400, Code 'InvalidAMIID.Malformed', Message 'Invalid id: "ami-0123456789abcdef"'. Fixed text: 'Invalid id: "', '"'; the variable part is the SourceImageId exactly as it arrived in the request (a well-formed AMI id is 'ami-' plus 8 or 17 hex characters - the recorded value has 16, so it is malformed).
Emulator: answers HTTP 200 with a CopyImage result and no $.Response/Errors element at all - the copy is accepted and a new AMI id is minted from a source that cannot exist.
Why: a client that mistypes or truncates an AMI id gets a success and a phantom AMI instead of the malformed-id refusal, so the error never surfaces where it happens; the distinction between InvalidAMIID.Malformed and InvalidAMIID.NotFound - which clients branch on to decide retry vs. fix-the-input - is unavailable.
Fix: CopyImage's input validation - validate SourceImageId's id form before the copy and raise InvalidAMIID.Malformed with AWS's wording.
Traces: ec2-copy-ami-cross-region-workflow#task#3 (2 steps; also ec2-copy-image-client-token-length-bound#task#2).

Cause 2 of 3: the copied AMI reports no bootMode or imdsSupport.
AWS: Smithy: Image.BootMode (xmlName 'bootMode', enum BootModeValues) 'The boot mode of the image' and Image.ImdsSupport (xmlName 'imdsSupport', enum ImdsSupportValues) 'If v2.0, it indicates that IMDSv2 is specified in the AMI'. A copy inherits these from the source AMI, so DescribeImages on the copy reports them ('uefi-preferred' and 'v2.0' in the recording - the values come from the source image, not literals).
Emulator: omits both members from the imagesSet item entirely (missing, not empty).
Why: launch tooling reads bootMode to decide UEFI vs legacy BIOS boot and imdsSupport to know that instances from this AMI default to HttpTokens=required with HttpPutResponseHopLimit=2; with the members absent a client cannot tell either, and boot/metadata configuration silently falls back to the wrong default.
Fix: CopyImage's state and the DescribeImages serializer - carry BootMode and ImdsSupport from the source image onto the copied image record and emit them in the image projection.
Traces: ec2-ami-copy-roundtrip#task#3.

Cause 3 of 3: DeregisterImage omits its deleteSnapshotResultSet member.
AWS: Smithy: DeregisterImage output member DeleteSnapshotResults targets DeleteSnapshotResultSet (xmlName 'deleteSnapshotResultSet', ec2QueryName 'DeleteSnapshotResultSet', type list). The recording shows the element present in the response (empty, since the recorded deregistration deleted no associated snapshots).
Emulator: omits deleteSnapshotResultSet from the DeregisterImageResponse entirely.
Why: a client that deregisters with DeleteAssociatedSnapshots set reads this list to learn which snapshots were deleted and which failed; with the element absent the result of the snapshot deletion is unreportable and strict XML-shape clients see a response that does not match the modeled output.
Fix: the DeregisterImage serializer - always emit the deleteSnapshotResultSet element (empty when no associated snapshots were deleted) and populate it from the deletion outcome.
Traces: ec2-ami-copy-roundtrip#teardown#4.

Related open issue (does NOT cover these steps - the replay reports them unowned): '20261222T135711Z-ec2-accepts-requests-aws-refuses-missing-precondition-and.md' covers other missing refusals and carries no replay key for these fixtures.

## Evidence
Cause 1 - fixture ec2-copy-ami-cross-region-workflow step task#3: expected HTTP 400 with $.Response = {'Errors': {'Error': {'Code': 'InvalidAMIID.Malformed', 'Message': 'Invalid id: "ami-0123456789abcdef"'}}}; got HTTP 200 and $.Response missing (2 steps: also ec2-copy-image-client-token-length-bound#task#2).
Cause 2 - fixture ec2-ami-copy-roundtrip step task#3: $.DescribeImagesResponse.imagesSet.item.bootMode missing (expected 'uefi-preferred'), $.DescribeImagesResponse.imagesSet.item.imdsSupport missing (expected 'v2.0'); HTTP 200 both.
Cause 3 - fixture ec2-ami-copy-roundtrip step teardown#4: $.DeregisterImageResponse.deleteSnapshotResultSet missing (expected the element, empty); HTTP 200 both.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture ec2-copy-ami-cross-region-workflow step task#3 - CopyImage with a SourceImageId that is not a well-formed AMI id.
3. Cause 2: replay fixture ec2-ami-copy-roundtrip step task#3 - CopyImage from an AMI with bootMode/imdsSupport set, then DescribeImages on the copy.
4. Cause 3: replay the same fixture's teardown#4 - DeregisterImage and inspect the response for deleteSnapshotResultSet.
5. Compare statuses, Response.Errors.Error and the image members against the recorded responses.
