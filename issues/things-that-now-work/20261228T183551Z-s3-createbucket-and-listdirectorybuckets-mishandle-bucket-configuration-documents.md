Issue-Source: trace-sweep-divergence
Issue-Trace: s3-create-bucket-tags-and-config-3
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-create-bucket-tags-and-config-3 s3-directory-bucket-zone-and-configuration-elements s3-lsrno-traj-bucket-region-addressing s3-directory-bucket-create-3 s3-directory-bucket-zones-1
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.Message
Issue-Key: s3|ListDirectoryBuckets|2xx->2xx|$.ListAllMyDirectoryBucketsResult.Buckets.Bucket
Issue-Related: 20261221T043001Z-s3-request-document-validation-returns-the-wrong-error.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1fa44aa654b9ac5784e8670be9865fc2ef15cbfb

# s3 CreateBucket and ListDirectoryBuckets mishandle bucket configuration documents

> _Note: this issue was identified against the code base at commit `1fa44aa654b9ac5784e8670be9865fc2ef15cbfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
This bundle carries 4 causes in bucket creation and directory-bucket listing. Three are CreateBucket refusals that report the wrong error class or message because the emulator fails the request on body/XML grounds before it evaluates the semantic rule, and the fourth is ListDirectoryBuckets returning buckets outside the requested result set. Related open issue 20261227T171109Z-s3-createbucket-request-validation-refusals-an-out-of covers a different pair of CreateBucket refusals (out-of-enum Bucket.Type, and a bodyless create) and does NOT cover these clusters, which the replay reports as unowned.

Cause 1 of 4: a CreateBucket with no usable LocationConstraint sent to a Region-specific endpoint is refused as an empty body instead of an incompatible location constraint.
AWS: Smithy: CreateBucket, PUT /{Bucket}, CreateBucketConfiguration is the httpPayload with member LocationConstraint -> BucketLocationConstraint, documented as 'Specifies the Region where the bucket will be created'. Recorded behavior: when the configuration leaves the location constraint unspecified and the request goes to a Region-specific endpoint, S3 answers 400 with Error.Code 'IllegalLocationConstraintException' and Error.Message 'The unspecified location constraint is incompatible for the region specific endpoint this request was sent to.' — the message is wholly fixed text for this error class.
Emulator: answers 400 but with Error.Code 'MissingRequestBodyError' and Error.Message 'Request Body is empty'.
Why: the two codes mean opposite things to a client. MissingRequestBodyError says 'resend with a body'; the caller did send a configuration, so the retry loops. IllegalLocationConstraintException says 'address the correct Region endpoint or name the constraint', which is the actual remedy. SDK region-redirect helpers that trigger on the location-constraint error never fire.
Fix: the CreateBucket handler's request-body/location-constraint validation — the endpoint-vs-constraint compatibility check must run and classify the refusal before the body-presence check short-circuits it.
Traces: s3-create-bucket-tags-and-config-3#task#10, s3-directory-bucket-zone-and-configuration-elements#task#9 and #task#11, s3-lsrno-traj-bucket-region-addressing#task#1.

Cause 2 of 4: CreateBucket with an invalid DataRedundancy answers the generic parameter message instead of naming the field.
AWS: Smithy: CreateBucketConfiguration.Bucket -> BucketInfo, whose redundancy field targets the DataRedundancy enum with values SingleAvailabilityZone | SingleLocalZone. Recorded behavior: a value outside that enum is refused 400 with Error.Message 'Invalid Data Redundancy value for Bucket configuration.' — fixed text that names the offending element.
Emulator: answers 400 with the generic Error.Message "A parameter or header in your request isn't valid. For details, see the description of this API operation."
Why: the generic message identifies nothing, so a caller composing a directory-bucket configuration cannot tell which of LocationConstraint, Location, Bucket.Type or Bucket.DataRedundancy it got wrong, and has to bisect the document by hand.
Fix: the CreateBucket handler's CreateBucketConfiguration validation — the DataRedundancy enum check needs its own refusal message instead of falling through to the catch-all invalid-parameter message.
Traces: s3-directory-bucket-create-3#task#11, s3-directory-bucket-zone-and-configuration-elements#task#7.

Cause 3 of 4: CreateBucket with an invalid directory-bucket name is refused as MalformedXML instead of InvalidBucketName.
AWS: Smithy: CreateBucket Bucket -> BucketName is an httpLabel. A directory-bucket name that does not satisfy the required availability-zone suffix form is refused 400 with Error.Code 'InvalidBucketName', Error.Message 'The specified bucket is not valid.' (fixed text), and an Error.BucketName element echoing the rejected bucket name from the request URI.
Emulator: answers 400 with Error.Code 'MalformedXML' and Error.Message 'The XML you provided was not well-formed or did not validate against our published schema', and omits Error.BucketName entirely.
Why: the fault is in the bucket name on the URI, not in the request document, so the caller is sent to inspect XML that is in fact valid. Tooling that keys on InvalidBucketName to re-derive a legal name (the usual directory-bucket naming path) never recognises the condition, and the Error.BucketName element that tells it which name was rejected is absent.
Fix: the CreateBucket handler's bucket-name validation — the directory-bucket name-form check must run on the URI label and emit InvalidBucketName with the BucketName element, rather than the configuration document being blamed.
Traces: s3-directory-bucket-zones-1#task#11.

Cause 4 of 4: ListDirectoryBuckets returns directory buckets outside the requested result set.
AWS: Smithy: ListDirectoryBuckets, GET /?x-id=ListDirectoryBuckets, output ListDirectoryBucketsOutput serialized as <ListAllMyDirectoryBucketsResult> with Buckets (list of Bucket, member xmlName 'Bucket') and ContinuationToken; paginated with inputToken/outputToken ContinuationToken, items Buckets, pageSize MaxDirectoryBuckets (range 0..1000). Each Bucket carries Name, CreationDate and BucketArn. Recorded behavior: the listing returns exactly the buckets selected by the request's paging parameters — in the recording, a single Bucket element.
Emulator: returns two Bucket entries for the same call, including a directory bucket that the recorded response does not list.
Why: a caller that reads the page it asked for gets entries it did not request, so a paginated enumeration double-counts buckets or walks past its page boundary; any assertion that a just-created bucket is the only one in its page fails. Hypothesis: the handler ignores MaxDirectoryBuckets / ContinuationToken and serves the whole account-level directory-bucket set on every page.
Fix: the ListDirectoryBuckets handler's paging and result-selection logic — honour MaxDirectoryBuckets and ContinuationToken when slicing the Buckets list. Note only the membership of the result set is at issue; the per-bucket CreationDate values and generated bucket names are per-run data and are not requirements.
Traces: s3-directory-bucket-zone-and-configuration-elements#task#14.

## Evidence
Cause 1 — CreateBucket, fixture s3-create-bucket-tags-and-config-3 step task#10 (cluster also covers s3-directory-bucket-zone-and-configuration-elements#task#9/#task#11 and s3-lsrno-traj-bucket-region-addressing#task#1): status 400 both sides; $.Error.Code expected 'IllegalLocationConstraintException', got 'MissingRequestBodyError'; $.Error.Message expected 'The unspecified location constraint is incompatible for the region specific endpoint this request was sent to.', got 'Request Body is empty'.

Cause 2 — CreateBucket, fixture s3-directory-bucket-create-3 step task#11 (also s3-directory-bucket-zone-and-configuration-elements#task#7): status 400 both sides; $.Error.Message expected 'Invalid Data Redundancy value for Bucket configuration.', got "A parameter or header in your request isn't valid. For details, see the description of this API operation."

Cause 3 — CreateBucket, fixture s3-directory-bucket-zones-1 step task#11: status 400 both sides; $.Error.Code expected 'InvalidBucketName', got 'MalformedXML'; $.Error.Message expected 'The specified bucket is not valid.', got 'The XML you provided was not well-formed or did not validate against our published schema'; $.Error.BucketName missing (expected the rejected bucket name from the request URI, got None).

Cause 4 — ListDirectoryBuckets, fixture s3-directory-bucket-zone-and-configuration-elements step task#14: status 200 both sides; $.ListAllMyDirectoryBucketsResult.Buckets.Bucket expected a single Bucket entry (Name/BucketArn/CreationDate), got a two-element list containing an additional directory bucket that the recorded response does not list.

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout.
2. Cause 1: fixture s3-create-bucket-tags-and-config-3, step task#10 — CreateBucket against a Region-specific endpoint with a CreateBucketConfiguration that leaves LocationConstraint unspecified; inspect Error.Code/Error.Message.
3. Cause 2: fixture s3-directory-bucket-create-3, step task#11 — CreateBucket with a CreateBucketConfiguration whose Bucket.DataRedundancy is outside the DataRedundancy enum; inspect Error.Message.
4. Cause 3: fixture s3-directory-bucket-zones-1, step task#11 — CreateBucket for a directory bucket whose name does not satisfy the availability-zone suffix form; inspect Error.Code and the presence of Error.BucketName.
5. Cause 4: fixture s3-directory-bucket-zone-and-configuration-elements, step task#14 — ListDirectoryBuckets and compare the Buckets list membership against the recorded page.
