Issue-Source: trace-sweep-divergence
Issue-Trace: vpc-lattice-access-log-subscription-tag-count-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: vpc-lattice-access-log-subscription-tag-count-bound
Issue-Shape-Id: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$.message
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$headers.x-amzn-errortype
Issue-Related: 20261229T183501Z-vpc-lattice-access-log-subscription-and-target-group.md
Issue-Finder-Service: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Trace-Services: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Commit: 3290b6421dfde9a9525ef25ddd818c508e0c953e

# vpc-lattice CreateAccessLogSubscription tag-limit rejection returns the wrong status class and a malformed x-amzn-errortype

> _Note: this issue was identified against the code base at commit `3290b6421dfde9a9525ef25ddd818c508e0c953e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessLogSubscription

## Description
Two distinct net-new root causes in the vpc-lattice CreateAccessLogSubscription tag-validation path. Both are in vpc-lattice and each must be closed before submitting.

Cause 1 of 2: the per-resource 50-user-tag resultant quota is not enforced on CreateAccessLogSubscription, and the request instead falls through to resource resolution and is refused as a missing service network.
AWS: Smithy (services/service-com-amazonaws-vpclattice-mercurycontrolplane): CreateAccessLogSubscription declares ValidationException (errorKind client, httpError 400) alongside ResourceNotFoundException (httpError 404); its `tags` member targets TagMap with @length max 200, so the 200-entry map bound and the 50-user-tag resource quota are two separate rules. Recorded behavior: a CreateAccessLogSubscription carrying more than 50 user tags is refused with HTTP 400 and the message "The resultant tag set must not have more than 50 user tags." — that message is entirely fixed text and carries no values from the request or from state. The recording shows the tag set being rejected ahead of resolution of `resourceIdentifier`, i.e. the quota check runs before the target resource is looked up.
Emulator: performs no resultant-tag-count check at all. It resolves `resourceIdentifier` first and answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and the message "ServiceNetwork <serviceNetworkId> cannot be found." (fixed text "ServiceNetwork " … " cannot be found.", the id taken from the request) where AWS answers 400 with the tag-quota message.
Why: a client that keeps itself inside the tag quota by catching this 400 and trimming tags never sees it; it reads a 404 ResourceNotFoundException, mis-classifies an over-tagged request as a missing-parent problem, and either retries forever or tries to recreate a service network. Over-tagged resources are also accepted in cases where AWS would reject them, so a resource can end up past the 50-user-tag quota.
Fix: the tag-validation stage of the CreateAccessLogSubscription handler (and the shared tag-application path) must enforce the 50-user-tag resultant limit and return the 400 ValidationException-class body with that fixed message, ordered ahead of `resourceIdentifier` resolution.
Traces: vpc-lattice-access-log-subscription-tag-count-bound#task#2.

Cause 2 of 2: the x-amzn-errortype header the emulator emits on CreateAccessLogSubscription 400s does not have the shape AWS's errortype header has.
AWS: Smithy: ValidationException is bound to CreateAccessLogSubscription with httpError 400; the service is a restJson1 control plane, so the error code travels in the x-amzn-errortype response header. Recorded behavior only: on this 400 the fixture asserts the header's SHAPE (its recorded value is redacted as '<shaped-not-asserted>'), and the bare exception name the emulator emits does not match that shape. Hypothesis: AWS returns the qualified Coral form, `ValidationException:<validation-namespace-uri>`, rather than the bare name; the recording establishes only that the real header is shaped differently from a bare `ValidationException`.
Emulator: returns the correct 400 status and the correct error message for this step, but sets x-amzn-errortype to the bare string "ValidationException", which the replay reports as a shape mismatch against the recorded header.
Why: a client or SDK that parses x-amzn-errortype in its AWS-shaped form (splitting the qualified name, or matching the full header value) does not resolve the modeled error type the same way it does against AWS, so an error that is a modeled ValidationException on AWS can be surfaced as an unmodeled/unknown error against the emulator.
Fix: the restJson1 error serializer shared by the vpc-lattice operations — the x-amzn-errortype header it writes for a 400 ValidationException must carry the same qualified form AWS uses, not the bare shape name.
Traces: vpc-lattice-access-log-subscription-tag-count-bound#task#1.

Neither cause is covered by an existing open issue's replay key: the replay reports both clusters with an empty `owned_by`. The closest open issue, "vpc-lattice access-log-subscription and target-group responses drop modeled fields and skip conflict, tag and existence checks" (20261229T183501Z-vpc-lattice-access-log-subscription-and-target-group.md), describes the tag quota against a DIFFERENT observed emulator response (a 404 about the ACCESS_LOG_SUBSCRIPTION destination, resourceType 'ACCESS_LOG_SUBSCRIPTION'); the emulator now fails this step as a missing SERVICE_NETWORK instead, so its key no longer matches and that issue does not gate the current divergence. It does not mention the x-amzn-errortype shape on the 400 at all.

## Evidence
Cause 1 — vpc-lattice-access-log-subscription-tag-count-bound#task#2 (CreateAccessLogSubscription):
  status: expected 400, got 404
  $.message: value_mismatch — expected 'The resultant tag set must not have more than 50 user tags.', got 'ServiceNetwork sn-<id> cannot be found.'
  $headers.x-amzn-errortype: shape_mismatch — expected the shaped 400 validation errortype, got 'ResourceNotFoundException'

Cause 2 — vpc-lattice-access-log-subscription-tag-count-bound#task#1 (CreateAccessLogSubscription), expected 400 / got 400, body message matched:
  $headers.x-amzn-errortype: shape_mismatch — expected '<shaped-not-asserted>' (the recorded, differently shaped errortype value), got 'ValidationException'

## Steps to Reproduce
Cause 1: CreateServiceNetwork, then POST /accesslogsubscriptions (CreateAccessLogSubscription) for that service network with more than 50 user tags in `tags` — expect HTTP 400 with the body message 'The resultant tag set must not have more than 50 user tags.'; observe HTTP 404, x-amzn-errortype ResourceNotFoundException and 'ServiceNetwork <sn-id> cannot be found.'.

Cause 2: POST /accesslogsubscriptions (CreateAccessLogSubscription) with a tag map that trips the modeled request validation so the service answers 400, and inspect the x-amzn-errortype response header — the emulator writes the bare 'ValidationException' where AWS's header value has a different shape (qualified form).
