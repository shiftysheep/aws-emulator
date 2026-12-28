Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront__s3.cloudfront-s3-access-logging-delivery-positive
Issue-Key: apigateway__cloudfront__s3.cloudfront-s3-access-logging-delivery-positive|_poll_for_log_lines#24|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 1b2dd2d76a4103adc67af9484d53c70f18fff676

# apigateway__cloudfront__s3: CloudFront standard logging (legacy) to S3 never delivers an access-log object, so the log-delivery check reaches no verdict

> _Note: this issue was identified against the code base at commit `1b2dd2d76a4103adc67af9484d53c70f18fff676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
One net-new root cause in the apigateway__cloudfront__s3 behavioral group. It is the only failing check in this group that is not already owned by an open issue; the neighbouring open issues 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md (the edge data plane serves nothing), 20261025T174921Z-logs-cloudfront-cloudfront-vended-access-logs-are-never.md (CloudWatch-Logs vended delivery, standard logging v2) and 20261213T235154Z-cloudfront-firehose-iam-logs-s3-the-standard-logging--r2.md (standard logging v2 via S3+Firehose) describe adjacent surfaces but none of them carries this check's replay key, so standard logging (legacy) to S3 is unowned.

Cause 1 of 1: a distribution created with DistributionConfig.Logging{Enabled=true, Bucket=<bucket>.s3.amazonaws.com, Prefix=<prefix>} never produces any access-log object in that bucket, and the check consumes its whole per-check budget without reaching an assertion.

AWS: Smithy: CreateDistribution -> DistributionConfig.Logging is a LoggingConfig with members Enabled (boolean, default false), IncludeCookies, Bucket ("The Amazon S3 bucket to store the access logs in, for example, amzn-s3-demo-bucket.s3.amazonaws.com") and Prefix ("An optional string that you want CloudFront to prefix to the access log filenames"). The model describes the configuration only, not the delivery protocol, so for the delivery itself: recorded behavior only. The recordings show that once the distribution reaches Status=Deployed and viewer requests have been served, CloudFront asynchronously PUTs gzip-compressed objects under s3://<Bucket>/<Prefix> using the S3 Log Delivery group's WRITE grant, and each object's decompressed content is a tab-separated W3C-style log that begins with a '#Version:' and a '#Fields:' header line naming the fields (date, time, x-edge-location, sc-bytes, c-ip, cs-method, cs(Host), cs-uri-stem, sc-status, ...) followed by one line per request CloudFront served, with sc-status carrying the status the edge returned (200 for a successful origin fetch of the requested key). The field names in the header and the one-line-per-served-request structure are the requirement; the edge location, timestamps, bucket/prefix/key and IPs in any one line come from the request and the environment.

Emulator: no object is ever written under the configured prefix. The check performs its setup (CreateBucket + PutObject for the content bucket, CreateBucket + PutBucketOwnershipControls + PutBucketAcl granting WRITE/READ_ACP to http://acs.amazonaws.com/groups/s3/LogDelivery for the log bucket, CreateOriginAccessControl, CreateDistribution with the Logging block, PutBucketPolicy for the OAC), then waits for Status=Deployed, issues five viewer GETs at the published edge domain, and polls ListObjectsV2 on the log bucket. The suite reports `Error: Check timed out after 60.0s` — the check never gets past its polling loops to any assertion, so neither a delivered object nor a delivered log line with sc-status=200 is ever observed. (The group's edge data plane also serves nothing — see the open issue named above — so the viewer GETs that would seed the log never produce a served request either; both ends of this path have to work for a log line to exist.)

Why: a client that enables standard logging (legacy) and then reads the configured bucket to audit or bill on edge traffic finds the bucket permanently empty. Nothing distinguishes "logging is off", "delivery is merely delayed" and "this emulator never delivers", so no access-log-driven workflow (log parsing, cost/traffic analysis, security review, or the subsequent lifecycle/expiry of log objects) can be exercised at all. The configuration round-trips through GetDistributionConfig while having no effect, which is worse than a refusal.

Fix: the CloudFront distribution's access-log delivery component — the part of the CloudFront service state/edge request path that, for a distribution whose LoggingConfig.Enabled is true, records each request the edge served and periodically writes a gzip object under the configured Bucket/Prefix via the S3 object store (honouring the S3 Log Delivery group grant), emitting the '#Version:'/'#Fields:' header and one tab-separated record per served request. It depends on the CloudFront edge data-plane handler actually serving the viewer requests that are to be logged.

Traces: apigateway__cloudfront__s3.cloudfront-s3-access-logging-delivery-positive.

## Evidence
Verbatim from the replay:
  [mismatch] apigateway__cloudfront__s3.cloudfront-s3-access-logging-delivery-positive
  Error: Check timed out after 60.0s

Expected (AWS): after Status=Deployed and five successful viewer GETs of s3://<content-bucket>/<key> through the distribution, ListObjectsV2 on s3://<log-bucket>/<prefix> returns at least one object; GetObject on it returns gzip bytes whose decompressed text contains a '#Fields:' header and at least one tab-separated record referencing the requested key, with the sc-status field equal to "200".

Actual (emulator): no object is ever listed under the prefix and the check never reaches its assertions — it is cut off at the harness's 60 s cap while polling. The control-plane setup (CreateBucket, PutObject, PutPublicAccessBlock, PutBucketOwnershipControls, GetBucketAcl, PutBucketAcl with the S3 Log Delivery group grants, CreateOriginAccessControl, CreateDistribution with Logging{Enabled:true,...}, PutBucketPolicy) all succeeded first, so the gap is confined to log delivery (and to the edge fetches that feed it).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and run the behavioral suite (group apigateway__cloudfront__s3, check cloudfront-s3-access-logging-delivery-positive).
2. Create a private content bucket and PutObject a small text object into it.
3. Create a second bucket as the log destination, PutBucketOwnershipControls with ObjectOwnership=BucketOwnerPreferred, and PutBucketAcl granting WRITE and READ_ACP to the group URI http://acs.amazonaws.com/groups/s3/LogDelivery plus FULL_CONTROL to the owner.
4. CreateOriginAccessControl (sigv4/always/s3) and CreateDistribution with the content bucket as the S3 origin, the CachingDisabled cache policy, and Logging={Enabled:true, IncludeCookies:false, Bucket:'<log-bucket>.s3.amazonaws.com', Prefix:'cf-logs/'}; PutBucketPolicy on the content bucket allowing cloudfront.amazonaws.com with AWS:SourceArn = the distribution ARN.
5. Poll GetDistribution until Status=Deployed, then GET https://<DomainName>/<key> a few times.
6. Poll ListObjectsV2 on the log bucket with Prefix='cf-logs/'. Observe that no object ever appears, so no gzip access-log object with a '#Fields:' header and an sc-status=200 record for the requests served can be read back.
