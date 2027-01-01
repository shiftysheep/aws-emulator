Issue-Source: trace-sweep-divergence
Issue-Trace: associate-profile-name-and-tag-key-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: associate-profile-name-and-tag-key-length-bounds route53profiles-associate-profile-name-all-digits route53profiles-associate-profile-priority-range route53profiles-associate-profile-tag-count-bound route53profiles-associate-profile-tag-value-length-bound route53profiles-associate-profile-resource-id-length-bound
Issue-Shape-Id: com.amazonaws.route53profiles#Route53Profiles
Issue-Key: route53profiles|AssociateProfile|4xx->4xx|$.Message
Issue-Key: route53profiles|AssociateProfile|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: route53profiles|AssociateProfile|4xx->2xx|$.Message
Issue-Key: route53profiles|AssociateProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: route53profiles|AssociateProfile|4xx->2xx|status
Issue-Key: route53profiles|ListProfileAssociations|2xx->2xx|$.ProfileAssociations[*]
Issue-Key: route53profiles|DeleteProfile|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.route53profiles#Route53Profiles
Issue-Trace-Services: com.amazonaws.route53profiles#Route53Profiles
Issue-Commit: deeb0857dcc345907db5cf43876809bec3dd7baa

# route53profiles AssociateProfile never resolves ResourceId, so a nonexistent VPC is associated and the not-found refusal names the Profile

> _Note: this issue was identified against the code base at commit `deeb0857dcc345907db5cf43876809bec3dd7baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateProfile

## Description
AssociateProfile validates `ProfileId` against the store but never resolves `ResourceId` (the VPC) at all. That single gap produces four recorded divergences: the refusal for a request naming neither an existing Profile nor an existing VPC blames the wrong id (and wraps it in a sub-error code AWS does not use for this case), and a well-formed VPC id that names no VPC is ACCEPTED, leaving a Profile association in the store that AWS never creates — which then propagates into the list read and into teardown.

Cause 1 of 4 — the not-found refusal names the ProfileId, with a [RSLVR-05007] prefix (fixture associate-profile-name-and-tag-key-length-bounds, step task#1; the same cluster covers route53profiles-associate-profile-name-all-digits#task#2, route53profiles-associate-profile-priority-range#task#2 and #task#3, route53profiles-associate-profile-tag-count-bound#task#2, route53profiles-associate-profile-tag-value-length-bound#task#2).
  AWS: recorded behavior only (the Smithy model types both members as `ResourceId`, len 1..64, and lists ResourceNotFoundException (HTTP 400) for AssociateProfile; it fixes no message text). For a request whose `ResourceId` names no VPC, the recording shows HTTP 400 with `$.Message` = `Can't find the resource with ID "vpc-00000000000000000".` — i.e. AWS blames the VPC the request supplied, even when the `ProfileId` is equally unresolvable, and the sentence carries NO bracketed sub-error code. Message rule: the fixed text is `Can't find the resource with ID "` … `".`; the only variable part is the id, taken verbatim from the request's `ResourceId` (the `vpc-…` value above is this run's value filling that slot, not part of the template).
  Emulator: HTTP 400 with `$.Message` = `[RSLVR-05007] Can't find the resource with ID "rp-0000000000000000".` — the wrong resource (the ProfileId) and a `[RSLVR-05007] ` prefix this case does not carry. The replay also reports `$headers.x-amzn-errortype` shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException').
  Why: a client that parses the message to learn WHICH input was unusable is told the Profile is missing when the VPC is, so a caller retrying with a corrected Profile id retries forever; anything matching on the bracketed code family also mismatches.
  Fix: AssociateProfile's handler — resolve/refuse `ResourceId` before the `ProfileId` lookup, and give the VPC-not-found case the unprefixed template rather than the shared `[RSLVR-05007]` one.
  Traces: associate-profile-name-and-tag-key-length-bounds#task#1 (+5 more in the cluster).

