Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-catalog-list-inference-profiles
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-catalog-list-inference-profiles bedrock-export-reasoning-policy-arn-length-bound bedrock-export-reasoning-policy-arn-version-pattern
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListInferenceProfiles|2xx->2xx|$.inferenceProfileSummaries[*]
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 25e9b801885ed8116f4d59a9a3f9a5281a808b2d

# bedrock: 2 net-new causes — the published inference-profile catalog and the ExportAutomatedReasoningPolicyVersion ARN refusal both diverge

> _Note: this issue was identified against the code base at commit `25e9b801885ed8116f4d59a9a3f9a5281a808b2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInferenceProfiles

## Description
Two net-new wire divergences on the bedrock control plane, both of them response CONTENT the emulator authors itself rather than the content AWS serves. Both answer the modelled status (200 and 400 respectively); the defect is in the body.

=== Cause 1 of 2: ListInferenceProfiles publishes a different SYSTEM_DEFINED inference-profile catalog than AWS does (fixture bedrock-catalog-list-inference-profiles, step task#1) ===

AWS: Smithy: ListInferenceProfiles GET /inference-profiles -> 200 ListInferenceProfilesResponse.inferenceProfileSummaries (InferenceProfileSummaries), typeEquals filter InferenceProfileType one of APPLICATION | SYSTEM_DEFINED; the operation's own doc is "Returns a list of inference profiles that you can use", i.e. the cross-region inference profiles Amazon Bedrock PUBLISHES in the addressed region plus the account's APPLICATION ones. The identity of the published set is recorded behavior only (the model enumerates no profiles): the recording shows a catalog of ~104 SYSTEM_DEFINED summaries, each carrying inferenceProfileId / inferenceProfileName / description / inferenceProfileArn / models[].modelArn (one foundation-model ARN per routed region) / status ACTIVE / type SYSTEM_DEFINED, and including profiles such as us.meta.llama3-3-70b-instruct-v1:0 ("US Meta Llama 3.3 70B Instruct", routing to meta.llama3-3-70b-instruct-v1:0 in us-east-1, us-east-2 and us-west-2) and us.deepseek.r1-v1:0 ("Routes requests to DeepSeek-R1 in us-east-1, us-east-2 and us-west-2"). These are catalog constants, not per-run values: the profile ids, names, descriptions, routed model ARNs and the published createdAt/updatedAt belong to the published catalog, so only the account id and region inside an ARN are environment-dependent.

Emulator: the replay flags EVERY position of inferenceProfileSummaries — the diff lists $.inferenceProfileSummaries[0] through $.inferenceProfileSummaries[103] — so the published listing diverges wholesale rather than in one entry. At index 2 AWS records the US Meta Llama 3.3 70B Instruct profile (inferenceProfileId us.meta.llama3-3-70b-instruct-v1:0) while the emulator serves "US Anthropic Claude 3.5 Sonnet" (us.anthropic.claude-3-5-sonnet-20240620-v1:0); at index 3 AWS records us.deepseek.r1-v1:0 and the emulator serves something else; expected entries past the end of the emulator's list are reported missing with got None. The recorded profiles are not reachable anywhere in the emulator's listing.

Why: a client that picks a cross-region inference profile by id — the documented way to route InvokeModel/Converse traffic across regions — asks this listing which profiles exist and then invokes the id it found. Against the emulator the published profiles it expects (any Llama 3.3, DeepSeek-R1 and every other profile the recording holds but the emulator omits) simply do not exist, so profile discovery, any by-id lookup of them through GetInferenceProfile, and any throughput/routing flow keyed on them all fail or silently select a different model family than the one the client asked for. Pagination over the catalog is equally off, because the page contents differ at every index.

Fix: the seeded published catalog behind this listing — crate::state::system_defined_inference_profiles, which services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/list_inference_profiles.rs reports (and which get_inference_profile.rs reads back) — must carry the SYSTEM_DEFINED profiles AWS publishes in the addressed region, with the recorded id, name, description, routed model ARNs, status and type for each, in the published order the listing pages over. This is a state/seed-data defect, not a serializer one: the shape of each summary is accepted, its content is not. Related but distinct open issue: 20261224T140434Z-bedrock-the-published-foundation-model-catalog-offers-no.md covers the FOUNDATION-MODEL catalog's contents; this one is the inference-profile catalog and is not covered by it.

Traces: bedrock-catalog-list-inference-profiles#task#1 (ListInferenceProfiles, 200 vs 200, keys $.inferenceProfileSummaries[0..103]).

=== Cause 2 of 2: ExportAutomatedReasoningPolicyVersion refuses a malformed policyArn with the generic ARN sentence instead of AWS's region-qualified one (fixture bedrock-export-reasoning-policy-arn-length-bound, step task#2) ===

AWS: Smithy: ExportAutomatedReasoningPolicyVersion GET /automated-reasoning-policies/{policyArn}/export, policyArn @required @httpLabel targeting AutomatedReasoningPolicyArn with @length min 1 max 2048 and @pattern ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$; modelled errors include ValidationException (HTTP 400). For a policyArn this endpoint will not serve, the recorded refusal is 400 ValidationException with message exactly "The provided ARN is invalid for the service region" — the whole sentence is fixed text with NO variable part and NO trailing period; it does not echo the offending ARN. The recording shows AWS answering that same sentence both for an ARN that breaches the member's length bound and for one whose :<version> suffix breaches the pattern, so this is the sentence this operation gives for an unservable policyArn generally, not a per-input message.

Emulator: answers 400 with message "The provided ARN is invalid." — the generic ARN sentence (different text, and with a trailing period AWS's sentence does not have). The handler already knows the correct sentence (crate::state::ARN_INVALID_FOR_SERVICE_REGION, used at services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/export_automated_reasoning_policy_version.rs lines 164-176), but the earlier member-form refusal seam in crate::service claims these inputs first and emits the generic sentence, so the handler's wording is never reached. Hypothesis: the ordering of the two refusals, not the wording of either, is what diverges.

Why: the message is part of the refusal contract. A client (or an SDK error-matcher, or a test fixture) that distinguishes "this ARN is not for this region/endpoint" from a plain malformed ARN reads the message, because both arrive as 400 ValidationException with no distinguishing code; against the emulator every unservable policyArn collapses to the generic sentence, so a caller cannot tell a wrong-region ARN from a syntactically broken one and any assertion on AWS's wording fails.

Fix: ExportAutomatedReasoningPolicyVersion's policyArn validation path — the refusal seam in crate::service that answers a policyArn failing the member's length/pattern constraint must, for this operation, yield the operation's own sentence (crate::state::ARN_INVALID_FOR_SERVICE_REGION, "The provided ARN is invalid for the service region") rather than the generic "The provided ARN is invalid.", i.e. the handler's refusal must win over the generic member-form one. Note the two other bedrock refusal issues point the OPPOSITE way and do not cover this: 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md (ops that should answer "The provided ARN is invalid." but answer the "N validation errors detected" template) and 20261223T164617Z-bedrock-error-responses-diverge-in-constraint-order-message.md (constraint ORDER inside that template); 20261222T010553Z-bedrock-exportautomatedreasoningpolicyversion-answers-404-resourcenotfoundexception-for-a-cross.md is this same operation but the cross-account 403-vs-404 status, not this message.

Traces: bedrock-export-reasoning-policy-arn-length-bound#task#2 (representative), and the cluster's other members bedrock-export-reasoning-policy-arn-length-bound#task#5, bedrock-export-reasoning-policy-arn-length-bound#task#7 and bedrock-export-reasoning-policy-arn-version-pattern#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (137 fixtures, 768 steps, 702 passed, score 91.4%, emulator_up=true, bootstrap_signal=false). 40 divergence clusters, 38 already owned by open issues; these are the 2 net-new ones, both service=bedrock, both unowned (owned_by: [], stub_path: "").

Cause 1 — fixture bedrock-catalog-list-inference-profiles, step task#1, ListInferenceProfiles, verdict mismatch, expected_status 200, actual_status 200, divergence_key "service=bedrock|ListInferenceProfiles|status=200->200|keys=$.inferenceProfileSummaries[0],...,$.inferenceProfileSummaries[103]":
  $.inferenceProfileSummaries[2]: missing — expected {'inferenceProfileId': 'us.meta.llama3-3-70b-instruct-v1:0', 'inferenceProfileName': 'US Meta Llama 3.3 70B Instruct', 'description': 'Routes requests to Meta Llama 3.3 70B Instruct in us-east-1, us-east-2 and us-west-2.', 'models': [meta.llama3-3-70b-instruct-v1:0 in us-east-1/us-east-2/us-west-2], 'status': 'ACTIVE', 'type': 'SYSTEM_DEFINED'}, got {'inferenceProfileName': 'US Anthropic Claude 3.5 Sonnet', 'inferenceProfileId': 'us.anthropic.claude-3-5-sonnet-20240620-v1:0', ...}
  $.inferenceProfileSummaries[3]: missing — expected the us.deepseek.r1-v1:0 profile ('Routes requests to DeepSeek-R1 in us-east-1, us-east-2 and us-west-2.')
  every index 0..103 of inferenceProfileSummaries is flagged; expected entries beyond the emulator's list length come back with got None.

Cause 2 — fixture bedrock-export-reasoning-policy-arn-length-bound, step task#2, ExportAutomatedReasoningPolicyVersion, verdict mismatch, expected_status 400, actual_status 400, divergence_key "service=bedrock|ExportAutomatedReasoningPolicyVersion|status=400->400|keys=$.message", affected_count 4:
  $.message: value_mismatch — expected 'The provided ARN is invalid for the service region', got 'The provided ARN is invalid.'
  affected: bedrock-export-reasoning-policy-arn-length-bound#task#2, bedrock-export-reasoning-policy-arn-length-bound#task#5, bedrock-export-reasoning-policy-arn-length-bound#task#7, bedrock-export-reasoning-policy-arn-version-pattern#task#4 — i.e. the same wording divergence for an over-length policyArn and for one whose :<version> suffix breaches the member pattern.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus); both clusters reproduce deterministically.

Cause 1: replay fixture bedrock-catalog-list-inference-profiles step task#1 — GET /inference-profiles (ListInferenceProfiles) with no typeEquals filter against the bedrock control-plane endpoint. Compare inferenceProfileSummaries against the recording: the emulator's catalog diverges at every index, and the recorded profiles us.meta.llama3-3-70b-instruct-v1:0 and us.deepseek.r1-v1:0 are absent. Spot-check: look up either id via GetInferenceProfile and it is not found.

Cause 2: replay fixture bedrock-export-reasoning-policy-arn-length-bound steps task#2 / task#5 / task#7, or bedrock-export-reasoning-policy-arn-version-pattern step task#4 — GET /automated-reasoning-policies/{policyArn}/export with a policyArn that breaches AutomatedReasoningPolicyArn's length bound (or whose :<version> suffix breaches its pattern). The response is 400 ValidationException with message 'The provided ARN is invalid.' where AWS records 'The provided ARN is invalid for the service region'.
