Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__mediapackagev2.oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy cloudfront__mediapackagev2.mediapackagev2-origin-without-oac-rejected-beside-signed-twin
Issue-Key: cloudfront__mediapackagev2.oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy|run#31|AssertionError|assert edge == 404, (
Issue-Key: cloudfront__mediapackagev2.mediapackagev2-origin-without-oac-rejected-beside-signed-twin|run#29|AssertionError|assert signed == 404, f"the OAC-signed twin answered {signed!r}, want the origin's 404"
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 5bd69ce9d1b7145b494a1fb84dd31baa9f15ba56

# cloudfront__mediapackagev2: an OAC-signed request through a Deployed distribution is refused 403 by the MediaPackage v2 origin endpoint policy that grants that very distribution

> _Note: this issue was identified against the code base at commit `5bd69ce9d1b7145b494a1fb84dd31baa9f15ba56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutOriginEndpointPolicy

## Description
Cause 1 of 1: a CloudFront distribution whose MediaPackage v2 origin carries an OriginAccessControlId (OriginAccessControlOriginType=mediapackagev2, SigningBehavior=always, SigningProtocol=sigv4) is refused at the origin with 403 even though the origin endpoint's resource policy explicitly allows it. Failing checks: cloudfront__mediapackagev2.oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy, cloudfront__mediapackagev2.mediapackagev2-origin-without-oac-rejected-beside-signed-twin.

AWS: Smithy (mediapackagev2) models PutOriginEndpointPolicy POST /channelGroup/{ChannelGroupName}/channel/{ChannelName}/originEndpoint/{OriginEndpointName}/policy with a required Policy (PolicyText, @length max 6144) and GetOriginEndpointPolicy returning it verbatim; the model says nothing about data-plane authorization, so the authorization contract is recorded behavior only, documented at https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/private-content-restricting-access-to-mediapackage.html. Recorded behavior: with an endpoint policy whose single statement is Effect=Allow, Principal={"Service":"cloudfront.amazonaws.com"}, Action=mediapackagev2:GetObject, Resource=<the origin endpoint ARN>, Condition StringEquals AWS:SourceArn=<the distribution ARN>, a GET of the endpoint's HLS manifest arriving through that distribution's edge is ADMITTED, and because the channel has been fed no ingest the packager answers 404 (no content). The same manifest fetched directly, unsigned, is refused 403 — the emulator already gets that half right (the direct unsigned GET asserted 403 and passed). Equally, a second origin on the SAME distribution and SAME endpoint with an empty OriginAccessControlId is refused 403, while its OAC-signed twin is admitted and answers 404; the policy grant covers every request the distribution sends, so only the presence of the OAC sigv4 signature distinguishes them.

Emulator: every GET through the edge answers 403, signed or not. In oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy the assertion is `AssertionError: GET through the OAC distribution answered 403; want the origin's no-content 404, which only a request the endpoint policy admits can reach` — the poll ran its whole 300 s budget and never saw anything but 403. In mediapackagev2-origin-without-oac-rejected-beside-signed-twin the same shape appears as `AssertionError: the OAC-signed twin answered 403, want the origin's 404`. The edge does answer (this is not an unreachable-edge case like the open issues 20261029T175823Z-cloudfront-s3-an-oac-protected-s3-origin-never.md or 20261025T220525Z-cloudfront-lambda-the-oac-signed-lambda-function-url.md, which never obtain any response at all) — it answers, with the refusal. So the OAC-signed and the unsigned request are indistinguishable to the emulator: either the edge does not sigv4-sign the forwarded request for the origin's OriginAccessControlId, or the MediaPackage v2 data plane does not evaluate the endpoint policy's Service principal + AWS:SourceArn condition and refuses everything by default.

Why: a client relying on AWS's behavior cannot build the documented private-content topology at all. The whole point of the MediaPackage v2 origin endpoint policy plus a mediapackagev2-type OAC is that CloudFront, and only CloudFront acting for the named distribution, can read the endpoint while direct viewers are refused. Against the emulator the permitted path is refused identically to the forbidden one, so a player behind the distribution gets 403 for content that exists, no positive case of the policy can be exercised, and the negative case (403 for an unsigned origin) is indistinguishable from a blanket deny — the emulator looks correct on the refusal only by accident.

Fix: belongs in the CloudFront edge's origin-request path (the OAC sigv4 signing of the forwarded request, keyed off the origin's OriginAccessControlId and the OAC's OriginAccessControlOriginType/SigningBehavior) and in the MediaPackage v2 data-plane authorizer that evaluates the stored origin endpoint policy — the Service principal cloudfront.amazonaws.com, the mediapackagev2:GetObject action, the Resource match against the origin endpoint ARN and the AWS:SourceArn condition against the signing distribution's ARN — plus whatever state carries the signature from one to the other. An admitted request must then fall through to the manifest handler, which with no ingested content answers 404, not 403.

Traces: cloudfront__mediapackagev2.oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy (line 201: `assert edge == 404`), cloudfront__mediapackagev2.mediapackagev2-origin-without-oac-rejected-beside-signed-twin (line 207: `assert signed == 404`).

## Evidence
Expected (AWS): a GET of the origin endpoint's HLS manifest through the Deployed distribution whose origin carries the mediapackagev2 OAC is admitted by the endpoint policy and answers HTTP 404 (endpoint exists, no content ingested). The same manifest fetched directly, and the twin origin on the same distribution with no OriginAccessControlId, are refused HTTP 403.

Actual (emulator): both the OAC-signed edge path and the unsigned paths answer HTTP 403. Polling the signed path to its 300 s budget never yields anything but 403.

  cloudfront__mediapackagev2.oac-signed-distribution-request-passes-mediapackagev2-endpoint-policy
    AssertionError: GET through the OAC distribution answered 403; want the origin's no-content 404, which only a request the endpoint policy admits can reach

  cloudfront__mediapackagev2.mediapackagev2-origin-without-oac-rejected-beside-signed-twin
    AssertionError: the OAC-signed twin answered 403, want the origin's 404

The direct unsigned GET asserted 403 and PASSED in both checks, so the stored policy is readable and the deny side works; only the admit side is missing. Status codes (403 vs 404) are the requirement here; the host, port, distribution id, channel-group/channel/endpoint names and ARNs in any one run are per-run values, not part of the contract.

## Steps to Reproduce
1. mediapackagev2: CreateChannelGroup, CreateChannel, then CreateOriginEndpoint with ContainerType=TS and one HlsManifest (ManifestName=index). Note the returned manifest Url and the endpoint Arn.
2. cloudfront: CreateOriginAccessControl with OriginAccessControlOriginType=mediapackagev2, SigningBehavior=always, SigningProtocol=sigv4.
3. cloudfront: CreateDistributionWithTags with one origin whose DomainName is the channel group's EgressDomain, a CustomOriginConfig with OriginProtocolPolicy=https-only, and OriginAccessControlId set to the OAC from step 2; default behavior targeting it; CustomErrorResponses for 403 and 404 with ErrorCachingMinTTL=0.
4. mediapackagev2: PutOriginEndpointPolicy on the endpoint with Effect=Allow, Principal={"Service":"cloudfront.amazonaws.com"}, Action=mediapackagev2:GetObject, Resource=<endpoint Arn>, Condition StringEquals AWS:SourceArn=<distribution ARN>. GetOriginEndpointPolicy confirms it round-trips.
5. GET the manifest Url directly (unsigned) -> 403, as AWS does.
6. Wait for GetDistribution Status=Deployed, then GET <distribution DomainName> + <manifest path>.
   Expected 404 (admitted, no content). Observed 403, for the whole polling budget.
7. Variant (second check): add a second origin on the same distribution for the same egress domain with OriginAccessControlId="" and a cache behavior PathPattern=*/plain.m3u8, and a second manifest on the endpoint. The OAC-signed manifest must answer 404 and the un-OAC'd one 403; the emulator answers 403 for both.
