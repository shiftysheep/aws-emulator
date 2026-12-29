Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-replace-image-instance-type-spec-entry-length
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-replace-image-instance-type-spec-entry-length ec2-security-group-ingress-protocol-cidr-and-duplicate-validation ec2-security-group-reserved-name-length-and-charset-refusals
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|ReplaceImageInstanceTypeSpecification|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ReplaceImageInstanceTypeSpecification|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateSecurityGroup|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261212T160736Z-ec2-eni-ipv6-lifecycle-instance-public-dns-name.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: cd3c760d2390c754314869504ae2f15727c13fe5

# ec2 parameter-refusal error codes and messages do not match AWS wording (4 causes)

> _Note: this issue was identified against the code base at commit `cd3c760d2390c754314869504ae2f15727c13fe5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReplaceImageInstanceTypeSpecification

## Description
Four net-new causes where the emulator refuses the right request but with an error code and/or message that is not AWS's. All four are ec2 request-validation refusals; a fixer must close ALL FOUR before submitting.

Cause 1 of 4: ReplaceImageInstanceTypeSpecification's invalid-character refusal is the emulator's own sentence.
AWS: Smithy: InstanceTypeSpecificationRequest.SupportedInstanceTypes / .UnsupportedInstanceTypes documents 'Each entry must be 1-24 characters and match the pattern ^[A-Za-z0-9_.*-]+$'. Recorded response: HTTP 400, Code 'InvalidParameter', Message "The instance type name isn't valid. Names can contain only alphanumeric characters ( A-Za-z0-9 ), underscores ( _ ), periods ( . ), asterisks ( * ), and hyphens ( - )." - the whole sentence is fixed text with no variable parts; AWS names neither the offending value nor the member.
Emulator: same status, but Message "Invalid value '<entry>' for instanceTypeSpecification.<member>. Each entry must be 1-24 characters and match the pattern ^[A-Za-z0-9_.*-]+$" - a different sentence that also folds the charset and the length rule together.
Why: the message is a requirement; a client or conformance suite matching AWS's sentence does not match this one, and the emulator's text reports a length constraint for an input that violated only the charset.
Fix: ReplaceImageInstanceTypeSpecification's validation - the entry charset refusal in the operation's validation code.
Traces: ec2-replace-image-instance-type-spec-entry-length#task#9.

Cause 2 of 4: the consecutive-wildcard refusal carries the wrong error code and the wrong sentence.
AWS: Smithy: InstanceTypeSpecificationRequest member docs, 'Consecutive wildcard characters (**) are not allowed.' Recorded response: HTTP 400, Code 'InvalidParameter', Message "The instance type name isn't valid. Consecutive wildcards ( * ) are not allowed." - entirely fixed text.
Emulator: HTTP 400 with Code 'InvalidParameterValue' and Message "Invalid value '<entry>' for instanceTypeSpecification.<member>. Consecutive wildcard characters (**) are not allowed".
Why: the error code is what clients branch and retry on; InvalidParameterValue is a different code from InvalidParameter, so error handling keyed to AWS's code never fires, and the message does not match either.
Fix: ReplaceImageInstanceTypeSpecification's validation - emit Code InvalidParameter with AWS's sentence for the consecutive-wildcard rule.
Traces: ec2-replace-image-instance-type-spec-entry-length#task#10 (2 steps in the cluster, with task#11).

Cause 3 of 4: AuthorizeSecurityGroupIngress answers MissingParameter where AWS answers InvalidParameterValue for an absent protocol.
AWS: Smithy: AuthorizeSecurityGroupIngress.IpPermissions -> IpPermissionList; IpPermission.IpProtocol is documented as the protocol name or number, with -1 for all protocols. Recorded response for a VPC security group rule submitted without a protocol: HTTP 400, Code 'InvalidParameterValue', Message "Invalid value 'null' for protocol. VPC security group rules must specify protocols explicitly." Fixed text: "Invalid value '", "' for protocol. VPC security group rules must specify protocols explicitly."; the quoted value is the submitted protocol (literally 'null' when the member is absent).
Emulator: HTTP 400 with Code 'MissingParameter' and Message 'The request must contain the parameter ipPermissions.1.ipProtocol'.
Why: AWS classifies this as an invalid value, not a missing parameter; a client distinguishing a malformed rule from an incomplete request gets the wrong classification, and the message names a wire-indexed parameter AWS never mentions.
Fix: AuthorizeSecurityGroupIngress' validation - classify an absent/empty IpProtocol on a VPC group rule as InvalidParameterValue with AWS's sentence rather than as a missing parameter.
Traces: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#6 (4 steps in the cluster: task#6, task#9, task#10, task#11).

Cause 4 of 4: CreateSecurityGroup's invalid-group-name refusal is not AWS's sentence.
AWS: Smithy: CreateSecurityGroup.GroupName (required, String). Recorded response: HTTP 400, Code 'InvalidParameterValue', Message 'Invalid security group name. Valid names are non-empty strings less than 256 characters from the following set:  a-zA-Z0-9. _-:/()#,@[]+=&;{}!$*' - entirely fixed text; AWS states the rule (non-empty, under 256 characters, from that character set) and does not echo the rejected name.
Emulator: same status and code, but Message 'Value (<groupName>) for parameter groupName is invalid. Valid characters: a-z, A-Z, 0-9, spaces, and ._-:/()#,@[]+=&;{}!$*'.
Why: the message is a requirement; the emulator's sentence differs in structure and in the stated rule (it omits the length bound and echoes the value), so clients matching AWS's text fail.
Fix: CreateSecurityGroup's validation - the group-name refusal message in the operation's validation code.
Traces: ec2-security-group-reserved-name-length-and-charset-refusals#task#9 (2 steps in the cluster, with task#10).

## Evidence
Cause 1 - ec2-replace-image-instance-type-spec-entry-length#task#9: expected message "The instance type name isn't valid. Names can contain only alphanumeric characters ( A-Za-z0-9 ), underscores ( _ ), periods ( . ), asterisks ( * ), and hyphens ( - )."; actual "Invalid value 't3 nano' for instanceTypeSpecification.unsupportedInstanceTypes. Each entry must be 1-24 characters and match the pattern ^[A-Za-z0-9_.*-]+$" (status 400 both sides).
Cause 2 - ec2-replace-image-instance-type-spec-entry-length#task#10: expected code 'InvalidParameter' / message "The instance type name isn't valid. Consecutive wildcards ( * ) are not allowed."; actual code 'InvalidParameterValue' / "Invalid value 't3.**' for instanceTypeSpecification.unsupportedInstanceTypes. Consecutive wildcard characters (**) are not allowed".
Cause 3 - ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#6: expected code 'InvalidParameterValue' / message "Invalid value 'null' for protocol. VPC security group rules must specify protocols explicitly."; actual code 'MissingParameter' / 'The request must contain the parameter ipPermissions.1.ipProtocol' (4 affected steps).
Cause 4 - ec2-security-group-reserved-name-length-and-charset-refusals#task#9: expected message 'Invalid security group name. Valid names are non-empty strings less than 256 characters from the following set:  a-zA-Z0-9. _-:/()#,@[]+=&;{}!$*'; actual 'Value (a<b) for parameter groupName is invalid. Valid characters: a-z, A-Z, 0-9, spaces, and ._-:/()#,@[]+=&;{}!$*' (2 affected steps).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-replace-image-instance-type-spec-entry-length steps task#9 and task#10, ec2-security-group-ingress-protocol-cidr-and-duplicate-validation step task#6, and ec2-security-group-reserved-name-length-and-charset-refusals step task#9.
4. Each refusal returns the code/message quoted under Evidence instead of the recorded AWS code/message.
