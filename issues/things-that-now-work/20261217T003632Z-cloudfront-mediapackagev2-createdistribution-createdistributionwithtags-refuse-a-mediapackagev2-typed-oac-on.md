Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__mediapackagev2.mediapackagev2-oac-on-non-packager-domain-rejected cloudfront__mediapackagev2.mediapackagev2-origin-without-oac-rejected-beside-signed-twin cloudfront__mediapackagev2.oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy
Issue-Key: cloudfront__mediapackagev2|CreateDistribution|IllegalOriginAccessConfiguration
Issue-Key: cloudfront|CreateDistributionWithTags|IllegalOriginAccessConfiguration
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 1256e67c9b9c329ed1f572d2ec21d546b67507b2

# CreateDistribution/CreateDistributionWithTags refuse a mediapackagev2-typed OAC on a MediaPackage v2 egress-domain origin with IllegalOriginAccessConfiguration

> _Note: this issue was identified against the code base at commit `1256e67c9b9c329ed1f572d2ec21d546b67507b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: an origin whose DomainName is a MediaPackage v2 channel group's egress domain is not recognised as a `mediapackagev2`-type origin, so attaching an OAC whose OriginAccessControlOriginType is `mediapackagev2` to it is refused as an origin-type mismatch. Failing checks: cloudfront__mediapackagev2.mediapackagev2-oac-on-non-packager-domain-rejected, cloudfront__mediapackagev2.mediapackagev2-origin-without-oac-rejected-beside-signed-twin, cloudfront__mediapackagev2.oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy.

AWS: Smithy (cloudfront): OriginAccessControlOriginTypes enum values are s3 | mediastore | mediapackagev2 | lambda; error IllegalOriginAccessConfiguration is a client error, httpError 400, documented as "An origin cannot contain both an origin access control (OAC) and an origin access identity (OAI)." AWS documents attaching a `mediapackagev2`-typed OAC to a CloudFront origin whose DomainName is the MediaPackage v2 channel group's EgressDomain (https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/private-content-restricting-access-to-mediapackage.html). AWS therefore ACCEPTS CreateDistribution/CreateDistributionWithTags for a CustomOriginConfig origin whose DomainName is that egress domain and whose OriginAccessControlId names a `mediapackagev2`-typed OAC, and refuses the same OAC only when the origin's domain is of a different type (e.g. an S3 bucket domain), where it answers 400 IllegalOriginAccessConfiguration with message "Illegal configuration: The origin type and OAC origin type differ" (recorded behavior; the first check's negative half matched this exactly).

Emulator: the ACCEPT half is refused too. CreateDistribution (check 1, the control distribution on the egress domain) and CreateDistributionWithTags (checks 2 and 3, the only call they make) answer 400 IllegalOriginAccessConfiguration with the message "Illegal configuration: The origin type and OAC origin type differ" even though the origin's DomainName is exactly the EgressDomain returned by CreateChannelGroup for that account/region and the OAC's type is `mediapackagev2`. Nothing is created, so no distribution, no edge behaviour and no OAC signing can be exercised. The emulator's origin-type classifier evidently maps every non-S3/non-mediastore/non-lambda custom origin domain to a type other than `mediapackagev2`, i.e. it does not treat a MediaPackage v2 egress domain as a packager origin.

Why: the documented way to put CloudFront in front of a MediaPackage v2 origin endpoint — a `mediapackagev2` OAC signing requests to the channel group's egress domain — cannot be built at all against the emulator. Any client, IaC template or tutorial following the MediaPackage-behind-CloudFront pattern dies on the very first CreateDistribution with a 400 that AWS reserves for a genuine type mismatch, and there is no workaround short of dropping the OAC.

Fix: the CreateDistribution / CreateDistributionWithTags handler's OAC-versus-origin validation — the predicate that derives an origin's OAC origin type from its DomainName must classify a MediaPackage v2 egress domain (the host form published by mediapackagev2 CreateChannelGroup.EgressDomain, which is also the host of the origin endpoint manifest URLs) as `mediapackagev2`, and keep refusing only the genuine mismatches. Note the open issue 20261029T175823Z-cloudfront-s3-an-oac-protected-s3-origin-never.md covers S3-OAC edge behaviour and does NOT cover this classification gap.

Traces: the three failing checks listed above; in check 1 the refusal half (packager OAC on <bucket>.s3.<region>.amazonaws.com) PASSED with the expected code and message, and the failure is the next call, the control CreateDistribution on the egress domain.

## Evidence
Expected (AWS): CreateDistribution with Origins[0].DomainName = the channel group's EgressDomain and Origins[0].OriginAccessControlId = an OAC with OriginAccessControlOriginType "mediapackagev2" succeeds and returns a Distribution whose origin reads back with that DomainName and OriginAccessControlId; the identical OAC on an S3 bucket domain is refused 400 IllegalOriginAccessConfiguration "Illegal configuration: The origin type and OAC origin type differ".

Actual (emulator): both are refused identically.
  botocore.errorfactory.IllegalOriginAccessConfiguration: An error occurred (IllegalOriginAccessConfiguration) when calling the CreateDistribution operation: Illegal configuration: The origin type and OAC origin type differ
  botocore.errorfactory.IllegalOriginAccessConfiguration: An error occurred (IllegalOriginAccessConfiguration) when calling the CreateDistributionWithTags operation: Illegal configuration: The origin type and OAC origin type differ

Message anatomy: "Illegal configuration: The origin type and OAC origin type differ" is entirely fixed text with no request-derived parts; the defect is not the wording but that it is emitted for a configuration AWS accepts.

## Steps to Reproduce
1. mediapackagev2: CreateChannelGroup(ChannelGroupName=<g>) and keep the returned EgressDomain.
2. cloudfront: CreateOriginAccessControl with OriginAccessControlConfig {OriginAccessControlOriginType: "mediapackagev2", SigningBehavior: "always", SigningProtocol: "sigv4"} and keep its Id.
3. cloudfront: CreateDistribution (or CreateDistributionWithTags) with one origin: DomainName = the EgressDomain from step 1, a CustomOriginConfig (https-only, TLSv1.2), and OriginAccessControlId = the Id from step 2.
4. Observe 400 IllegalOriginAccessConfiguration "Illegal configuration: The origin type and OAC origin type differ"; AWS creates the distribution.
5. Control: repeat step 3 with DomainName = <bucket>.s3.<region>.amazonaws.com — that request is correctly refused with the same code/message, confirming only the egress-domain classification is wrong.
