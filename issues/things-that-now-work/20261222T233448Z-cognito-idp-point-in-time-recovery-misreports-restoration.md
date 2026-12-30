Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-point-in-time-recovery-cancel-then-restore cognito-idp-point-in-time-recovery-refusals point-in-time-recovery-lite-tier-refusals
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|ListPointInTimeRecoveries|2xx->2xx|$.Restorations[*].TriggerTimestamp
Issue-Key: cognito-idp|AdminCreateUser|4xx->2xx|$.__type
Issue-Key: cognito-idp|AdminCreateUser|4xx->2xx|$.message
Issue-Key: cognito-idp|AdminCreateUser|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|AdminCreateUser|4xx->2xx|status
Issue-Key: cognito-idp|StartPointInTimeRecovery|4xx->4xx|$.message
Issue-Key: cognito-idp|AdminCreateUser|2xx->4xx|$.User
Issue-Key: cognito-idp|AdminCreateUser|2xx->4xx|status
Issue-Key: cognito-idp|ListPointInTimeRecoveries|2xx->2xx|$.Restorations[*].RestoreId
Issue-Key: cognito-idp|ListPointInTimeRecoveries|2xx->2xx|$.Restorations[*].RestoreStatus
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|4xx->4xx|$.__type
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|4xx->4xx|$.message
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|DescribePointInTimeRecovery|4xx->4xx|$.message
Issue-Key: cognito-idp|CancelPointInTimeRecovery|4xx->4xx|$.message
Issue-Key: cognito-idp|StartPointInTimeRecovery|4xx->4xx|$.__type
Issue-Key: cognito-idp|StartPointInTimeRecovery|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 4ae537d753d9ebb53d2999a83c50a18d6cdcadd4

# cognito-idp: point-in-time recovery misreports restoration state, tier refusals and write pausing

