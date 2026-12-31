Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation ec2-security-group-reserved-name-length-and-charset-refusals ec2-pip-traj-secondary-ip-request-mistakes ec2-replace-image-instance-type-spec-entry-length ec2-host-reservation-describes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateSecurityGroup|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|AssignPrivateIpAddresses|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ReplaceImageInstanceTypeSpecification|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ReleaseHosts|2xx->2xx|$.ReleaseHostsResponse.unsuccessful.item.error.message
Issue-Related: 20261212T160736Z-ec2-eni-ipv6-lifecycle-instance-public-dns-name.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# EC2 refusal and per-id error messages diverge from AWS wording on five operations

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AuthorizeSecurityGroupIngress

## Description
Five EC2 request-refusal paths answer emulator-authored text instead of the error code and message AWS returns for that error class. One of them also answers the wrong error code, which is why this issue is HIGH. The EC2 model declares no modeled errors for these operations (the ec2Query protocol carries them as untyped Response.Errors.Error entries), so the required code and wording are the recorded behavior for the error class; the request-derived parts of each message are called out per cause.

Cause 1 of 5: AuthorizeSecurityGroupIngress conflates 'the same permission appears twice in one request' with 'the rule already exists' (ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#9; same cause at task#10 and task#11).
AWS: when one AuthorizeSecurityGroupIngress request repeats the same permission inside its IpPermissions list, AWS refuses with HTTP 400, error code InvalidParameterValue and the message 'The same permission must not appear multiple times' - fixed text with no variable parts. InvalidPermission.Duplicate is a different condition: a rule that already exists in the group. Smithy: AuthorizeSecurityGroupIngress input IpPermissions -> IpPermissionList; errors [] (untyped ec2Query errors).
Emulator: answers HTTP 400 with code InvalidPermission.Duplicate and the message 'the specified rule "peer: <cidr>, <protocol>, from port: <from>, to port: <to>, ALLOW" already exists' (the quoted rule is rendered from the request's permission; the recording's '10.0.1.0/24, TCP, 443, 443' values are one run's request, not part of the template).
Why: a client branches on the error code. InvalidPermission.Duplicate tells it the rule is already in place and the request can be treated as a no-op/idempotent success; InvalidParameterValue tells it the request itself is malformed and must be rewritten. Reporting the former for a malformed request makes provisioning tools silently accept a request that AWS rejects.
Fix: AuthorizeSecurityGroupIngress' request validation - the duplicate-within-request check must run before (and be distinct from) the already-exists check in the handler's rule-merge path.
Traces: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#9, #task#10, #task#11.

Cause 2 of 5: CreateSecurityGroup's invalid-description refusal is a generic parameter-length sentence (ec2-security-group-reserved-name-length-and-charset-refusals#task#10).
AWS: HTTP 400 with the message 'Invalid security group description. Valid descriptions are strings less than 256 characters from the following set:  a-zA-Z0-9. _-:/()#,@[]+=&;{}!$*' - entirely fixed text (note the two spaces before the character set); it names neither the offending value nor the length. Smithy: CreateSecurityGroup.Description (xmlName GroupDescription) targets String with required=true and no length or pattern constraint in the model, so the 255-character limit and the permitted character set are recorded behavior only, and the same message covers both the too-long and the illegal-character case.
Emulator: answers HTTP 400 with 'Value (<the whole description>) for parameter GroupDescription is invalid. Length exceeds maximum of 255.' - it echoes the submitted description verbatim and states a length rule AWS does not word that way.
Why: a client matching AWS's documented sentence does not recognise the refusal, and echoing the whole rejected value back makes the refusal unusable in logs. It also tells the caller only about length, so a description of legal length containing an illegal character is not explained.
Fix: CreateSecurityGroup's validation of the Description member in its handler - one fixed message for the description-invalid class, covering length and charset.
Traces: ec2-security-group-reserved-name-length-and-charset-refusals#task#10.

Cause 3 of 5: AssignPrivateIpAddresses' mutually-exclusive-parameter refusal names the wrong parameters (ec2-pip-traj-secondary-ip-request-mistakes#task#6).
AWS: HTTP 400 with 'You may specify one and only one of privateIpAddressSet or secondaryPrivateIpAddressCount or ipv4Prefixes or ipv4PrefixCount, but not more than one of them.' - fixed text naming the wire member names. Smithy: AssignPrivateIpAddresses input PrivateIpAddresses (xmlName privateIpAddress), SecondaryPrivateIpAddressCount (xmlName secondaryPrivateIpAddressCount), Ipv4Prefixes (xmlName Ipv4Prefix), Ipv4PrefixCount; errors [].
Emulator: answers HTTP 400 with 'Only one of privateIpAddressSet or privateIpAddressCount or ipv4PrefixSet or ipv4PrefixCount can be specified.' - different sentence, and it names two members that do not exist on this input (privateIpAddressCount, ipv4PrefixSet) instead of secondaryPrivateIpAddressCount and ipv4Prefixes.
Why: the message is the only thing telling the caller which of its parameters to drop, and it points at member names the API does not have, so a client cannot act on it.
Fix: AssignPrivateIpAddresses' request validation in its handler - the mutual-exclusion check's message must use the operation's own wire member names.
Traces: ec2-pip-traj-secondary-ip-request-mistakes#task#6.

Cause 4 of 5: ReplaceImageInstanceTypeSpecification's duplicate-entry refusal is worded as an invalid-name refusal (ec2-replace-image-instance-type-spec-entry-length#task#11).
AWS: HTTP 400 with 'The specification contains duplicate entries. Remove duplicate instance types, and try again.' - fixed text. Smithy: ReplaceImageInstanceTypeSpecification input InstanceTypeSpecification -> InstanceTypeSpecificationRequest; errors [].
Emulator: answers HTTP 400 with "The instance type name isn't valid. Duplicate instance type names are not allowed." - it classes a well-formed but repeated instance type as an invalid name.
Why: the caller is told to fix the instance-type names rather than to de-duplicate the list, which is the wrong remediation; a client that matches on AWS's sentence does not recognise the refusal at all.
Fix: ReplaceImageInstanceTypeSpecification's validation of InstanceTypeSpecification in its handler - the duplicate-entry check needs its own message, separate from the unknown-instance-type check.
Traces: ec2-replace-image-instance-type-spec-entry-length#task#11.

Cause 5 of 5: ReleaseHosts' per-id unsuccessful item carries a generic 'Invalid id' message (ec2-host-reservation-describes#task#7).
AWS: ReleaseHosts answers HTTP 200 and reports per-host failures in unsuccessful; for host ids that are not valid the item's error.message is "The specified Dedicated host IDs ['<hostId>', ...] are not valid." - fixed text around a bracketed, quoted list of the host ids from the request. Smithy: ReleaseHosts input HostIds (xmlName hostId, required), output Unsuccessful (xmlName unsuccessful) -> UnsuccessfulItemList; errors [].
Emulator: answers HTTP 200 but the item's error.message is 'Invalid id: "<hostId>"' - a generic identifier sentence that does not say the id names a Dedicated Host, and formats one id at a time instead of AWS's list.
Why: ReleaseHosts is a partial-success operation, so the per-item message is the only diagnosis a client gets for the hosts it could not release; callers that parse it to separate malformed ids from not-found hosts cannot.
Fix: ReleaseHosts' handler, where it builds UnsuccessfulItem.error for ids it rejects.
Traces: ec2-host-reservation-describes#task#7.

Open issues that look similar but do NOT own these replay keys (the replay reports owned_by empty for all five clusters): 20261230T143459Z-ec2-refusal-messages-diverge-from-aws-wording-on.md, 20261230T224049Z-ec2-ten-request-validation-refusals-answer-the-wrong.md (a different AssignPrivateIpAddresses refusal), 20261230T224049Z-ec2-instance-event-window-associations-releasehosts-per-id.md (different ReleaseHosts per-id errors) and 20261229T034022Z-ec2-response-state-vpc-encryption-control-tags-dropped.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator; all five clusters verdict=mismatch, owned_by empty, stub_path empty.

1) ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#9 (AuthorizeSecurityGroupIngress), expected 400 / actual 400, affected_count 3 (task#9, task#10, task#11):
   $.Response.Errors.Error.Code: expected 'InvalidParameterValue', got 'InvalidPermission.Duplicate'
   $.Response.Errors.Error.Message: expected 'The same permission must not appear multiple times', got 'the specified rule "peer: 10.0.1.0/24, TCP, from port: 443, to port: 443, ALLOW" already exists'

2) ec2-security-group-reserved-name-length-and-charset-refusals#task#10 (CreateSecurityGroup), expected 400 / actual 400:
   $.Response.Errors.Error.Message: expected 'Invalid security group description. Valid descriptions are strings less than 256 characters from the following set:  a-zA-Z0-9. _-:/()#,@[]+=&;{}!$*', got 'Value (Group description text dddd...ddd) for parameter GroupDescription is invalid. Length exceeds maximum of 255.'

