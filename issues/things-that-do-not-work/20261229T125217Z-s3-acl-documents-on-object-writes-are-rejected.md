Issue-Source: trace-sweep-divergence
Issue-Trace: s3-bucket-owner-enforced-after-owner-full-control-objects
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-bucket-owner-enforced-after-owner-full-control-objects s3-acl-and-ownership
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObjectAcl|2xx->4xx|$
Issue-Key: s3|PutObjectAcl|2xx->4xx|status
Issue-Key: s3|GetBucketAcl|2xx->2xx|$.AccessControlPolicy.AccessControlList.Grant[*].Permission
Issue-Related: 20261229T125217Z-s3-bucket-policy-explicit-deny-is-not-enforced.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 ACL documents on object writes are rejected and grants reordered

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObjectAcl

## Description
AccessControlPolicy documents are mis-parsed on PutObjectAcl and the grants a bucket ACL reports come back paired with the wrong permissions. 3 causes.

Cause 1 of 3: PutObjectAcl with a well-formed AccessControlPolicy on a bucket-owner-enforced bucket after owner-full-control objects exist.
  AWS: Smithy: PutObjectAcl takes AccessControlPolicy as the httpPayload and returns an empty output with HTTP 200 (models only NoSuchKey/404 as an error). Recording: 200 with an empty body.
  Emulator: 400 Code 'MalformedACLError', Message 'The XML you provided was not well-formed or did not validate against our published schema' - the document the recording shows AWS accepting is rejected.
  Why: a legal ACL write never lands, so the object keeps its previous grants.
  Fix: the AccessControlPolicy parser used by the PutObjectAcl handler.
  Traces: s3-bucket-owner-enforced-after-owner-full-control-objects#task#6 (2 affected steps)

Cause 2 of 3: PutObjectAcl sent with a body where AWS allows none.
  AWS: recording: 400 Code 'UnexpectedContent', Message 'This request does not support content' - fixed text, no variable part.
  Emulator: 400 MalformedACLError 'The XML you provided was not well-formed or did not validate against our published schema' - it tries to parse content it should refuse outright.
  Why: the client is told its document is invalid rather than that this request form takes no content at all, so it keeps rewriting the body.
  Fix: the PutObjectAcl request-shape check - refuse a body on this form before parsing it.
  Traces: s3-bucket-owner-enforced-after-owner-full-control-objects#task#9

Cause 3 of 3: GetBucketAcl pairs grantees with the wrong permissions.
  AWS: recorded behavior only for grant ordering. Recording: AccessControlPolicy/AccessControlList/Grant[0].Permission is 'READ' and Grant[1].Permission is 'FULL_CONTROL' - each grant's Permission belongs to the Grantee it is nested with, and the list order is the order AWS stores and returns.
  Emulator: emits the two Permission values transposed (Grant[0] 'FULL_CONTROL', Grant[1] 'READ').
  Why: a client reading the ACL attributes the wrong permission to each grantee, which is a security-relevant misreading.
  Fix: the GetBucketAcl serializer / the ACL state's grant ordering.
  Traces: s3-acl-and-ownership#task#21

Related open issue that does NOT cover these three: 20261228T183551Z-s3-acl-and-object-ownership-enforcement-answers-wrong.md.

## Evidence
Replay clusters index 20,21,6 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

PutObjectAcl, s3-bucket-owner-enforced-after-owner-full-control-objects#task#6: status expected 200, got 400; body expected {}, got {'Error': {'Code': 'MalformedACLError', 'Message': 'The XML you provided was not well-formed or did not validate against our published schema', ...}}.
PutObjectAcl, ...#task#9: Code expected 'UnexpectedContent', got 'MalformedACLError'; Message expected 'This request does not support content', got 'The XML you provided was not well-formed or did not validate against our published schema'.
GetBucketAcl, s3-acl-and-ownership#task#21: $.AccessControlPolicy.AccessControlList.Grant[0].Permission expected 'READ', got 'FULL_CONTROL'; Grant[1].Permission expected 'FULL_CONTROL', got 'READ'.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture s3-bucket-owner-enforced-after-owner-full-control-objects and compare steps task#6 and task#9.
3. Replay fixture s3-acl-and-ownership and compare step task#21 (it puts a two-grant bucket ACL and reads it back).
