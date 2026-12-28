Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3.layer-publish-rejected-for-a-bucket-in-another-region
Issue-Key: lambda__s3.layer-publish-rejected-for-a-bucket-in-another-region|run#15|AssertionError|assert got == ("InvalidParameterValueException", want_msg), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 8337eca6af8a50042d40570b3efbc019dd48602c

# lambda__s3: PublishLayerVersion from a bucket in another region wraps the wrong inner S3 error — AuthorizationHeaderMalformed instead of PermanentRedirect

> _Note: this issue was identified against the code base at commit `8337eca6af8a50042d40570b3efbc019dd48602c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishLayerVersion

## Description
One root cause, grounded in the single net-new failing check under the `lambda__s3` heading. It is not marked ALREADY FILED or OWNED in the replay report. Earlier records that touched foreign-region layer sources (20261027T070029Z-lambda-six-net-new-root-causes-layer-region.md, 20261109T152638Z-lambda-accepts-requests-aws-refuses-with-400-qualified.md) are resolved and concerned the refusal being ABSENT; the call is now refused with the right class and status, so this is a message divergence, not a reopened refusal.

Cause 1 of 1: the S3 error Lambda wraps when it fetches a cross-region layer source is the signing-region complaint, not the redirect.
AWS:      Smithy: lambda PublishLayerVersion, POST /2018-10-31/layers/{LayerName}/versions, success 201, errors include InvalidParameterValueException (client, httpError 400). Recorded behavior: a Content.S3Bucket that lives in a region other than the layer's own region is refused 400 InvalidParameterValueException whose message wraps the S3 fault Lambda's own GetObject met — "Error occurred while GetObject. S3 Error Code: PermanentRedirect. S3 Error Message: The bucket is in this region: <bucket-region>. Please use this region to retry the request". Fixed text: everything except <bucket-region>, which is the region the named bucket actually lives in (taken from state); no version is minted.
Emulator: the same code and status, but the wrapped S3 fault is a different one — "Error occurred while GetObject. S3 Error Code: AuthorizationHeaderMalformed. S3 Error Message: The authorization header is malformed; the region '<caller-region>' is wrong; expecting '<bucket-region>'". The emulator's S3 GetObject answers the signing-region error (AuthorizationHeaderMalformed) for a bucket in another region, where AWS answers the redirect (PermanentRedirect, HTTP 301) and names the bucket's region as a location hint.
Why:      a client keying on the wrapped S3 error code to decide what to do next — PermanentRedirect says "retry in the bucket's region", AuthorizationHeaderMalformed says "your signature was built for the wrong region" — mis-diagnoses the failure; tooling that parses the region out of the redirect sentence finds a different sentence shape.
Fix:      s3's GetObject handling of a request for a bucket in another region (it must answer PermanentRedirect with the bucket's region, not AuthorizationHeaderMalformed), and/or the lambda layer-content fetch path that wraps that S3 fault into InvalidParameterValueException.
Traces:   lambda__s3.layer-publish-rejected-for-a-bucket-in-another-region

## Evidence
Check lambda__s3.layer-publish-rejected-for-a-bucket-in-another-region:
  Positive control passes: publishing the same archive from a bucket in the layer's own region mints version 1.
  Call: PublishLayerVersion(LayerName=<layer>, Content={'S3Bucket': <bucket in another region>, 'S3Key': 'layer.zip'}).
  Expected: ('InvalidParameterValueException', "Error occurred while GetObject. S3 Error Code: PermanentRedirect. S3 Error Message: The bucket is in this region: <bucket-region>. Please use this region to retry the request").
  Actual:   ('InvalidParameterValueException', "Error occurred while GetObject. S3 Error Code: AuthorizationHeaderMalformed. S3 Error Message: The authorization header is malformed; the region '<caller-region>' is wrong; expecting '<bucket-region>'").
  The region names in the recorded run are whichever regions the run used; the requirement is the error code PermanentRedirect and the sentence "The bucket is in this region: <bucket-region>. Please use this region to retry the request".

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Create a bucket in the caller's region and a second bucket in a different region, and put the same layer zip in both.
3. PublishLayerVersion with Content pointing at the same-region bucket — it must mint version 1.
4. PublishLayerVersion with Content pointing at the other-region bucket and read the error code and message; AWS wraps S3's PermanentRedirect, the emulator wraps AuthorizationHeaderMalformed.
5. Confirm ListLayerVersions still reports only [1].
