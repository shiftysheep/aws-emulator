Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-trajwire-deb-deb-launch-then-attach-device-mistakes
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-trajwire-deb-deb-launch-then-attach-device-mistakes ec2-usg-traj-malformed-vs-absent-ids-and-filters-answer-empty
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AttachVolume|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|AttachVolume|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeNetworkInterfaces|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeNetworkInterfaces|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2 inverts malformed versus not-found id classification on AttachVolume and DescribeNetworkInterfaces

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachVolume

## Description
Two net-new causes with one shared fault: when an EC2 read/attach path is handed a resource id, the emulator decides 'malformed' versus 'does not exist' by the opposite rule to AWS, and in one case spells the error code with a different capitalization than AWS's.

Cause 1 of 2 — AttachVolume reports not-found where AWS reports malformed.
AWS: recorded behavior only (the Smithy model declares no errors for AttachVolume; EC2 query errors are common). AWS answers HTTP 400 with Code 'InvalidParameterValue' and the message "The volume ID '<volume-id>' is malformed" — fixed text "The volume ID '" ... "' is malformed", the quoted id taken verbatim from the request. AWS makes this judgement on the id's FORM, before any lookup in account state.
Emulator: HTTP 400 with Code 'InvalidVolume.NotFound' and the message "The volume '<volume-id>' does not exist." — a lookup verdict (note also the trailing period, which AWS's malformed sentence does not carry).
Why: a client distinguishing 'I built a bad id' from 'the volume is gone' takes the wrong branch — the first is a caller bug that no retry or wait fixes, the second is a state condition clients commonly poll on.
Fix: the AttachVolume handler's VolumeId resolution in the ec2 service crate: the id-form check must run first and raise InvalidParameterValue with the malformed sentence; only a well-formed id that is absent may yield InvalidVolume.NotFound.
Traces: ec2-trajwire-deb-deb-launch-then-attach-device-mistakes#task#11.

Cause 2 of 2 — DescribeNetworkInterfaces reports malformed where AWS reports not-found, under a differently-capitalized code.
AWS: recorded behavior only. AWS answers HTTP 400 with Code 'InvalidNetworkInterfaceID.NotFound' (capital 'ID') and message "The networkInterface ID '<eni-id>' does not exist" — fixed text "The networkInterface ID '" ... "' does not exist" with the requested id quoted, no trailing period.
Emulator: HTTP 400 with Code 'InvalidNetworkInterfaceId.Malformed' (lower-case 'd' in 'Id') and the message 'Invalid id: "<eni-id>"', an emulator-authored sentence in double quotes.
Why: the same inversion in the other direction, plus a code token that does not exist in AWS's error vocabulary — SDK error-shape mapping and any retry/branch keyed on InvalidNetworkInterfaceID.NotFound never fires.
Fix: the DescribeNetworkInterfaces id-filter resolution in the ec2 service crate, and the shared ec2 id-classification helper the two paths should agree on; the emitted code tokens must use AWS's capitalization.
Traces: ec2-usg-traj-malformed-vs-absent-ids-and-filters-answer-empty#task#8.

Related but NOT covering: open issues 20261217T094653Z-ec2-mints-wrong-resource-id-prefixes-and-reports.md and 20261206T234542Z-ec2-2-net-new-causes-createsnapshot-misclassifies-a.md describe the same family on other operations (CreateSnapshot's VolumeId); neither carries these two replay keys, which the replay report lists with an empty owned_by.

## Evidence
Replay of trace set simparity-wire-aws-v1:

1) ec2-trajwire-deb-deb-launch-then-attach-device-mistakes#task#11 (AttachVolume), expected 400 / actual 400:
   $.Response.Errors.Error.Code: expected 'InvalidParameterValue', got 'InvalidVolume.NotFound'
   $.Response.Errors.Error.Message: expected "The volume ID 'vol-0123456789abcdef0' is malformed", got "The volume 'vol-0123456789abcdef0' does not exist."

2) ec2-usg-traj-malformed-vs-absent-ids-and-filters-answer-empty#task#8 (DescribeNetworkInterfaces), expected 400 / actual 400:
   $.Response.Errors.Error.Code: expected 'InvalidNetworkInterfaceID.NotFound', got 'InvalidNetworkInterfaceId.Malformed'
   $.Response.Errors.Error.Message: expected "The networkInterface ID 'eni-12345' does not exist", got 'Invalid id: "eni-12345"'

(The quoted ids are the values those requests carry; the requirement is the sentence template plus the request's id, not these particular ids.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Fixture ec2-trajwire-deb-deb-launch-then-attach-device-mistakes, step task#11: AttachVolume naming a volume id of the form AWS treats as malformed; observe InvalidVolume.NotFound instead of InvalidParameterValue '... is malformed'.
3. Fixture ec2-usg-traj-malformed-vs-absent-ids-and-filters-answer-empty, step task#8: DescribeNetworkInterfaces with NetworkInterfaceId 'eni-12345'; observe InvalidNetworkInterfaceId.Malformed / 'Invalid id: "eni-12345"' instead of InvalidNetworkInterfaceID.NotFound / "The networkInterface ID 'eni-12345' does not exist".
