Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-domain-tag-key-length-and-deleted-domain
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-domain-tag-key-length-and-deleted-domain
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|CreateDomain|2xx->2xx|$.onboardingGeneration
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: 4aa668fe860738be6b023610b033a907188163ce

# connecthealth CreateDomain stamps every new domain onboardingGeneration LEGACY where the recorded endpoint answers A2A_STREAMING

> _Note: this issue was identified against the code base at commit `4aa668fe860738be6b023610b033a907188163ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
1 net-new wire cause in connecthealth CreateDomain.

Cause 1 of 1: the top-level, recorded-only response member onboardingGeneration — the discriminator a client branches on to decide which provisioning path a domain uses — is answered as "LEGACY" for every domain this service mints, where the recorded endpoint answers "A2A_STREAMING" for a newly created domain. Fixture connecthealth-domain-tag-key-length-and-deleted-domain, step setup#1.

AWS: recorded behavior only. No shape in this Smithy model declares an onboardingGeneration member — smithy_query(query="shape", shape="CreateDomainOutput", model_path=services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json) lists exactly domainId, arn, name, kmsKeyArn, encryptionContext, status, webAppUrl, webAppConfiguration, createdAt, and CreateDomain is modelled as POST /domain with success code 201 and errors [ServiceQuotaExceededException(402)]. So the member itself is not modelled and its VALUE set is not modelled either; what the recording shows is that a CreateDomain answered 201 carries a top-level onboardingGeneration of "A2A_STREAMING". No input member of CreateDomain selects a generation (input is name @required, kmsKeyArn, webAppSetupConfiguration, tags), so the value is the endpoint's own choice and not a function of the request.

Emulator: the same 201 response carries onboardingGeneration "LEGACY" ($.onboardingGeneration: value_mismatch, expected 'A2A_STREAMING', got 'LEGACY'). Every other asserted member of the response matches; only this discriminator differs. The value is a hard-coded constant: src/state.rs declares `pub enum OnboardingGeneration { Legacy }` with `pub const ONBOARDED: Self = Self::Legacy` and `as_wire()` mapping it to "LEGACY" (lines ~337-377), stamped on the Domain record at create time and read back by Domain::recorded_identity_members (lines ~557-569), which CreateDomain renders through ONBOARDING_GENERATION_MEMBER in src/ops/create_domain.rs (lines ~155-255). The module comment at src/state.rs line 346 asserts "RECORDED: a domain this service creates reports LEGACY" — this fixture is the recording that contradicts it.

Why: onboardingGeneration is precisely the value a client reads to pick a provisioning path. A client told LEGACY takes the legacy path for a domain the real service onboards through A2A_STREAMING, so it configures the wrong integration for every domain it creates against the emulator, and any assertion or feature gate keyed on the streaming generation is dead code under test while the behavior it guards is exactly what a user hits in production.

Fix: the generation constant and its projection — crate::state::OnboardingGeneration (the enum's variant set, ONBOARDED, and as_wire) in services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs, read back through Domain::recorded_identity_members and rendered by src/ops/create_domain.rs::rendered (and by every read of a domain that projects the same pair, so the create answer and later reads cannot drift). Because the value is the ENDPOINT's and not a function of the request, the fix is to change which generation this service onboards new domains through, not to key it to one create's name, region or shape. Guard against over-fitting: re-replay the full wire corpus in the same build — if any other recorded CreateDomain/GetDomain step reports LEGACY, the generation is not a single constant after all and the distinguishing condition must come from what those recordings differ in, not from the fixture id.

Traces: connecthealth-domain-tag-key-length-and-deleted-domain#setup#1.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 18 fixtures replayed, 168 steps, 163 passed, 5 mismatched, 0 errored, 0 blocked, score 97.0%, bootstrap_signal false, emulator_up true. 4 divergence clusters, all on connecthealth; none carries a stub_path and none is owned_by an open issue. This is the cluster not covered by the medical-coding authorization bundle filed alongside it.

Cluster — service connecthealth, operation CreateDomain, verdict mismatch, divergence_key service=connecthealth|CreateDomain|status=201->201|keys=$.onboardingGeneration; fixture connecthealth-domain-tag-key-length-and-deleted-domain, step setup#1, affected_count 1:
  expected_status 201, actual_status 201
  $.onboardingGeneration: value_mismatch (expected 'A2A_STREAMING', got 'LEGACY')

Requirement vs per-run values: the requirement is the VALUE of the top-level onboardingGeneration member on a 201 CreateDomain response — "A2A_STREAMING". The domain id, ARN, name, account id and createdAt in that same response are per-run values and are NOT part of this finding; the status (201) and every other asserted member already match.

Model citations (smithy_query, model_path services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json):
  - operation CreateDomain -> http {method POST, uri /domain, code 201}, idempotent true; input {name -> DomainName @required @length(1,64), kmsKeyArn -> KmsKeyArn pattern ^arn:aws:kms:[a-z0-9-]+:[0-9]{12}:key/[a-f0-9-]+$, webAppSetupConfiguration -> CreateWebAppConfiguration, tags -> TagMap}; errors [{shape ServiceQuotaExceededException, errorKind client, httpError 402}].
  - shape CreateDomainOutput -> members domainId, arn, name, kmsKeyArn, encryptionContext, status (DomainStatus enum ACTIVE|DELETING|DELETED), webAppUrl, webAppConfiguration, createdAt. There is NO onboardingGeneration member and no enum in this model listing A2A_STREAMING or LEGACY, so both the member and its value set are recorded behavior only.

Code in this checkout:
  - services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs lines ~337-377: `pub enum OnboardingGeneration { Legacy }`, `pub const ONBOARDED: Self = Self::Legacy`, `as_wire()` -> "LEGACY"; the doc comment at line 346 reads "RECORDED: a domain this service creates reports LEGACY".
  - services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs lines ~557-569: Domain::recorded_identity_members emits RecordedMember::Text(onboarding_generation_member, self.onboarding_generation.as_wire().to_string()).
  - services/service-com-amazonaws-connecthealth-connecthealth/src/ops/create_domain.rs lines 155-167 and 234-255: ONBOARDING_GENERATION_MEMBER and `rendered`, which attach that pair beside the modelled payload.

Bootstrap gate: get_bootstrap_status() reports service-com-amazonaws-connecthealth-connecthealth under "bootstrapped" with an EMPTY "pending" list, so this fidelity finding is filed rather than deferred.

## Steps to Reproduce
Boot the emulator from this checkout and point a connecthealth (health-agent) client at its data listener.

1. Call CreateDomain with a unique name (POST /domain, body {"name": "<unique>"}).
   Expect: HTTP 201 whose body carries the top-level member onboardingGeneration = "A2A_STREAMING".
   Observe: HTTP 201 with onboardingGeneration = "LEGACY".

2. Replay wire fixture connecthealth-domain-tag-key-length-and-deleted-domain, step setup#1 — it must pass.

3. Consistency control (must hold after the fix): GetDomain on the id that create returned reports the SAME onboardingGeneration as the create answer — the pair is one projection off the stored record, so the two can never disagree.

4. Regression guard: re-replay the entire corpus (all 168 steps of simparity-wire-aws-v1) in the same build. Every CreateDomain, GetDomain and ListDomains step that is green today must stay green; if another recorded step asserts LEGACY, do not special-case this fixture — derive the generation from whatever the two recordings actually differ in.
