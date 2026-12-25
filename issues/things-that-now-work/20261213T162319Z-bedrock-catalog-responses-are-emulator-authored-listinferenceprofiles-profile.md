Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-catalog-list-inference-profiles
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-catalog-list-inference-profiles bedrock-foundation-model-availability-and-agreement-offers
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListInferenceProfiles|2xx->2xx|$.inferenceProfileSummaries[*]
Issue-Key: bedrock|ListFoundationModelAgreementOffers|2xx->2xx|$.offers[*].termDetails.legalTerm.url
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: b6e9b7cb2ab4e64b90bfa61c258a35cbb7766a49

# bedrock catalog responses are emulator-authored: ListInferenceProfiles profile set and the agreement offer legal-term URL diverge

> _Note: this issue was identified against the code base at commit `b6e9b7cb2ab4e64b90bfa61c258a35cbb7766a49`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInferenceProfiles

## Description
Two net-new causes, both in the bedrock control plane's catalog/offer data: the system-defined inference-profile catalog the emulator serves is not AWS's, and the agreement offer's legal-term document URL points at a host the emulator does not serve. Neither is covered by an open issue: the only neighbouring open issue, 20261212T071651Z-bedrock-listfoundationmodels-serves-an-emulator-authored-foundation-model.md, owns the ListFoundationModels catalog cluster only (that cluster is skipped here as already owned) and says nothing about inference profiles or agreement offers.

