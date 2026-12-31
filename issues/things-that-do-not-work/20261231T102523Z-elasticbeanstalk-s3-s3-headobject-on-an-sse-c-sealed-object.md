Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected
Issue-Key: elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected|run#22|AssertionError|assert keyless_status == 400, f"HeadObject without the customer key answered {keyless_status}"
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.s3#AmazonS3
Issue-Commit: 9949c67db410473bc5b918c035ab5c45c0fa4169

# s3: HeadObject on an SSE-C sealed object without the customer key answers 404 Not Found instead of 400, hiding the object entirely

> _Note: this issue was identified against the code base at commit `9949c67db410473bc5b918c035ab5c45c0fa4169`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
HeadObject

## Description
ONE net-new root cause, grounded in the single failing check under '### elasticbeanstalk__s3' that the replay report marked neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: a read of an object stored under a customer-provided key (SSE-C), issued without that key, is answered 404 Not Found instead of the 400 that says 'the object is here but you must present its key'. Failing check id: elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected ===

AWS: Smithy (services/service-com-amazonaws-s3-amazons3) — HeadObject{Bucket @httpLabel required, Key @httpLabel required @length min 1, SSECustomerAlgorithm @httpHeader x-amz-server-side-encryption-customer-algorithm, SSECustomerKey @httpHeader x-amz-server-side-encryption-customer-key (sensitive), SSECustomerKeyMD5 @httpHeader x-amz-server-side-encryption-customer-key-MD5}, HTTP HEAD /{Bucket}/{Key+}, success code 200; its only modelled error is NotFound (client, httpError 400 defaulted) — the model does not state which condition selects it, so the selection is documented/recorded behavior. PutObject with the SSE-C trio stores the object sealed under that key and echoes x-amz-server-side-encryption-customer-algorithm: AES256 (the emulator does this correctly — that assertion passes). AWS then distinguishes two different outcomes for a subsequent read of a key that EXISTS: a read that presents no SSE-C key material is refused with HTTP 400 (for the body-bearing GetObject the envelope is Code 'InvalidRequest' with the fixed sentence 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.'; HEAD carries no body by protocol, so the observable requirement for HeadObject is the 400 status line), while only a key that does NOT exist is answered 404 NoSuchKey/NotFound. The bucket name, object key, the 32 random key bytes and the zip contents are per-run values and are not part of the requirement; the 400-vs-404 split between 'exists but sealed' and 'absent' is.

Emulator: s3.head_object(Bucket=<bucket>, Key='bundles/sealed.zip') with no SSE-C headers, on the object the immediately preceding put_object stored under the customer key, answers HTTP 404 — 'AssertionError: HeadObject without the customer key answered 404'. The emulator therefore treats a keyless read of a sealed object as 'no such object' rather than 'wrong/absent encryption parameters'; the 400 refusal class for SSE-C reads is not served at all.

Why: a client cannot tell a missing object from one it is simply not presenting the key for. Retry and repair logic branches on exactly this split — 404 means 'upload it again', 400/InvalidRequest means 'resend with the SSE-C headers'. A client given 404 re-uploads (or declares data loss) for an object that is intact, and any service-side pre-flight that probes a customer-supplied bundle with HeadObject mis-classifies an encrypted-but-present bundle as absent, so it reports the wrong failure to its own caller.

Fix: the S3 object-read request path — the SSE-C parameter check in the HeadObject (and GetObject/CopyObject source) handler must run against the stored object's encryption state after the object is located, and refuse with 400 when the stored object requires customer key material the request did not carry, instead of letting the lookup fall through to the not-found path. The 404 answer also suggests sealed objects are indexed under a key-dependent identity; a keyless lookup must still FIND the object and then refuse it.

Note for the fixer: the OPEN issue 20261229T145018Z-elasticbeanstalk-s3-elastic-beanstalk-does-not-copy-the-version-bundle.md lists this same check id, but its Cause 2 is a different root cause (Elastic Beanstalk's CreateApplicationVersion accepting an SSE-C bundle with 200/UNPROCESSED instead of refusing). That cause is no longer the first divergence this check hits: the check now fails earlier, in S3, before CreateApplicationVersion is ever called, which is why its replay key no longer matches and it resurfaced unowned. Both must be closed, but they are separate fixes in separate services.

Traces: elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected.

## Evidence
Suite report: Total 212/251 passed (84.5%); Mismatched 38 | Errored 1. Per-service line '### elasticbeanstalk__s3 8/11 (73%) 3 failed'; of those three, two are marked OWNED and this is the only one marked neither ALREADY FILED nor OWNED.

#### [mismatch] elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected
  File "check_elasticbeanstalk__s3_eb_version_from_a_customer_key_sealed_bundle_rejected.py", line 119, in run
    assert keyless_status == 400, f"HeadObject without the customer key answered {keyless_status}"
  AssertionError: HeadObject without the customer key answered 404

Preceding state in the same check, all of which succeeded against the emulator:
  - s3.create_bucket(Bucket=<bucket>) and s3.put_bucket_encryption(... Rules=[{ApplyServerSideEncryptionByDefault:{SSEAlgorithm:'AES256'}, BlockedEncryptionTypes:{EncryptionType:['NONE']}}]) — the bucket admits SSE-C uploads.
  - put = s3.put_object(Bucket=<bucket>, Key='bundles/sealed.zip', Body=<zip>, SSECustomerAlgorithm='AES256', SSECustomerKey=os.urandom(32)); the assertion put['SSECustomerAlgorithm'] == 'AES256' PASSED, so the emulator acknowledges storing the object sealed under the customer key.

Expected (AWS): s3.head_object(Bucket=<bucket>, Key='bundles/sealed.zip') with no SSE-C headers is refused with HTTP status 400 (GetObject on the same object carries Code 'InvalidRequest' and the fixed message 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.'; HEAD returns no body, so only the 400 status is observable). 404 is reserved for a key that does not exist.
Actual (emulator): HTTP 404 — the object the previous call just stored is reported as absent.

Fixed text vs per-run values in the required refusal: the sentence 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.' is fixed text and carries no request values; the bucket name, the key 'bundles/sealed.zip', the 32-byte customer key and the zip bytes are per-run values from the request and are not part of the requirement.

## Steps to Reproduce
Boot the emulator and point a botocore s3 client at it.
1. s3.create_bucket(Bucket=<bucket>) (with CreateBucketConfiguration={'LocationConstraint': <region>} outside us-east-1).
2. s3.put_bucket_encryption(Bucket=<bucket>, ServerSideEncryptionConfiguration={'Rules':[{'ApplyServerSideEncryptionByDefault':{'SSEAlgorithm':'AES256'},'BlockedEncryptionTypes':{'EncryptionType':['NONE']}}]}) so the bucket admits SSE-C uploads.
3. key = os.urandom(32); s3.put_object(Bucket=<bucket>, Key='bundles/sealed.zip', Body=<any bytes>, SSECustomerAlgorithm='AES256', SSECustomerKey=key) — observe the response echoes SSECustomerAlgorithm 'AES256'.
4. s3.head_object(Bucket=<bucket>, Key='bundles/sealed.zip') with NO SSE-C headers — expect ClientError with ResponseMetadata.HTTPStatusCode == 400; observe 404.
5. For the same split, s3.get_object(Bucket=<bucket>, Key='bundles/sealed.zip') with no SSE-C headers — expect 400 with Code 'InvalidRequest' and message 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.'; and s3.head_object on a key that was never written — expect 404.
6. Re-replay elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected.
