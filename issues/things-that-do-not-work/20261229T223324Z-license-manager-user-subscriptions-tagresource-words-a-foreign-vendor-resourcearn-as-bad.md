Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-user-subscriptions-tag-resource-arn-forms
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-user-subscriptions-tag-resource-arn-forms
Issue-Shape-Id: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Key: license-manager-user-subscriptions|TagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Trace-Services: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Commit: d187cd762d4e36d5493388cdb91e1009fda10cd0

# TagResource words a foreign-vendor ResourceArn as bad ARN syntax instead of the expected-vendor refusal

> _Note: this issue was identified against the code base at commit `d187cd762d4e36d5493388cdb91e1009fda10cd0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: the tagging surface collapses two distinct ResourceArn refusals — "this is not an ARN at all" and "this is an ARN of another AWS service" — into the one bad-syntax sentence, so the ARN forms that name a vendor other than this service are refused with the wrong message.

AWS: TagResource takes ResourceArn as an @httpLabel-bound required member carrying this service's ARN @pattern (Smithy: TagResource.ResourceArn @pattern ^arn:([a-z0-9-\.]{1,63}):([a-z0-9-\.]{1,63}):([a-z0-9-\.]{1,63}):([a-z0-9-\.]{1,63}):([a-z0-9-\.]{1,510})/([a-z0-9-\.]{1,510})$; errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400). The model does not state how an ARN belonging to a different vendor is worded, so this is recorded behavior only: the recorded responses for the ARN forms in this fixture are HTTP 400 with the tagging surface's non-modelled BadRequestException code and the message "Invalid input resource arn: expected vendor license-manager-user-subscriptions". Of that message, "Invalid input resource arn: expected vendor " is fixed text and the trailing token is the service's own vendor (service-namespace) name — a constant for this service, not a value lifted from the request. The recording therefore shows AWS deciding the ARN's VENDOR segment before (or instead of) rejecting the value as unparseable, for ARN forms that are recognizably ARNs but are not this service's.

Emulator: every such request takes the boundary @pattern path. A ResourceArn that does not satisfy the member's @pattern is refused before any handler runs, and this service rewords that refusal to the single fixed sentence "Invalid input resource arn: bad syntax" (BadRequestException, 400) for ANY pattern violation of that member. ARN forms whose segments the pattern cannot accept — for example one whose region or account segment is empty, which the pattern's {1,63} minimum rejects — therefore come back as a syntax complaint even though the real service identifies them as ARNs of another vendor. Replay reports status 400 == 400 and only $.message diverging: expected 'Invalid input resource arn: expected vendor license-manager-user-subscriptions', got 'Invalid input resource arn: bad syntax', on three ARN forms of the same fixture (task#2, task#3, task#4).

Why: a tag-management client branches on this sentence to tell a caller WHY the ARN was rejected. "bad syntax" tells the caller to fix the spelling of the ARN, while AWS is telling it the ARN is well-formed but belongs to another service and it must call that service's tagging API instead. A client (or a human reading the error) that trusts the emulator's wording retries the same cross-service ARN against this API, or re-escapes a value that was never malformed, and never learns the real cause. The emulator also makes the two refusal classes indistinguishable: an unparseable string and a foreign-vendor ARN produce byte-identical bodies.

Fix: the ResourceArn refusal wording for this service's tagging surface — the pattern-violation rewording seam in the service entry, which currently maps every @pattern violation of that member to one sentence. It needs to classify the value first (recognizable ARN whose vendor segment is not this service's -> the expected-vendor sentence; not an ARN at all -> the bad-syntax sentence) rather than deriving the sentence from which validation layer caught it, and the vendor check must be reachable for ARN forms the member's @pattern rejects.

Traces: license-manager-user-subscriptions-tag-resource-arn-forms#task#2 (representative), plus task#3 and task#4 of the same fixture, all in the one divergence cluster service=license-manager-user-subscriptions|TagResource|status=400->400|keys=$.message. Code under the checkout: services/service-com-amazonaws-licensemanagerusersubscriptions-licensemanagerusersubscriptions/src/service.rs lines 233-261 (override_refusal, the pattern-violation rewording) and src/scaffolded.rs lines 233-244 (INVALID_INPUT_RESOURCE_ARN_MESSAGE / INVALID_INPUT_RESOURCE_ARN_SYNTAX_MESSAGE), with the handler's own resolution at src/ops/tag_resource.rs lines 143-145. No open issue covers this service's tagging messages; the nearest filed work (e.g. the glue TagResource invalid-ARN message cause in 20261104T201414Z-glue-3-net-new-root-causes-createpartitionindex-key.md) is a different service and does not cover it.

## Evidence
Fixture license-manager-user-subscriptions-tag-resource-arn-forms, step task#2 (cluster also covers task#3, task#4).
Expected (recorded AWS): HTTP 400, BadRequestException, $.message = "Invalid input resource arn: expected vendor license-manager-user-subscriptions".
Actual (emulator): HTTP 400, BadRequestException, $.message = "Invalid input resource arn: bad syntax".
Replay detail: "$.message: value_mismatch (expected 'Invalid input resource arn: expected vendor license-manager-user-subscriptions', got 'Invalid input resource arn: bad syntax')"; verdict mismatch, affected_count 3, status matched (400 both sides), only the message member diverged.
Fixed vs variable text: "Invalid input resource arn: expected vendor " is the fixed sentence and the trailing vendor token is this service's own namespace constant; the emulator substitutes an unrelated fixed sentence for it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or replay fixture license-manager-user-subscriptions-tag-resource-arn-forms alone.
2. Observe steps task#2, task#3 and task#4: each issues TagResource (PUT /tags/{ResourceArn}) with a ResourceArn whose vendor segment is not license-manager-user-subscriptions.
3. Compare the response body's message against the recorded one: the recording carries "Invalid input resource arn: expected vendor license-manager-user-subscriptions"; the emulator answers "Invalid input resource arn: bad syntax" with the same 400 status and BadRequestException code.