Cause 2 of 4 — a well-formed but nonexistent VPC id is accepted (fixture route53profiles-associate-profile-resource-id-length-bound, step task#2).
  AWS: recorded behavior only; `ResourceId` is @length 1..64, so a 60-odd-character `vpc-…` value satisfies the modelled constraint and the refusal must come from resolution, not validation. The recording is HTTP 400 with `$.Message` = `Can't find the resource with ID "vpc-…".` (same template as Cause 1, the id taken from the request).
  Emulator: HTTP 200 — the association is minted and persisted (`$.Message` missing, `$headers.x-amzn-errortype` missing).
  Why: a caller that typos or invents a VPC id gets a successful association against a VPC that does not exist, so the emulator's state holds a resource AWS would never hold and no error ever surfaces the bad input.
  Fix: AssociateProfile's handler — a `ResourceId` the account holds no VPC for must be refused with ResourceNotFoundException instead of reaching the mint/insert path (services/service-com-amazonaws-route53profiles-route53profiles/src/ops/associate_profile.rs:201-206 checks only `store.profiles`, then lines 319-349 mint and insert unconditionally).
  Traces: route53profiles-associate-profile-resource-id-length-bound#task#2.

Cause 3 of 4 — the phantom association is then reported by ListProfileAssociations (same fixture, step task#4). Operation: ListProfileAssociations.
  AWS: recorded behavior only — the associate having been refused, the list read returns no `ProfileAssociations` entry for that VPC.
  Emulator: HTTP 200 with an extra `$.ProfileAssociations[0]` describing the association created in Cause 2 (Status COMPLETE, the unresolvable `vpc-…` as `ResourceId`).
  Why: a client enumerating a Profile's VPC associations sees one that cannot exist, so reconciliation loops act on a VPC that is not there.
  Fix: none of its own — it is the read-back of Cause 2's state write; it closes when AssociateProfile refuses.
  Traces: route53profiles-associate-profile-resource-id-length-bound#task#4.

Cause 4 of 4 — teardown DeleteProfile is refused because of the phantom association (same fixture, step teardown#5). Operation: DeleteProfile.
  AWS: recorded behavior only — with no association against the Profile, DeleteProfile answers HTTP 200 and returns the deleted `Profile`.
  Emulator: HTTP 400 — the still-present association from Cause 2 trips the "Profile is associated with a resource" conflict (crate state helper `profile_still_associated`).
  Why: a fixture or client that cleans up after a REFUSED associate cannot delete its Profile, so the resource leaks and every subsequent run collides with it.
  Fix: none of its own — consequence of Cause 2; it closes when AssociateProfile refuses the unresolvable `ResourceId`.
  Traces: route53profiles-associate-profile-resource-id-length-bound#teardown#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (120 steps, 104 passed, 16 mismatched):

1. associate-profile-name-and-tag-key-length-bounds#task#1 (AssociateProfile), expected 400 / actual 400:
   $.Message: value_mismatch — expected 'Can\'t find the resource with ID "vpc-00000000000000000".', got '[RSLVR-05007] Can\'t find the resource with ID "rp-0000000000000000".'
   $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
   Cluster also covers: route53profiles-associate-profile-name-all-digits#task#2, route53profiles-associate-profile-priority-range#task#2, route53profiles-associate-profile-priority-range#task#3, route53profiles-associate-profile-tag-count-bound#task#2, route53profiles-associate-profile-tag-value-length-bound#task#2.

2. route53profiles-associate-profile-resource-id-length-bound#task#2 (AssociateProfile): status expected 400, got 200; $.Message missing (expected 'Can\'t find the resource with ID "vpc-0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d".'); $headers.x-amzn-errortype missing.

3. route53profiles-associate-profile-resource-id-length-bound#task#4 (ListProfileAssociations), 200/200: $.ProfileAssociations[0] extra — expected None, got {'Id': 'rpassoc-…', 'ProfileId': 'rp-…', 'ResourceId': 'vpc-0d0d…0d0d', 'Status': 'COMPLETE', 'Priority': 100, …}.

4. route53profiles-associate-profile-resource-id-length-bound#teardown#5 (DeleteProfile): status expected 200, got 400.

Model (services/service-com-amazonaws-route53profiles-route53profiles/smithy-model/com-amazonaws-route53profiles-route53profiles.json): AssociateProfile input ProfileId/ResourceId → ResourceId (@length 1..64, both @required); errors include ResourceNotFoundException (HTTP 400). Code: src/ops/associate_profile.rs:201-206 (ProfileId-only existence check via state::profile_not_found) and :319-349 (mint + insert); src/state.rs:1245-1264 (the shared '[RSLVR-05007] Can't find the resource with ID "<id>".' template); src/state.rs:1298-1305 (profile_still_associated, the conflict DeleteProfile answers).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture `associate-profile-name-and-tag-key-length-bounds`, step `task#1`: AssociateProfile with a ProfileId and a ResourceId that name nothing. Observe the 400 body names the ProfileId with a '[RSLVR-05007] ' prefix instead of naming the supplied `vpc-…` ResourceId with the unprefixed sentence.
3. Replay fixture `route53profiles-associate-profile-resource-id-length-bound`:
   - step `task#2`: AssociateProfile against an existing Profile with a 60+ character (still <= 64) `vpc-…` ResourceId that names no VPC → emulator answers 200 and stores the association; AWS answers 400 "Can't find the resource with ID \"vpc-…\".".
   - step `task#4`: ListProfileAssociations → the phantom association is listed.
   - step `teardown#5`: DeleteProfile → 400 (conflict on the phantom association) instead of 200.
