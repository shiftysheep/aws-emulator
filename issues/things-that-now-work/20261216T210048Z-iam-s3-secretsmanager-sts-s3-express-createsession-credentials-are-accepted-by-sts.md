Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__s3__secretsmanager__sts.s3-express-session-credentials-refused-by-sts-secrets-manager-and-iam
Issue-Key: iam__s3__secretsmanager__sts.s3-express-session-credentials-refused-by-sts-secrets-manager-and-iam|_refusal#35|AssertionError|raise AssertionError(f"S3 Express session credentials were accepted; response keys {keys!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.secretsmanager#secretsmanager com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# S3 Express CreateSession credentials are accepted by STS (and the other SigV4 services) instead of being refused as an invalid security token

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCallerIdentity

## Description
Cause 1 of 1 — keys vended by S3 CreateSession authenticate calls outside their directory bucket.
AWS: CreateSession credentials are scoped to Zonal (S3 Express One Zone) object requests on the directory bucket that issued them and are not STS credentials; presenting them to any other service is refused as an invalid security token — STS GetCallerIdentity answers InvalidClientTokenId, "The security token included in the request is invalid." at HTTP 403 (Secrets Manager answers UnrecognizedClientException with the same sentence at 400, IAM answers InvalidClientTokenId at 403), and nothing about the caller is returned. Recorded behavior only (credential scope is not expressed in the Smithy model); the error codes/statuses above are the recorded refusals.
Emulator: STS GetCallerIdentity answers HTTP 200 with a full identity (response keys ['Account', 'Arn', 'ResponseMetadata', 'UserId']) for the CreateSession keys.
Why: a credential class AWS confines to one bucket is a general-purpose account credential here; a client that leaks or mishandles session keys sees no consequence, and code that checks for the expected InvalidClientTokenId refusal never sees it.
Fix: the shared SigV4 credential resolver (the path that resolves an AccessKeyId to a principal) — S3 Express session keys must resolve only for Zonal S3 object requests on their own bucket and otherwise be refused with the invalid-security-token error of the service addressed.
Traces: iam__s3__secretsmanager__sts.s3-express-session-credentials-refused-by-sts-secrets-manager-and-iam

## Evidence
AssertionError: S3 Express session credentials were accepted; response keys ['Account', 'Arn', 'ResponseMetadata', 'UserId'] — raised at the first refusal assertion, which expected ('InvalidClientTokenId', 'The security token included in the request is invalid.', 403). Earlier in the same check the session keys correctly signed PutObject/GetObject on their own directory bucket, so CreateSession itself works.

## Steps to Reproduce
1. Create a directory bucket (--<az-id>--x-s3) and call s3 CreateSession on it. 2. Build an STS client from the returned AccessKeyId/SecretAccessKey/SessionToken and call GetCallerIdentity. 3. Observe HTTP 200 with the caller identity instead of InvalidClientTokenId / 'The security token included in the request is invalid.' at 403 (repeat with secretsmanager GetSecretValue and iam ListUsers).
