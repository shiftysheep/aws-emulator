Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.bot-recommendation-completes-and-serves-its-results
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.bot-recommendation-completes-and-serves-its-results|_presigned_s3_url#39|AssertionError|assert parts.scheme == "https" and _S3_HOST.search(host), (
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 7e8d505865f5bc8b50d4b3d7f3496475cdfa7956

# lexv2-models DescribeBotRecommendation serves botRecommendationResults URLs that are not presigned S3 object URLs — botLocaleExportUrl is minted on the emulator's own bare host, not an S3 endpoint host

> _Note: this issue was identified against the code base at commit `7e8d505865f5bc8b50d4b3d7f3496475cdfa7956`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBotRecommendation

## Description
Cause 1 of 1: once a bot recommendation reaches Available, the two result members of botRecommendationResults are not presigned Amazon S3 object URLs — they are URLs minted on the emulator's own bare address instead of on an S3 endpoint host.
Failing check: lexv2-models.bot-recommendation-completes-and-serves-its-results.

AWS: Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json) models DescribeBotRecommendation as GET /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/botrecommendations/{botRecommendationId} (200) whose output carries botRecommendationResults: BotRecommendationResults with members botLocaleExportUrl ("The presigned URL link of the recommended bot definition.") and associatedTranscriptsUrl ("The presigned url link of the associated transcript."), both targeting the shape PresignedS3Url (string, @length 1..1024), plus statistics. The shape name and both member docs state the contract: each member is a *presigned S3* URL — an https URL whose host is an Amazon S3 endpoint host (virtual-hosted `<bucket>.s3.<region>.amazonaws.com` or path-style `s3.<region>.amazonaws.com`), whose path names the object being served, and whose query carries the SigV4 presign parameters (X-Amz-Signature, or Signature for SigV2). The two members address two different objects (the recommended bot definition archive and the associated-transcripts file), so they are never one and the same URL.
Emulator: for an Available recommendation the emulator serves botLocaleExportUrl as scheme 'https' on host '127.0.0.1' — a bare loopback address, not an S3 endpoint host (it matches none of the S3 host forms `(^|.)s3([.-]<token>)*.`). The value is therefore not an S3 object URL at all: it does not address the S3 surface the emulator itself serves objects on, and the check fails before it can even inspect the object path and the signature query, so associatedTranscriptsUrl is unverified by the same defect.
Why: the Automated Chatbot Designer result surface is unusable end to end. A client that follows botRecommendationResults to download the recommended bot definition (or to hand the URL to another component, or to re-sign/parse it as an S3 object reference — bucket, key, expiry) gets a value from which no bucket or key can be derived and which no S3 client will accept; tooling that validates the member as a presigned S3 URL rejects the response outright. Any pipeline that imports the recommended definition via StartImport, or archives the associated transcripts, breaks at this step even though the job completed successfully.
Fix: the result-URL minting of the bot-recommendation job in the lexmodelsv2 crate — the presign helper that DescribeBotRecommendation's botRecommendationResults (and the job completion path that stores those members) uses must presign against the S3 service endpoint for the bucket/key it actually wrote the bot-locale export and associated-transcripts objects to, producing an https URL on an S3 endpoint host with the object key as the path and the SigV4 presign query, and must mint two distinct URLs for the two distinct objects. The host must never be the emulator's own bare address or any non-S3 host.
Traces: lexv2-models.bot-recommendation-completes-and-serves-its-results, at the first assertion in _presigned_s3_url after the poll for botRecommendationStatus == 'Available' returns.

Relation to filed issues: this is a NEXT divergence behind the now-fixed 20261213T174226Z-lexv2-models-3-net-new-causes-on-the.md (Cause 1 there was the job terminating Failed and never serving botRecommendationResults at all). The job now reaches Available, so the result-member contract that issue listed as a never-reached post-condition is exercised for the first time and diverges. No open lexv2-models issue (20261216T213422Z-lexv2-models-10-net-new-causes-refusals-aws.md, 20261218T104945Z-…-describeimport…, 20261220T053714Z-…-descriptive-bot-builder-generation…, 20261223T085833Z-…-describeslot…, 20261223T085833Z-…-listbuiltinslottypes…) names DescribeBotRecommendation's result URLs.

## Evidence
Suite simparity-behavioral-aws-v1, service heading `### lexv2-models` (77/88 passed).

[mismatch] lexv2-models.bot-recommendation-completes-and-serves-its-results:
  File "check_lexv2_models_bot_recommendation_completes_and_serves_its_results.py", line 294, in run
    urls = [_presigned_s3_url(results, m) for m in ("botLocaleExportUrl", "associatedTranscriptsUrl")]
  File "...", line 139, in _presigned_s3_url
    assert parts.scheme == "https" and _S3_HOST.search(host), (...)
  AssertionError: botLocaleExportUrl is served as scheme 'https' on host '127.0.0.1', not an https S3 host

Expected (AWS): botRecommendationResults.botLocaleExportUrl and .associatedTranscriptsUrl are each an https URL whose host is an S3 endpoint host (matching `(^|\.)s3([.-][0-9a-z-]+)*\.`, e.g. the virtual-hosted `<bucket>.s3.<region>.amazonaws.com` or path-style `s3.<region>.amazonaws.com` form), whose path (non-empty after stripping '/') names the object, and whose query carries X-Amz-Signature (or Signature); the two values differ from each other. PresignedS3Url is bounded @length 1..1024.
Actual (emulator): botLocaleExportUrl's host is the emulator's own bare address; the scheme is https but the host is not an S3 host, so the member is not a presigned S3 object URL. The object-path and signature-query assertions, the "the two URLs differ" assertion and the statistics assertions that follow are never reached.

Note on variable parts: the literal host shown above and any bucket name, bot id or recommendation id from a run are that run's values, not requirements. The requirement is structural: an https presigned URL on the S3 endpoint host serving the object, carrying the object key as its path and the presign signature in its query, one per result object.

## Steps to Reproduce
1. Create an IAM role Lex V2 may assume (trust principal lexv2.amazonaws.com) and attach an inline policy granting s3:ListBucket on the bucket and s3:GetObject on its objects.
2. Create an S3 bucket and upload ~20 JSON conversations in the Lex transcript input format (Participants with an AGENT and a CUSTOMER, Version "1.1.0", Transcript turns of ParticipantId/Id/Content) under prefix "conversations".
3. CreateBot with that role; poll DescribeBot until botStatus == "Available". CreateBotLocale(botId, "DRAFT", "en_US", nluIntentConfidenceThreshold=0.4); poll until botLocaleStatus == "NotBuilt".
4. StartBotRecommendation(botId, botVersion="DRAFT", localeId="en_US", transcriptSourceSetting={"s3BucketTranscriptSource": {"s3BucketName": <bucket>, "pathFormat": {"objectPrefixes": ["conversations"]}, "transcriptFormat": "Lex"}}).
5. Poll DescribeBotRecommendation(botId, "DRAFT", "en_US", botRecommendationId) until botRecommendationStatus == "Available".
6. Read botRecommendationResults.botLocaleExportUrl and .associatedTranscriptsUrl and split each URL. Expect: scheme https; host an S3 endpoint host for the bucket holding the generated objects; a non-empty object path; a query containing X-Amz-Signature (or Signature); the two URLs distinct; each value within PresignedS3Url's 1..1024 length. Observed: botLocaleExportUrl's host is the emulator's own bare address, matching no S3 host form, so it is not a presigned S3 object URL.
7. Fetching either URL with an S3 client, or deriving bucket/key from it, is impossible for the same reason.
