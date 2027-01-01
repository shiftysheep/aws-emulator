Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.ssec-head-object-requires-the-matching-customer-key
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.ssec-head-object-requires-the-matching-customer-key|run#15|AssertionError|assert (code, status, msg) == (_NO_BODY_400[0], 400, _NO_BODY_400[1]), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: e78c7102fc0a191aea945864bc61cd06fdb7cd85

# s3: HeadObject on an SSE-C sealed object issued without the customer key answers 404 Not Found instead of 400 Bad Request, so the object is reported absent

> _Note: this issue was identified against the code base at commit `e78c7102fc0a191aea945864bc61cd06fdb7cd85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
HeadObject

## Description
ONE net-new root cause, grounded in the single failing check under '### s3' that the replay report marked neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: a read of an object stored under a customer-provided key (SSE-C), issued without any SSE-C header, is answered 404 Not Found instead of the 400 that says 'the object is here, present its key'. Failing check id: s3.ssec-head-object-requires-the-matching-customer-key ===

AWS: Smithy (services/service-com-amazonaws-s3-amazons3) — HeadObject HTTP HEAD /{Bucket}/{Key+} success 200, input {Bucket @httpLabel @required, Key @httpLabel @required @length min 1, SSECustomerAlgorithm @httpHeader x-amz-server-side-encryption-customer-algorithm, SSECustomerKey @httpHeader x-amz-server-side-encryption-customer-key (sensitive), SSECustomerKeyMD5 @httpHeader x-amz-server-side-encryption-customer-key-MD5}, output echoing SSECustomerAlgorithm and SSECustomerKeyMD5; its only modeled error is NotFound (client, httpError 400 defaulted), and the model does not state which condition selects it, so the 400/403/404 split is documented and recorded behavior. GetObject models NoSuchKey (404) and InvalidObjectState (403) and carries the same SSE-C header trio. For an object that EXISTS and was stored sealed under a customer key, AWS distinguishes three outcomes: a read presenting NO key material is refused with HTTP 400 (GetObject carries Code 'InvalidRequest' with the fixed sentence 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.'; HEAD carries no body by protocol, so for HeadObject the observable requirement is the 400 status line, which botocore surfaces as Error.Code '400' and Message 'Bad Request'); a read presenting the WRONG key is refused with HTTP 403 (botocore: '403'/'Forbidden'); and the matching key succeeds with 200, echoing x-amz-server-side-encryption-customer-algorithm: AES256 and the key's base64 MD5. 404 is reserved for a key that does not exist. The bucket name, the object key and the 32 random customer-key bytes are per-run values and are not part of the requirement; the 400-vs-403-vs-404 split is.

Emulator: after put_object(Bucket=<bucket>, Key='ssec-head.bin', Body=<bytes>, SSECustomerAlgorithm='AES256', SSECustomerKey=<32 bytes>) is accepted and correctly echoes SSECustomerAlgorithm 'AES256' and the key MD5 (both assertions pass), head_object on that same key with no SSE-C headers answers HTTP 404 — 'AssertionError: HeadObject without the key returned '404'/404 ('Not Found'); expected '400'/404 ('Bad Request')' [report text: expected '400'/400 ('Bad Request')]. The 400 refusal class for a keyless read of a sealed object is not served at all, and because the check stops there the wrong-key 403 arm is never reached either.

Why: a client cannot tell an object that is missing from one it is merely not presenting the key for. Retry and repair logic branches on exactly this split — 404 means 'upload it again / declare data loss', 400 means 'resend with the SSE-C headers'. A client given 404 re-uploads or reports loss for an object that is intact, and any service-side pre-flight that probes a customer-supplied object with HeadObject mis-classifies an encrypted-but-present object as absent and reports the wrong failure to its own caller.

Fix: the S3 object-read request path — the SSE-C parameter check in the HeadObject handler (and the same check for GetObject and for a CopyObject source) must run against the stored object's encryption state AFTER the object has been located, and refuse with 400 when the stored object requires customer key material the request did not carry, instead of letting the lookup fall through to the not-found path; a wrong key must then refuse with 403. The 404 also suggests sealed objects are indexed under a key-dependent identity — a keyless lookup must still FIND the object and then refuse it.

Note for the fixer: the OPEN issue 20261231T102523Z-elasticbeanstalk-s3-s3-headobject-on-an-sse-c-sealed-object.md describes this same root cause from the elasticbeanstalk__s3 side and carries the replay key of elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected only; this check resurfaced unowned under '### s3' and additionally asserts the wrong-key 403 arm and the matching-key 200 echo, so close both with one fix in the S3 read path and re-replay both check ids.

Traces: s3.ssec-head-object-requires-the-matching-customer-key.

## Evidence
Suite report: Total 3569/4035 passed (88.5%); Mismatched 393 | Errored 73. Listed under '### s3', marked neither ALREADY FILED nor OWNED.

#### [mismatch] s3.ssec-head-object-requires-the-matching-customer-key
  File "check_s3_ssec_head_object_requires_the_matching_customer_key.py", line 48, in run
    assert (code, status, msg) == (_NO_BODY_400[0], 400, _NO_BODY_400[1]), (
  AssertionError: HeadObject without the key returned '404'/404 ('Not Found'); expected '400'/400 ('Bad Request')

Preceding state in the same check, all of which the emulator served correctly:
  - s3.create_bucket(Bucket=<bucket>) plus put_bucket_tagging.
  - s3.put_bucket_encryption(Bucket=<bucket>, ServerSideEncryptionConfiguration={'Rules':[{'ApplyServerSideEncryptionByDefault':{'SSEAlgorithm':'AES256'},'BlockedEncryptionTypes':{'EncryptionType':['NONE']}}]}) and get_bucket_encryption reads BlockedEncryptionTypes back as ['NONE'] — the bucket admits SSE-C uploads.
  - put = s3.put_object(Bucket=<bucket>, Key='ssec-head.bin', Body=b'ssec-head-object-body', SSECustomerAlgorithm='AES256', SSECustomerKey=os.urandom(32)); the assertions put['SSECustomerAlgorithm'] == 'AES256' and put['SSECustomerKeyMD5'] == base64(md5(key)) both PASSED.

Expected (AWS): s3.head_object(Bucket=<bucket>, Key='ssec-head.bin') with NO SSE-C headers is refused with HTTP status 400 (no body on HEAD, so botocore reports Error.Code '400' / Message 'Bad Request'; the body-bearing GetObject on the same object carries Code 'InvalidRequest' and the fixed sentence 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.'). With a DIFFERENT 32-byte key it is refused 403 ('403'/'Forbidden'). With the matching key it answers 200 echoing SSECustomerAlgorithm 'AES256' and the key's base64 MD5. 404 is reserved for a key never written.
Actual (emulator): HTTP 404 Not Found — the object the immediately preceding PutObject stored is reported absent.

Fixed text vs per-run values: the sentence 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.' is fixed text carrying no request values; the bucket name, the key 'ssec-head.bin', the 32 random key bytes and their MD5 are per-run values from the request and are not part of the requirement.

## Steps to Reproduce
Boot the emulator and point a botocore s3 client at it.
1. s3.create_bucket(Bucket=<bucket>) (with CreateBucketConfiguration={'LocationConstraint': <region>} outside us-east-1).
2. s3.put_bucket_encryption(Bucket=<bucket>, ServerSideEncryptionConfiguration={'Rules':[{'ApplyServerSideEncryptionByDefault':{'SSEAlgorithm':'AES256'},'BlockedEncryptionTypes':{'EncryptionType':['NONE']}}]}) so the bucket admits SSE-C uploads.
3. key = os.urandom(32); s3.put_object(Bucket=<bucket>, Key='ssec-head.bin', Body=b'ssec-head-object-body', SSECustomerAlgorithm='AES256', SSECustomerKey=key) — the response echoes SSECustomerAlgorithm 'AES256' and SSECustomerKeyMD5.
4. s3.head_object(Bucket=<bucket>, Key='ssec-head.bin') with NO SSE-C headers — expect ClientError with ResponseMetadata.HTTPStatusCode == 400; observe 404.
5. s3.head_object(Bucket=<bucket>, Key='ssec-head.bin', SSECustomerAlgorithm='AES256', SSECustomerKey=os.urandom(32)) — expect 403.
6. s3.head_object(Bucket=<bucket>, Key='ssec-head.bin', SSECustomerAlgorithm='AES256', SSECustomerKey=key) — expect 200 echoing the algorithm and key MD5.
7. s3.get_object(Bucket=<bucket>, Key='ssec-head.bin') with no SSE-C headers — expect 400 Code 'InvalidRequest' with the sentence above; and head_object on a key never written — expect 404.
8. Re-replay s3.ssec-head-object-requires-the-matching-customer-key.
