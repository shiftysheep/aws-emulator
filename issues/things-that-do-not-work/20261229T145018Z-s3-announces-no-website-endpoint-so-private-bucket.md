Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.private-bucket-website-404-routing-rule-never-fires-as-missing-keys-are-denied s3.private-bucket-website-endpoint-denies-then-reports-no-configuration-after-delete s3.private-bucket-website-prefix-routing-rule-redirects-without-granting-read s3.website-endpoint-cname-in-own-zone-resolves-to-the-endpoint-addresses-and-an-unpublished-sibling-rejected-with-nxdomain
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.private-bucket-website-404-routing-rule-never-fires-as-missing-keys-are-denied|_site_root#10|CapabilityNotOffered|forms = ctx.s3_website_urls(
Issue-Key: s3.private-bucket-website-endpoint-denies-then-reports-no-configuration-after-delete|_site_root#12|CapabilityNotOffered|forms = ctx.s3_website_urls(
Issue-Key: s3.private-bucket-website-prefix-routing-rule-redirects-without-granting-read|_site_root#12|CapabilityNotOffered|forms = ctx.s3_website_urls(
Issue-Key: s3.website-endpoint-cname-in-own-zone-resolves-to-the-endpoint-addresses-and-an-unpublished-sibling-rejected-with-nxdomain|run#12|CapabilityNotOffered|website_host = urllib.parse.urlsplit(ctx.s3_website_urls([aws_url], bucket)[0]).hostname.lower()
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# S3 announces no website endpoint, so private-bucket website routing and the website CNAME cannot be exercised

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBucketWebsite

## Description
Cause 1 of 1: the emulator publishes no S3 website endpoint at all, so every behaviour reached through the website host is unreachable.
AWS: a bucket with a website configuration is served on a website endpoint (bucket.s3-website-<region>.amazonaws.com / bucket.s3-website.<region>.amazonaws.com), which is a different host from the REST endpoint and behaves differently: on a PRIVATE bucket it answers 403 for a missing key (so a 404 routing rule never fires), a prefix routing rule redirects without granting read, after DeleteBucketWebsite the endpoint reports no website configuration, and a CNAME published in the bucket's own zone resolves to the endpoint's addresses while an unpublished sibling resolves NXDOMAIN.
Emulator: resolving the website URL raises simparity.behavioral.context.CapabilityNotOffered: the emulator offers no S3 website endpoint (the run names no website endpoint template: s3_website_url=, SIMPARITY_S3_WEBSITE_URL) — the emulator announces no such endpoint, so no request is ever made.
Why: a client that hosts a static site on S3 has no endpoint to point a browser or a CNAME at; the whole website data plane, including its distinctive 403-for-missing-key and routing-rule behaviour, is absent. A related open issue, 20261126T115748Z-s3-the-static-website-data-plane-is-unreachable.md, carries other website checks but not these four; they are filed here because the report binds no owner to them.
Fix: the s3 service's endpoint publication and the website request handler — announce a website endpoint template and serve the website host's semantics from bucket website configuration in s3 state.
Traces: s3.private-bucket-website-404-routing-rule-never-fires-as-missing-keys-are-denied, s3.private-bucket-website-endpoint-denies-then-reports-no-configuration-after-delete, s3.private-bucket-website-prefix-routing-rule-redirects-without-granting-read, s3.website-endpoint-cname-in-own-zone-resolves-to-the-endpoint-addresses-and-an-unpublished-sibling-rejected-with-nxdomain.

## Evidence
All four checks fail at context.py line 664 with simparity.behavioral.context.CapabilityNotOffered: the emulator offers no S3 website endpoint (the run names no website endpoint template: s3_website_url=, SIMPARITY_S3_WEBSITE_URL).

## Steps to Reproduce
1. Create a bucket, PutBucketWebsite with an index/error document and a routing rule, and keep the bucket private.
2. Ask the emulator for the bucket's website endpoint URL: none is published.
3. There is therefore no host on which to GET a missing key (expected 403), follow the prefix routing rule, or resolve a website CNAME.