> _Note: this issue was identified against the code base at commit `4ae537d753d9ebb53d2999a83c50a18d6cdcadd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPointInTimeRecoveries

## Description
10 causes. The emulator now answers InitiatePointInTimeRecovery (the hang described by open issue 20261221T184621Z-cognito-idp-the-point-in-time-recovery-preview.md no longer reproduces in this replay), so the rest of the recovery lifecycle is reachable for the first time and diverges throughout: the Restoration structure is served incomplete, the list is ordered and statused wrongly, the pricing-tier gate is reported with the wrong error class and the wrong feature name, the not-found messages name the wrong noun, and the write-pause that a recovery imposes on a user pool is applied inverted. Each cause below must be closed before this issue is submitted. Open issue 20261218T145730Z-cognito-idp-multi-step-flows-stall-webauthn-registration.md also mentions point-in-time recovery, but the replay reports owned_by empty for every cluster below, so none of these causes is carried by an open issue's replay key.

Cause 1 of 10: ListPointInTimeRecoveries omits Restoration.TriggerTimestamp.
AWS: Smithy (com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService): ListPointInTimeRecoveries returns Restorations -> RestorationListType of RestorationType, whose member TriggerTimestamp (DateType timestamp) is documented as "The end of the period of changes that the recovery reverts. This time is shortly after the time that you initiated the recovery. The recovery reverts changes to user data that occurred between RestoreTimestamp and TriggerTimestamp." AWS populates it on every recovery that has been initiated, because the recovery window is defined by it.
Emulator: answers 200 but $.Restorations[0].TriggerTimestamp is absent from the body (detail: "$.Restorations[0].TriggerTimestamp: missing").
Why: a client cannot determine the window of changes a recovery reverts, and SDK models that treat the member as always-present on a listed recovery read it as null; any UI or audit record that renders "reverts changes between X and Y" has no Y.
Fix: the ListPointInTimeRecoveries serializer and the recovery record in cognito-idp state — TriggerTimestamp must be stamped when the recovery is initiated and emitted for every listed Restoration (the value itself is per-run and is not a requirement).
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#6.

Cause 2 of 10: a recovery in progress does not pause writes — AdminCreateUser succeeds while a preview is outstanding.
AWS: recorded behavior only for the error shape (the model has no ValidationException for this service; the recording shows the service emitting one). RestoreStatusType's documentation states for PREVIEW_GENERATING and PREVIEW_GENERATED that "Write operations in the user pool are paused", and likewise for RESTORING. The recorded response for a write attempted in that state is HTTP 400 with $.__type "ValidationException" and $.message "Cannot modify user pool resources while point-in-time recovery is in progress." — that message is entirely fixed text, with no value taken from the request.
Emulator: answers 200 and creates the user; detail: "status: expected 400, got 200 / $.__type: missing (expected 'ValidationException') / $.message: missing (expected 'Cannot modify user pool resources while point-in-time recovery is in progress.')".
Why: the recovery's guarantee is broken — a client can mutate user data after the preview was computed, so the preview no longer describes what the restore will do, and a caller that relies on the refusal to serialize its own work proceeds concurrently with the recovery.
Fix: a shared write-guard in the cognito-idp user-pool state, consulted by the admin/user write handlers (AdminCreateUser and the other pool-mutating operations) whenever the pool has a recovery in PREVIEW_GENERATING, PREVIEW_GENERATED or RESTORING.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#7.

Cause 3 of 10: StartPointInTimeRecovery's wrong-status refusal uses the wrong message wording.
AWS: recorded behavior only for the wording; the model constrains the state (RestoreStatusType, with StartPointInTimeRecovery documented as applying a recovery that is PREVIEW_GENERATED). The recorded refusal is HTTP 400 with message "Restore order must be in PREVIEW_GENERATED status to start recovery. Current: PREVIEW_CANCELLED" — fixed text "Restore order must be in PREVIEW_GENERATED status to start recovery. Current: " followed by the recovery's actual RestoreStatus taken from emulator state.
Emulator: returns 400 with message "A recovery is applied only in the PREVIEW_GENERATED status; this recovery is in the PREVIEW_CANCELLED status." — a different sentence for the same error class.
Why: clients and operators that match on or display AWS's refusal text see text AWS never emits; the status token is buried in different prose, so log scrapers and tests keyed to AWS's wording fail.
Fix: the StartPointInTimeRecovery handler's state-precondition refusal message in the cognito-idp crate.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#10.

Cause 4 of 10: writes stay blocked after the recovery is cancelled — AdminCreateUser is refused once the preview is in PREVIEW_CANCELLED.
AWS: Smithy RestoreStatusType documents PREVIEW_CANCELLED as "You canceled the recovery. Amazon Cognito resumed write operations and didn't change your user pool data." So after CancelPointInTimeRecovery the pool accepts writes again and AdminCreateUser answers 200 with $.User { Username echoing the request, UserStatus FORCE_CHANGE_PASSWORD, Enabled true, Attributes including sub, UserCreateDate, UserLastModifiedDate }.
Emulator: answers 400 with no $.User (detail: "status: expected 200, got 400 / $.User: missing"). Together with cause 2 the gate is inverted: writes pass while the preview is live and are refused once it is cancelled.
Why: a pool is permanently unusable for user administration after any cancelled recovery — the caller gets a refusal for a pool AWS considers fully writable again, and no documented state explains it.
Fix: the cancel path in the cognito-idp recovery state must clear the pool's write-pause when the recovery moves to PREVIEW_CANCELLED (and to PREVIEW_GENERATION_FAILED / PREVIEW_EXPIRED / RESTORE_COMPLETED), and the write-guard from cause 2 must key on the live statuses only.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#11.

Cause 5 of 10: ListPointInTimeRecoveries returns the recoveries in the wrong order and with a stale status for the applied one.
AWS: Smithy ListPointInTimeRecoveries -> Restorations (RestorationListType). The recording shows the recovery that was applied listed first with RestoreStatus RESTORE_COMPLETED and the earlier cancelled one second with PREVIEW_CANCELLED; each carries its own RestoreId and a TriggerTimestamp.
Emulator: returns the two entries transposed and with the statuses that belong to the other position — $.Restorations[0] carries the cancelled recovery's RestoreId with RestoreStatus PREVIEW_CANCELLED where RESTORE_COMPLETED was recorded, and $.Restorations[1] the inverse — and TriggerTimestamp is missing from both (same omission as cause 1).
Why: a client reading Restorations[0] to find the most recent recovery gets the wrong one and the wrong lifecycle state, so it will describe, start or cancel the wrong RestoreId.
Fix: the ordering applied when ListPointInTimeRecoveries projects the recovery collection out of cognito-idp state, plus propagation of the terminal RESTORE_COMPLETED status onto the applied recovery. (The specific RestoreId UUIDs in the recording are per-run values, not requirements; the requirement is the ordering and the status each entry carries.)
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#17.

Cause 6 of 10: a restore point older than the feature plan's window is refused with the wrong error class and message.
AWS: Smithy InitiatePointInTimeRecovery models FeatureUnavailableInTierException (thrown "when a feature that you attempted to use or configure isn't included in your user pool's current feature plan"); the recorded refusal is HTTP 400 with $.__type "FeatureUnavailableInTierException", header x-amzn-errortype of the same name, and message "Point-in-time recovery to a restore point older than 24 hours requires the PLUS pricing tier." — fixed text naming the window and the tier the request would need.
Emulator: returns 400 with $.__type "InvalidParameterException", x-amzn-errortype "InvalidParameterException:" and message "The recovery point must be at least 15 minutes in the past and within the recovery period of your user pool feature plan: up to 1 day in the past with the Essentials feature plan, or up to 14 days in the past with the Plus feature plan."
Why: the condition is a plan limitation, not a malformed parameter — a client that catches FeatureUnavailableInTierException to prompt for a tier upgrade never sees it, while a caller retrying on InvalidParameterException treats a billing-tier wall as a bad request and retries forever.
Fix: the restore-point window check in the InitiatePointInTimeRecovery handler must raise the tier error shape with AWS's wording rather than the generic parameter error.
Traces: cognito-idp-point-in-time-recovery-refusals#task#3.

Cause 7 of 10: DescribePointInTimeRecovery's not-found message names the wrong noun.
AWS: Smithy DescribePointInTimeRecovery models ResourceNotFoundException for an absent RestoreId (RestoreIdType, @length 36..36, @pattern ^[0-9a-f]{8}\b-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-\b[0-9a-f]{12}$). The recorded refusal is HTTP 400 with message "Restore order <RestoreId> does not exist." — fixed text "Restore order " ... " does not exist." wrapping the RestoreId taken verbatim from the request.
Emulator: returns the same status and error code but the message "Restoration <RestoreId> does not exist." — the fixed noun is "Restoration" where AWS says "Restore order".
Why: the message is a requirement of the error class; a client or test asserting AWS's text does not match, and the emulator's own wording is inconsistent with the "Restore order" noun it must also use in cause 3.
Fix: the not-found message template in the DescribePointInTimeRecovery handler's recovery lookup.
Traces: cognito-idp-point-in-time-recovery-refusals#task#6.

Cause 8 of 10: CancelPointInTimeRecovery's not-found message names the wrong noun.
AWS: Smithy CancelPointInTimeRecovery models ResourceNotFoundException for an unknown RestoreId; the recorded refusal is HTTP 400 with message "Restore order <RestoreId> does not exist.", fixed text around the RestoreId from the request.
Emulator: returns "Restoration <RestoreId> does not exist." instead — same defect as cause 7 in a second handler, so the template is duplicated rather than shared.
Why: same as cause 7 — callers keyed to AWS's refusal text for a cancel of an unknown recovery do not match.
Fix: the not-found message template in the CancelPointInTimeRecovery handler; ideally one shared helper covers describe/start/cancel so the noun cannot drift per operation.
Traces: cognito-idp-point-in-time-recovery-refusals#task#7.

Cause 9 of 10: the LITE-tier refusal spells the feature name without hyphens.
AWS: Smithy FeatureUnavailableInTierException (client error) is the refusal for a feature absent from the pool's plan; the recorded message is "The following feature is not available for the LITE pricing tier configured: Point-In-Time Recovery" — fixed text "The following feature is not available for the <tier> pricing tier configured: " with the configured tier from pool state and the feature named exactly "Point-In-Time Recovery".
Emulator: returns the same status and error code but names the feature "Point In Time Recovery" (no hyphens).
Why: the feature token is the only machine-readable part of the message; an operator or test matching AWS's exact feature name on a tier refusal does not match.
Fix: the feature-name constant used by the pricing-tier gate for point-in-time recovery in the cognito-idp crate.
Traces: point-in-time-recovery-lite-tier-refusals#task#2.

Cause 10 of 10: StartPointInTimeRecovery checks the recovery id before the pricing tier, so a LITE pool gets ResourceNotFoundException instead of the tier refusal.
AWS: Smithy StartPointInTimeRecovery models both FeatureUnavailableInTierException and ResourceNotFoundException; on a pool whose feature plan excludes point-in-time recovery the recorded response is HTTP 400 with $.__type "FeatureUnavailableInTierException", header x-amzn-errortype of that name and message "The following feature is not available for the LITE pricing tier configured: Point-In-Time Recovery" — the tier gate is evaluated before any recovery is looked up, since a pool on that plan can hold no recoveries at all.
Emulator: returns 400 with $.__type "ResourceNotFoundException", x-amzn-errortype "ResourceNotFoundException:" and message "Restoration <RestoreId> does not exist." — it resolves the RestoreId first and reports the (inevitable) miss.
Why: the caller is told its recovery id is wrong when the real obstacle is the pool's feature plan, so it retries with other ids instead of upgrading the tier; a client branching on FeatureUnavailableInTierException never takes that branch.
Fix: ordering in the StartPointInTimeRecovery handler's validation — apply the pool's feature-plan gate before the recovery-id lookup, for this operation and the other recovery operations that model both errors.
Traces: point-in-time-recovery-lite-tier-refusals#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up: true — /__admin/health answered 200 and the :41865 data listener accepts). 3982 steps total, 3856 passed, 116 mismatched, 9 blocked, 1 errored, 48 divergence clusters, score 96.8%. All ten clusters below report stub_path "" (no unimplemented stub) and owned_by [] (no open issue carries their replay key).

1) cognito-idp-point-in-time-recovery-cancel-then-restore#task#6 — ListPointInTimeRecoveries, 200 -> 200
   detail: $.Restorations[0].TriggerTimestamp: missing (expected <shaped-not-asserted>, got None)
   Expected: every listed Restoration carries TriggerTimestamp. Actual: member absent.

2) cognito-idp-point-in-time-recovery-cancel-then-restore#task#7 — AdminCreateUser, expected 400 -> got 200
   detail: status: expected 400, got 200; $.__type missing (expected 'ValidationException'); $.message missing (expected 'Cannot modify user pool resources while point-in-time recovery is in progress.')
   Expected: 400, __type ValidationException, message exactly 'Cannot modify user pool resources while point-in-time recovery is in progress.' (all fixed text). Actual: 200 with a created user.

3) cognito-idp-point-in-time-recovery-cancel-then-restore#task#10 — StartPointInTimeRecovery, 400 -> 400
   Expected $.message: 'Restore order must be in PREVIEW_GENERATED status to start recovery. Current: PREVIEW_CANCELLED' (fixed text + the recovery's current RestoreStatus).
   Actual  $.message: 'A recovery is applied only in the PREVIEW_GENERATED status; this recovery is in the PREVIEW_CANCELLED status.'

4) cognito-idp-point-in-time-recovery-cancel-then-restore#task#11 — AdminCreateUser, expected 200 -> got 400
   detail: status: expected 200, got 400; $.User missing (expected Attributes[sub], Enabled true, UserCreateDate, UserLastModifiedDate, UserStatus FORCE_CHANGE_PASSWORD, Username echoing the request).
   Expected: writes accepted once the recovery is PREVIEW_CANCELLED. Actual: refused.

5) cognito-idp-point-in-time-recovery-cancel-then-restore#task#17 — ListPointInTimeRecoveries, 200 -> 200
   detail: $.Restorations[0].RestoreStatus expected RESTORE_COMPLETED, got PREVIEW_CANCELLED; $.Restorations[1].RestoreStatus expected PREVIEW_CANCELLED, got RESTORE_COMPLETED; the two RestoreIds are likewise transposed; TriggerTimestamp missing from both entries.
   Expected: applied recovery first with its terminal status. Actual: order and statuses swapped. (The UUID values are per-run and not requirements.)

6) cognito-idp-point-in-time-recovery-refusals#task#3 — InitiatePointInTimeRecovery, 400 -> 400
   Expected $.__type 'FeatureUnavailableInTierException' / x-amzn-errortype of that name / $.message 'Point-in-time recovery to a restore point older than 24 hours requires the PLUS pricing tier.'
   Actual  $.__type 'InvalidParameterException' / x-amzn-errortype 'InvalidParameterException:' / $.message 'The recovery point must be at least 15 minutes in the past and within the recovery period of your user pool feature plan: up to 1 day in the past with the Essentials feature plan, or up to 14 days in the past with the Plus feature plan.'

7) cognito-idp-point-in-time-recovery-refusals#task#6 — DescribePointInTimeRecovery, 400 -> 400
   Expected $.message: 'Restore order <RestoreId> does not exist.'  Actual: 'Restoration <RestoreId> does not exist.' (recorded id 00000000-0000-4000-8000-e0c8876066c7 is the request's value filling the template).

8) cognito-idp-point-in-time-recovery-refusals#task#7 — CancelPointInTimeRecovery, 400 -> 400
   Expected $.message: 'Restore order <RestoreId> does not exist.'  Actual: 'Restoration <RestoreId> does not exist.'

9) point-in-time-recovery-lite-tier-refusals#task#2 — InitiatePointInTimeRecovery, 400 -> 400
   Expected $.message: 'The following feature is not available for the LITE pricing tier configured: Point-In-Time Recovery'
   Actual  $.message: 'The following feature is not available for the LITE pricing tier configured: Point In Time Recovery'

10) point-in-time-recovery-lite-tier-refusals#task#3 — StartPointInTimeRecovery, 400 -> 400
   Expected $.__type 'FeatureUnavailableInTierException' / $.message 'The following feature is not available for the LITE pricing tier configured: Point-In-Time Recovery'
   Actual  $.__type 'ResourceNotFoundException' / x-amzn-errortype 'ResourceNotFoundException:' / $.message 'Restoration <RestoreId> does not exist.'

Model citations: Smithy com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService — RestorationType.{RestoreId,RestoreStatus,RestoreTimestamp,TriggerTimestamp,RestorePreview}; RestoreStatusType values PREVIEW_GENERATING, PREVIEW_GENERATED, PREVIEW_CANCELLED, PREVIEW_GENERATION_FAILED, PREVIEW_EXPIRED, RESTORING, RESTORE_COMPLETED, TEMPORARY_INTERNAL_ERROR_SEE_SUPPORT_CASE, AWS_ABORTED (PREVIEW_GENERATING/PREVIEW_GENERATED/RESTORING documented as pausing writes, PREVIEW_CANCELLED as resuming them); FeatureUnavailableInTierException, ResourceNotFoundException, InvalidParameterException; InitiatePointInTimeRecovery / StartPointInTimeRecovery / CancelPointInTimeRecovery / DescribePointInTimeRecovery / ListPointInTimeRecoveries input+error sets; AdminCreateUser output UserType. The service model defines no ValidationException — cause 2's error shape is recorded behavior only.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() so the emulator is built and booted from this checkout.
2. Causes 1-5 (fixture cognito-idp-point-in-time-recovery-cancel-then-restore): create a user pool on a plan that includes point-in-time recovery, call InitiatePointInTimeRecovery with a RestoreTimestamp inside the plan's window, then (task#6) ListPointInTimeRecoveries and observe the listed Restoration has no TriggerTimestamp; (task#7) call AdminCreateUser while the preview is outstanding and observe 200 instead of 400 ValidationException 'Cannot modify user pool resources while point-in-time recovery is in progress.'; CancelPointInTimeRecovery, then (task#10) StartPointInTimeRecovery on the cancelled recovery and compare the refusal message to 'Restore order must be in PREVIEW_GENERATED status to start recovery. Current: PREVIEW_CANCELLED'; (task#11) call AdminCreateUser again and observe it is now refused with 400 although the cancel resumed writes; initiate and apply a second recovery, then (task#17) ListPointInTimeRecoveries and observe the two entries transposed, the applied one not reported RESTORE_COMPLETED, and TriggerTimestamp missing from both.
3. Causes 6-8 (fixture cognito-idp-point-in-time-recovery-refusals): call InitiatePointInTimeRecovery with a RestoreTimestamp older than the plan's window and observe InvalidParameterException instead of FeatureUnavailableInTierException with the PLUS-tier message (task#3); call DescribePointInTimeRecovery (task#6) and CancelPointInTimeRecovery (task#7) with a well-formed but unknown RestoreId and observe 'Restoration <id> does not exist.' instead of 'Restore order <id> does not exist.'
4. Causes 9-10 (fixture point-in-time-recovery-lite-tier-refusals): on a user pool configured with the LITE pricing tier, call InitiatePointInTimeRecovery (task#2) and observe the feature named 'Point In Time Recovery' instead of 'Point-In-Time Recovery'; call StartPointInTimeRecovery with any RestoreId (task#3) and observe ResourceNotFoundException 'Restoration <id> does not exist.' instead of FeatureUnavailableInTierException with the LITE-tier message.
5. Expected in every case: the status, __type and message quoted above, with only names/ids/timestamps taken from the request and emulator state.
