Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__signer.advanced-event-selector-signer-profile-arn-wildcard-rejected
Issue-Key: cloudtrail|PutEventSelectors|InvalidEventSelectorsException
Issue-Finder-Service: com.amazonaws.signer#WallabyService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.signer#WallabyService
Issue-Commit: 05aaaa0122cf385abf4ffa6548c83633477a5e21

# cloudtrail__signer: PutEventSelectors refuses the valid data-event resources.type AWS::Signer::SigningProfile with 'The resources.type field value is not valid.'

> _Note: this issue was identified against the code base at commit `05aaaa0122cf385abf4ffa6548c83633477a5e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
Cause 1 of 1: an advanced event selector whose resources.type field equals AWS::Signer::SigningProfile is rejected outright, so a trail can never be configured to log signing-profile data events.
  AWS:      Smithy (com.amazonaws.cloudtrail#PutEventSelectors / AdvancedEventSelector / AdvancedFieldSelector) models resources.type as an ordinary field value and does not enumerate the admissible types in the model — the AdvancedFieldSelector$Field documentation defers the list to the CloudTrail API reference, so this is recorded behavior only. AWS accepts AWS::Signer::SigningProfile as a data-event resources.type: PutEventSelectors with FieldSelectors [eventCategory=Data, resources.type=AWS::Signer::SigningProfile, resources.ARN=<exact profile ARN>] returns 200 and GetEventSelectors reads the selector back with that resources.ARN. The modelled refusal AWS reserves for this selector family is InvalidEventSelectorsException, and for a `*` wildcard inside the ARN it words it `One or more resources.ARN values are not valid ARNs. Verify that the ARNs are properly formatted.` (fixed text, no variable parts).
  Emulator: refuses the accepting call with InvalidEventSelectorsException and the message `The resources.type field value is not valid.` — i.e. AWS::Signer::SigningProfile is missing from the emulator's admissible resources.type vocabulary.
  Why:      a client cannot enable data-event logging for Signer signing profiles at all; the request that AWS accepts is refused, and because the type is refused before the ARN is ever examined, the distinct wildcard-ARN refusal (which must be InvalidEventSelectorsException with the 'One or more resources.ARN values are not valid ARNs...' sentence, leaving the previously stored selector unchanged) is unreachable and unverifiable too.
  Fix:      the CloudTrail PutEventSelectors handler's advanced-event-selector validation — add AWS::Signer::SigningProfile to the resources.type vocabulary it admits, and keep the resources.ARN form check (and its own message) as the later, separate gate.
  Traces:   cloudtrail__signer.advanced-event-selector-signer-profile-arn-wildcard-rejected.

## Evidence
cloudtrail__signer.advanced-event-selector-signer-profile-arn-wildcard-rejected:

  botocore.errorfactory.InvalidEventSelectorsException: An error occurred (InvalidEventSelectorsException) when calling the PutEventSelectors operation: The resources.type field value is not valid.

Request (the one AWS ACCEPTS — this is not the negative leg):
  PutEventSelectors TrailName=<trail> AdvancedEventSelectors=[{Name: 'signer-profile-activity', FieldSelectors: [{Field: eventCategory, Equals: ['Data']}, {Field: resources.type, Equals: ['AWS::Signer::SigningProfile']}, {Field: resources.ARN, Equals: ['arn:aws:signer:<region>:<account>:/signing-profiles/<profile>']}]}]

expected: HTTP 200, and GetEventSelectors(TrailName=<trail>) reporting resources.ARN Equals == [<the exact profile ARN>]
actual:   HTTP 400 InvalidEventSelectorsException 'The resources.type field value is not valid.'

Blocked behind it (never reached): the same selector with the ARN's last segment replaced by '*' must be refused InvalidEventSelectorsException with exactly 'One or more resources.ARN values are not valid ARNs. Verify that the ARNs are properly formatted.' and must leave the stored selector unchanged.

## Steps to Reproduce
1. CreateTrail Name=<trail> S3BucketName=<bucket> (with a trail bucket policy in place).
2. PutSigningProfile profileName=<p> platformId=AWSLambda-SHA384-ECDSA; take arn = arn:aws:signer:<region>:<account>:/signing-profiles/<p>.
3. PutEventSelectors TrailName=<trail> AdvancedEventSelectors=[{Name:'signer-profile-activity', FieldSelectors:[{Field:'eventCategory',Equals:['Data']},{Field:'resources.type',Equals:['AWS::Signer::SigningProfile']},{Field:'resources.ARN',Equals:[<arn>]}]}].
4. Observe InvalidEventSelectorsException 'The resources.type field value is not valid.'; AWS returns 200 and GetEventSelectors reads the selector back.
