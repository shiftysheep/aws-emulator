Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-version-draft-composition
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-version-draft-composition resiliencehub-app-version-publish
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: c2ff5608f385fa9e5fb865cc9a0e1fdf66afdbd4

# resiliencehub ResolveAppVersionResources resolutionId uses an unhyphenated 32-hex handle instead of the recorded identifier form

> _Note: this issue was identified against the code base at commit `c2ff5608f385fa9e5fb865cc9a0e1fdf66afdbd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
Cause 1 of 1: the server-generated `resolutionId` that `ResolveAppVersionResources` answers is minted in a lexical form the recorded AWS response does not use, so the replay's shape assertion on `$.resolutionId` rejects it (fixture resiliencehub-app-version-draft-composition, step task#12; same cluster also hit from resiliencehub-app-version-publish, step task#6).

AWS: recorded behavior only for the FORM. Smithy (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/...): ResolveAppVersionResources is restJson1 POST /resolve-app-version-resources, HTTP 200, and its output member `resolutionId` targets `String255` (@length 1..255, "The identifier for a specific resolution") with NO @pattern — so the model constrains only the length and the recording is the only statement of the form. The recorded 200 body carries a `resolutionId` whose lexical class the replay asserts on (the harness reports the expected value as '<shaped-not-asserted>', i.e. it checks the value's SHAPE, not one run's literal id), and the emulator's value is not of that class. Hypothesis: AWS hands out the canonical hyphenated 8-4-4-4-12 UUID form here, the same form this service's other generated ids use; the exact recorded form should be read off the fixture rather than taken from this sentence. The status (200) and every other member of the response matched; only this member's form diverged.

Emulator: answers 200 with a `resolutionId` of 32 lowercase hexadecimal characters and NO separators — e.g. a 32-char token in place of a hyphenated one. The crate makes this choice deliberately and documents it as its own: the resolution handle is minted by its own minter, which spells a v4 UUID in the unhyphenated form, while ARN id segments for apps, policies and assessments are minted in the hyphenated 8-4-4-4-12 form. The doc comment even says the width is "this crate's own choice ... not a form read off a recording", which is exactly the divergence the corpus caught.

Why: a client that round-trips or stores the handle in a field shaped for the AWS form (a UUID column, a UUID parse, a regex over logs, a fixture asserted against a recorded shape) fails against the emulator while succeeding against AWS. The handle is opaque, but its LENGTH and character class are observable, and this emulator returns a value of a different class from the one AWS recorded, so any shape-sensitive consumer diverges. It also makes resolution handles visibly unlike every other id this same service mints, which misleads anyone using the emulator to learn the service's surface.

Fix: the resolution-handle minter in this service's state (`crate::state`'s `mint_resolution_id`, the only caller being `ResourceResolution::started_at`), not the operation handler — the handler simply reports the handle the state minted, and `DescribeAppVersionResourcesResolutionStatus` and the resolution-scoped listings read back the same value, so correcting the minter fixes every reader at once.

Traces: resiliencehub-app-version-draft-composition#task#12 (representative), resiliencehub-app-version-publish#task#6 — same cluster, same key `$.resolutionId`. Source under test: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs lines 1546-1579 (`mint_resolution_id`) and lines 133-140 (`RESOLUTION_ID_CHARACTERS`), with the hyphenated minter for comparison at lines 1524-1544; the handler that reports it is services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/resolve_app_version_resources.rs lines 193-201.

## Evidence
Replay divergence (verdict=mismatch, service=resiliencehub, operation=ResolveAppVersionResources, expected_status=200, actual_status=200):
  detail: "$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got 'fc5fccd7bf7c45629def656b49db8dd7')"
  divergence_key: service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId
  affected (2): resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6

Expected: a 200 ResolveAppVersionResourcesResponse whose required `resolutionId` is of the identifier form the recording carries for this member (a shape assertion, not a literal — the recorded id itself is one run's server-generated value and is never a requirement).
Actual: a 200 whose `resolutionId` is a 32-character unhyphenated lowercase-hex token ('fc5fccd7bf7c45629def656b49db8dd7' in this run), a different lexical class from the asserted one. Status, `appArn`, `appVersion` and `status` all matched.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture resiliencehub-app-version-draft-composition: create an application, compose its draft app version, then at step task#12 call ResolveAppVersionResources with that application's `appArn` and `appVersion` "draft".
3. Read `$.resolutionId` from the 200 response: it comes back as 32 unhyphenated hexadecimal characters, which fails the shape the recorded response asserts for that member.
4. The same mismatch reproduces in fixture resiliencehub-app-version-publish at step task#6 (resolve against the published version), confirming it is the minter and not one fixture's path.
