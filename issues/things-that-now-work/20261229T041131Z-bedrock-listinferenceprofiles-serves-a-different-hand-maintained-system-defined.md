Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-catalog-list-inference-profiles
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-catalog-list-inference-profiles
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListInferenceProfiles|2xx->2xx|$.inferenceProfileSummaries[*]
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 02a89fa0ddeb0bb9e58a4d58ef18d32c429d689c

# ListInferenceProfiles serves a different hand-maintained system-defined inference-profile catalog

> _Note: this issue was identified against the code base at commit `02a89fa0ddeb0bb9e58a4d58ef18d32c429d689c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInferenceProfiles

## Description
Cause 1 of 1: ListInferenceProfiles answers 200 with an inferenceProfileSummaries list whose membership, per-entry content and ordering do not match the system-defined inference-profile catalog AWS serves - every entry of the recorded page diverges (the cluster's key list spans $.inferenceProfileSummaries[0] through $.inferenceProfileSummaries[103]).

AWS: Smithy - ListInferenceProfiles (GET /inference-profiles, output member inferenceProfileSummaries targeting InferenceProfileSummaries, @paginated items=inferenceProfileSummaries). The model does not enumerate the catalog itself, so for the catalog's contents this is recorded behavior only: with no typeEquals filter, AWS returns one InferenceProfileSummary per SYSTEM_DEFINED cross-Region inference profile, each carrying inferenceProfileId, inferenceProfileArn, inferenceProfileName, description, models[].modelArn (one entry per Region the profile routes to), status ACTIVE, type SYSTEM_DEFINED, createdAt and updatedAt, and the entries arrive in a stable catalog order. The recorded page's entry at a given position belongs to a specific profile - e.g. the recording's third entry is the us.meta.llama3-3-70b-instruct-v1:0 profile ('US Meta Llama 3.3 70B Instruct', routing to the us-east-1/us-east-2/us-west-2 foundation-model ARNs) and its fourth is the us.deepseek.r1-v1:0 profile. The profile ids, names, descriptions, model-ARN sets and lifecycle timestamps are properties of AWS's catalog, not of a run; only the account id inside each inferenceProfileArn and the emulator's host are environment-specific.

Emulator: 200 with a list whose entries at the corresponding positions are different profiles - at the third position it serves the us.anthropic.claude-3-5-sonnet-20240620-v1:0 profile instead of us.meta.llama3-3-70b-instruct-v1:0 - and the mismatch continues across all 104 compared positions, so the served catalog differs from AWS's in which profiles it contains and in the order it lists them, and the timestamps of the entries it does share differ too.

Why: ListInferenceProfiles is how a client discovers which cross-Region inference profile ids it may pass as modelId to InvokeModel/Converse. Against this emulator a client enumerates profiles AWS does not serve and never sees profiles AWS does (including the Llama 3.3 and DeepSeek-R1 US profiles), so profile discovery, any id selected from the first page, and any assertion over the catalog's contents or order are all wrong - while the call looks successful.

Fix: the ListInferenceProfiles handler's seeded inference-profile catalog in the bedrock control-plane crate's state/catalog data (the same class of defect as the hand-maintained foundation-model catalog) - the system-defined profile set, each entry's fields and the list order must be brought in line with the recorded AWS catalog, with only the account id in each ARN taken from the caller's account.

Traces: bedrock-catalog-list-inference-profiles#task#1.

Related but NOT covering this: open issue 20261228T072533Z-bedrock-listfoundationmodels-serves-a-stale-hand-maintained-foundation-model.md owns the ListFoundationModels catalog cluster; this ListInferenceProfiles cluster is reported unowned (owned_by=[], stub_path="").

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (137 fixtures, 768 steps, 725 passed, 23 divergence clusters; emulator_up=true, bootstrap_signal=false).

bedrock-catalog-list-inference-profiles#task#1, ListInferenceProfiles, expected 200 / actual 200, verdict mismatch.
divergence_key: service=bedrock|ListInferenceProfiles|status=200->200|keys=$.inferenceProfileSummaries[0],$.inferenceProfileSummaries[1],...,$.inferenceProfileSummaries[103] (every position of the page).

Reported detail (first two positions of the diff):
  $.inferenceProfileSummaries[2]: expected {'inferenceProfileId': 'us.meta.llama3-3-70b-instruct-v1:0', 'inferenceProfileName': 'US Meta Llama 3.3 70B Instruct', 'description': 'Routes requests to Meta Llama 3.3 70B Instruct in us-east-1, us-east-2 and us-west-2.', 'inferenceProfileArn': 'arn:aws:bedrock:us-west-2:<account>:inference-profile/us.meta.llama3-3-70b-instruct-v1:0', 'models': [3 x meta.llama3-3-70b-instruct-v1:0 foundation-model ARNs], 'status': 'ACTIVE', 'type': 'SYSTEM_DEFINED', 'createdAt': '2024-12-17T19:17:00Z'}; got the us.anthropic.claude-3-5-sonnet-20240620-v1:0 profile ('US Anthropic Claude 3.5 Sonnet', createdAt '2024-08-26T00:00:00Z').
  $.inferenceProfileSummaries[3]: expected the us.deepseek.r1-v1:0 profile ('Routes requests to DeepSeek-R1 in us-east-1, us-east-2 and us-west-2.'); got a different profile.

affected_count=1; stub_path=""; owned_by=[].

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture bedrock-catalog-list-inference-profiles, step task#1 - GET /inference-profiles with no typeEquals filter.
4. Compare inferenceProfileSummaries against the recorded page position by position: the profile at each position (id, name, description, models[].modelArn set, status, type, createdAt/updatedAt) must match AWS's system-defined catalog and its order; today every one of the 104 compared positions diverges.

## Resolution

A cross-region inference profile is the capability turned ON for one model, so the instant
it came into being belongs to that pair: it is the later of the day Amazon Bedrock began
publishing cross-region profiles and the model's own published launch instant, unless AWS
turned the capability on for the model LATER than both — and that one instant is now stated
ONCE. The published-profile table used to carry a publication day and a revision day for
every row it held; thirteen of its fifteen rows merely restated the instant the rule already
reads off the model's published row, and the Llama 3.3 70B row restated its model's launch
day where AWS publishes a turn-on of its own, so that profile reported a day no AWS record
carries (`2024-12-06T00:00:00Z` against the recorded `2024-12-17T19:17:00Z`). The two
instants are now `Option`s a row fills only for the case the rule cannot give — the Llama 3.1
pair, whose line predates the capability, and the Llama 3.3 profile, whose turn-on the
recording pins — so the copy that drifted is gone and one published fact is written in one
place. `tests/all/published_profile_publication_instant.rs` pins the equality end to end,
against the launch the SAME catalogue reports through `GetFoundationModel`.

Residue, deliberately left: the replay key
`bedrock|ListInferenceProfiles|2xx->2xx|$.inferenceProfileSummaries[*]` still reports the
recorded page as unmatched position for position. A published profile's membership, name,
description, routed model ARNs and publication instant are all READ OFF its base model's
published row, and the recorded page carries roughly 104 profiles against this catalogue's
smaller set of text models — the published FOUNDATION-MODEL catalogue's membership and
per-model attributes, which the open issue
`20261228T072533Z-bedrock-listfoundationmodels-serves-a-stale-hand-maintained-foundation-model.md`
owns key by key. Nothing in this service's model states which profiles exist or what each was
published at, so those per-profile values follow the model rows rather than being written out
a second time here; the two recorded positions this report quotes are consistent with the
ascending creation order the listing already reports, so the order rule itself is not what
diverges.
