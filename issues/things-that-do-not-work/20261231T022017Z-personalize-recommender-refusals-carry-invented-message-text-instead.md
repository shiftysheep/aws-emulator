Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-filter-and-recommender-validation
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-filter-and-recommender-validation personalize-recommender-reads-in-empty-domain-group
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|CreateRecommender|4xx->4xx|$.message
Issue-Key: personalize|DescribeRecommender|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 77a662d4a18baaba46c8b6f852c4af83ee32f7fc

# Personalize recommender refusals carry invented message text instead of AWS's wording

> _Note: this issue was identified against the code base at commit `77a662d4a18baaba46c8b6f852c4af83ee32f7fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecommender

## Description
Both recommender refusals return the right HTTP status and error code but a message the emulator composed itself rather than AWS's text for that error class. TWO causes, both on personalize.

Cause 1 of 2 — CreateRecommender in a Custom dataset group.
AWS: a recommender can only be created in a Domain dataset group; naming a Custom one is refused with HTTP 400 and the message `Please use a domain-specific Dataset Group to create the Recommender`. That message is entirely fixed text for this error class — it has no variable parts and in particular does not name the offending dataset group. (Smithy: CreateRecommender.datasetGroupArn is @required; the operation declares InvalidInputException, @httpError 400, whose doc is "Provide a valid value for the field or parameter.")
Emulator: HTTP 400, but the message is `Dataset group <datasetGroupArn> is a Custom dataset group. Recommenders can only be created in a Domain dataset group.` — two invented sentences that also interpolate the request's dataset group ARN, which AWS's message does not contain.
Why: a client or test that matches on AWS's refusal text to distinguish "wrong dataset group kind" from other InvalidInputException causes never matches, and anything logging the message records wording no AWS region produces.
Fix: the CreateRecommender handler's dataset-group-domain validation — emit AWS's fixed sentence instead of a composed one. Open issue `20261230T062607Z-personalize-createrecommender-words-the-domain-mismatch-refusal-with-an.md` describes this same wording defect but carries no replay key for this fixture step, so the cause is filed here with its binding.
Traces: personalize-filter-and-recommender-validation#task#5.

Cause 2 of 2 — DescribeRecommender for a recommender that does not exist.
AWS: HTTP 400 with the message `The given recommender does not exist: <recommenderArn>`. Fixed text is `The given recommender does not exist: `; the one variable part is the recommender ARN, echoed verbatim from the request's `recommenderArn`. (Smithy: DescribeRecommender declares ResourceNotFoundException with doc "Could not find the specified resource."; recommenderArn is @required.)
Emulator: HTTP 400, but the message is `Resource Arn <recommenderArn> does not exist.` — a generic resource-agnostic sentence that neither names the resource kind nor uses AWS's phrasing or word order.
Why: the refusal no longer tells a client which resource kind was missing, and text matching on the documented "does not exist" sentence fails; the generic wording suggests one shared not-found formatter is used for every Personalize resource kind rather than the per-resource text AWS returns.
Fix: the DescribeRecommender handler's not-found path (and the shared not-found message formatter it calls) — use the recommender-specific sentence.
Traces: personalize-recommender-reads-in-empty-domain-group#task#4.

## Evidence
Cause 1 (personalize-filter-and-recommender-validation#task#5, CreateRecommender): status 400 == 400, $.message diverges
  expected: 'Please use a domain-specific Dataset Group to create the Recommender'
  actual:   'Dataset group arn:aws:personalize:<region>:<account>:dataset-group/<name> is a Custom dataset group. Recommenders can only be created in a Domain dataset group.'

Cause 2 (personalize-recommender-reads-in-empty-domain-group#task#4, DescribeRecommender): status 400 == 400, $.message diverges
  expected: 'The given recommender does not exist: <recommenderArn>'
  actual:   'Resource Arn <recommenderArn> does not exist.'

In both clusters the status and error code match; only the message text is wrong, so the defect is the message templates, not the error classification.

## Steps to Reproduce
1. Replay fixture `personalize-filter-and-recommender-validation` step task#5: CreateRecommender against a Custom (non-domain) dataset group and compare $.message to 'Please use a domain-specific Dataset Group to create the Recommender'.
2. Replay fixture `personalize-recommender-reads-in-empty-domain-group` step task#4: DescribeRecommender for a recommender ARN that was never created and compare $.message to 'The given recommender does not exist: <recommenderArn>'.