3) ec2-pip-traj-secondary-ip-request-mistakes#task#6 (AssignPrivateIpAddresses), expected 400 / actual 400:
   $.Response.Errors.Error.Message: expected 'You may specify one and only one of privateIpAddressSet or secondaryPrivateIpAddressCount or ipv4Prefixes or ipv4PrefixCount, but not more than one of them.', got 'Only one of privateIpAddressSet or privateIpAddressCount or ipv4PrefixSet or ipv4PrefixCount can be specified.'

4) ec2-replace-image-instance-type-spec-entry-length#task#11 (ReplaceImageInstanceTypeSpecification), expected 400 / actual 400:
   $.Response.Errors.Error.Message: expected 'The specification contains duplicate entries. Remove duplicate instance types, and try again.', got "The instance type name isn't valid. Duplicate instance type names are not allowed."

5) ec2-host-reservation-describes#task#7 (ReleaseHosts), expected 200 / actual 200:
   $.ReleaseHostsResponse.unsuccessful.item.error.message: expected "The specified Dedicated host IDs ['h-0123456789abcdef0'] are not valid.", got 'Invalid id: "h-0123456789abcdef0"'

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1 - fixture ec2-security-group-ingress-protocol-cidr-and-duplicate-validation, step task#9 (also task#10, task#11): call AuthorizeSecurityGroupIngress with the same permission repeated inside one IpPermissions list; the emulator answers 400 InvalidPermission.Duplicate / 'the specified rule ... already exists' instead of 400 InvalidParameterValue / 'The same permission must not appear multiple times'.
3. Cause 2 - fixture ec2-security-group-reserved-name-length-and-charset-refusals, step task#10: call CreateSecurityGroup with a GroupDescription longer than 255 characters; the emulator echoes the value and reports a length rule instead of AWS's fixed 'Invalid security group description...' sentence.
4. Cause 3 - fixture ec2-pip-traj-secondary-ip-request-mistakes, step task#6: call AssignPrivateIpAddresses with more than one of privateIpAddress / secondaryPrivateIpAddressCount / Ipv4Prefix / Ipv4PrefixCount set.
5. Cause 4 - fixture ec2-replace-image-instance-type-spec-entry-length, step task#11: call ReplaceImageInstanceTypeSpecification with a specification containing a repeated instance type.
6. Cause 5 - fixture ec2-host-reservation-describes, step task#7: call ReleaseHosts with a host id that is not valid and read unsuccessful.item.error.message.
