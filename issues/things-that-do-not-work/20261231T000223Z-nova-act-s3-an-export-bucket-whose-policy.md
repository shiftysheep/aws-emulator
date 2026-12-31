Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected
Issue-Key: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected|run#22|AssertionError|assert got == expected, f"refused export prefix answered {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.novaact#AmazonNovaAgentsDataPlane com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# nova-act__s3: an export bucket whose policy denies the export prefix is refused AccessDeniedException with the writability sentence instead of AWS's ValidationException

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateActDefinition

## Description
Cause 1 of 1: when the export bucket's policy denies writes under the requested export prefix, Nova Act refuses the definition with the wrong error class AND the wrong message sentence.

AWS: recorded behavior only (the refusal text is not stated in the model). The recorded refusal is error code `ValidationException` with the message
`Failed to validate export bucket '<bucket name>'. Ensure the bucket exists, is accessible, and is owned by the calling account (<account id>).`
Fixed text: `Failed to validate export bucket '`, `'. Ensure the bucket exists, is accessible, and is owned by the calling account (`, `).` Variable parts taken from the request and the caller's identity: the bucket name from the request and the calling account id.

Emulator: answers error code `AccessDeniedException` with a different sentence — `Failed to validate export bucket '<bucket>'. Ensure the bucket is writable by the caller and is owned by the calling account (<account id>).` So both the modeled error class and the fixed text of the message diverge (`is accessible` is replaced by `is writable by the caller`).

Why: a client that catches ValidationException to distinguish a bad export destination from an authorization problem never sees it — botocore raises an AccessDeniedException the caller's retry/branching logic treats as a permissions failure of the API call itself, not as a rejected export configuration. Any message assertion or user-facing text keyed on AWS's sentence also fails.

Fix: the export-bucket validation in the Nova Act definition-create handler — it must classify this refusal as ValidationException and render AWS's sentence ('Ensure the bucket exists, is accessible, and is owned by the calling account (<account>).').

Traces: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected.

## Evidence
AssertionError at check line 158: 'refused export prefix answered ... expected ...'
  expected: ('ValidationException', "Failed to validate export bucket '<bucket>'. Ensure the bucket exists, is accessible, and is owned by the calling account (<account id>).")
  actual:   ('AccessDeniedException', "Failed to validate export bucket '<bucket>'. Ensure the bucket is writable by the caller and is owned by the calling account (<account id>).")
Both the error code and the middle clause of the sentence differ.

## Steps to Reproduce
1. Create an S3 bucket and put a bucket policy that denies s3:PutObject under the prefix the export will use.
2. Create a Nova Act definition naming that bucket and prefix as its export destination.
3. Read Error.Code and Error.Message from the ClientError.
Expected: ValidationException with "Failed to validate export bucket '<bucket>'. Ensure the bucket exists, is accessible, and is owned by the calling account (<account>)."
Actual: AccessDeniedException with "... Ensure the bucket is writable by the caller and is owned by the calling account (<account>)."