Cause 1 of 2: ListInferenceProfiles serves an emulator-authored system-defined inference-profile catalog (fixture bedrock-catalog-list-inference-profiles, step task#1).
AWS: Smithy: ListInferenceProfiles GET /inference-profiles -> ListInferenceProfilesResponse.inferenceProfileSummaries (list of InferenceProfileSummary; required inferenceProfileName, inferenceProfileArn, models, inferenceProfileId, status, type). InferenceProfileSummary.type documents SYSTEM_DEFINED as "The inference profile is defined by Amazon Bedrock" — i.e. the SYSTEM_DEFINED page is a service-owned catalog, not account state, so for a given region AWS returns a fixed, ordered set of cross-region profiles, one per routable foundation model, each with the profile's own name/description/id/ARN and its member model ARNs in the regions it routes to. Recorded behavior shows that catalog for us-west-2: at index 7 the profile is us.meta.llama3-1-70b-instruct-v1:0 ("US Meta Llama 3.1 70B Instruct", models in us-east-1/us-east-2/us-west-2, status ACTIVE, type SYSTEM_DEFINED), at index 8 us.meta.llama3-3-70b-instruct-v1:0, and so on.
Emulator: the response answers 200 but the page content is a different catalog from index 2 onward — every element from $.inferenceProfileSummaries[2] through $.inferenceProfileSummaries[93] mismatches. Where AWS has us.meta.llama3-1-70b-instruct-v1:0 at index 7, the emulator serves us.mistral.mistral-7b-instruct-v0:2 ("US Mistral AI Mistral 7B Instruct"); the profile membership, their createdAt/updatedAt values and the list order are all the emulator's own seed rather than Bedrock's published set.
Why: a client that resolves a cross-region inference profile by id or by position (the documented way to route inference across regions) does not find the profile AWS would return, or binds to a different model entirely; ARNs taken from this list then name profiles that do not exist on AWS, so profile-driven invocation and cost-tracking flows built against the emulator break on the real service.
Fix: the bedrock control-plane crate's system-defined inference-profile catalog data (the seed the ListInferenceProfiles handler pages over) — the membership, per-profile attributes and ordering must be the published Bedrock SYSTEM_DEFINED catalog for the region, not an emulator-authored list.
Traces: bedrock-catalog-list-inference-profiles#task#1 (cluster key service=bedrock|ListInferenceProfiles|status=200->200, 92 diverging list indices).

Cause 2 of 2: ListFoundationModelAgreementOffers serves a legal-term URL on a host the emulator does not serve (fixture bedrock-foundation-model-availability-and-agreement-offers, step task#3).
AWS: Smithy: ListFoundationModelAgreementOffers GET /list-foundation-model-agreement-offers/{modelId} -> offers (required); Offer.termDetails.legalTerm is shape LegalTerm with member url documented as "URL to the legal term document." The requirement is that the url dereferences to the legal-term document for the offer being served; the corpus deliberately does not assert the recorded literal URL ('<shaped-not-asserted>'), only that the announced authority is one the serving endpoint actually answers on.
Emulator: the offer is served with $.offers[0].termDetails.legalTerm.url set to the fixed off-environment literal 'https://s3.amazonaws.com/aws-mp-standard-contracts/Standard-Contract-for-AWS-Marketplace-2022-07-14.pdf' — an authority other than the one the emulator is reached on (verdict host_not_own), and one nothing in the emulated environment serves.
Why: a client that follows legalTerm.url to show or archive the contract before calling CreateFoundationModelAgreement is sent to a host outside the emulated environment; the fetch is refused, so the agreement-acceptance workflow cannot be exercised offline even though the offer listing itself answered 200.
Fix: the ListFoundationModelAgreementOffers handler's offer/term construction — legalTerm.url must be built from the endpoint the service is reached on (the same authority that answered the request) and point at a document that endpoint serves, instead of a hard-coded constant.
Traces: bedrock-foundation-model-availability-and-agreement-offers#task#3 (cluster key service=bedrock|ListFoundationModelAgreementOffers|status=200->200|keys=$.offers[0].termDetails.legalTerm.url).

## Evidence
Cause 1 — fixture bedrock-catalog-list-inference-profiles, step task#1, ListInferenceProfiles, expected 200 / actual 200:
  $.inferenceProfileSummaries[7]: expected {'inferenceProfileId': 'us.meta.llama3-1-70b-instruct-v1:0', 'inferenceProfileName': 'US Meta Llama 3.1 70B Instruct', 'description': 'Routes requests to Meta Llama 3.1 70B Instruct in us-east-1, us-east-2 and us-west-2.', 'createdAt': '2024-11-01T00:00:00Z', 'updatedAt': '2024-11-04T18:03:02.240465160Z', 'models': [meta.llama3-1-70b-instruct-v1:0 in us-east-1/us-east-2/us-west-2], 'status': 'ACTIVE', 'type': 'SYSTEM_DEFINED'}, got {'inferenceProfileId': 'us.mistral.mistral-7b-instruct-v0:2', 'inferenceProfileName': 'US Mistral AI Mistral 7B Instruct', ... models: mistral.mistral-7b-instruct-v0:2 ...}
  $.inferenceProfileSummaries[8]: expected us.meta.llama3-3-70b-instruct-v1:0, got a different profile
  divergence_key: service=bedrock|ListInferenceProfiles|status=200->200|keys=$.inferenceProfileSummaries[2] ... $.inferenceProfileSummaries[93] (every index from 2 to 93 diverges)
  owned_by: [] (net-new), stub_path: ""

Cause 2 — fixture bedrock-foundation-model-availability-and-agreement-offers, step task#3, ListFoundationModelAgreementOffers, expected 200 / actual 200:
  $.offers[0].termDetails.legalTerm.url: host_not_own — expected an authority the serving endpoint answers on ('<shaped-not-asserted>'), got 'https://s3.amazonaws.com/aws-mp-standard-contracts/Standard-Contract-for-AWS-Marketplace-2022-07-14.pdf'
  owned_by: [] (net-new), stub_path: ""

Replay summary for the run: trace_set_id simparity-wire-aws-v1, emulator_up true, 362 steps (315 passed, 47 mismatched), score 87.0%.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture bedrock-catalog-list-inference-profiles step task#1 — GET /inference-profiles (ListInferenceProfiles) against the bedrock control-plane endpoint with no filters. Compare the returned inferenceProfileSummaries list element-by-element with the recorded AWS page: from index 2 onward the profile identity, attributes and order differ (index 7 is us.mistral.mistral-7b-instruct-v0:2 instead of us.meta.llama3-1-70b-instruct-v1:0).
3. Cause 2: replay fixture bedrock-foundation-model-availability-and-agreement-offers step task#3 — GET /list-foundation-model-agreement-offers/{modelId} (ListFoundationModelAgreementOffers) for the fixture's model id, then read $.offers[0].termDetails.legalTerm.url: it names s3.amazonaws.com rather than the authority that served the response, and no request to it is served by the emulated environment.
