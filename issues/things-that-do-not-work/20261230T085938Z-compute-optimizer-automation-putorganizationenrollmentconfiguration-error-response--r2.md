Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 13354dd14a1505290c4427f17ea56195ed78ba50

# The client-token-in-use body census claims "every operation of this service whose input carries a clientToken" but holds ten of the twelve, omitting both organization-enrollment-configuration operations

_Filed: 2026-12-30T08:59:38Z_
_Operation: PutOrganizationEnrollmentConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `13354dd14a1505290c4427f17ea56195ed78ba50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/shared_error_wording.rs` is the one suite that asserts the BODY of the shared `IdempotencyTokenInUseException` refusal across operations — its own header says the token case "spans every operation that can produce it rather than the four that happen to have a lifecycle suite". Its doc then states the table is complete and names it: "The ten rows are exactly those operations". The model binds TWELVE operations whose input carries a `clientToken`: the ten named plus `PutOrganizationEnrollmentConfiguration` and `DeleteOrganizationEnrollmentConfiguration` (see OPERATIONS.md:51 and OPERATIONS.md:168). Both of those handlers really do raise the refusal — each carries its own `TokenOutcome::TokenInUse` arm — so they are operations the stated rule covers and the table under the claim omits. The crate's own single home for that body makes the same completeness claim about itself: `IDEMPOTENCY_TOKEN_IN_USE_MESSAGE`'s doc says "every operation of this service that accepts a `clientToken` words that refusal from here, so the body a caller parses is the same whichever operation first claimed the token and whichever one re-presents it". With two of the twelve outside the census, the body those two answer is asserted by no case: the sibling suite that does drive the put/delete pair (`tests/all/organization_enrollment_configurations.rs:928-942`) asserts only the HTTP status and the error code, which is exactly the half `shared_error_wording.rs` says it is NOT about ("The sibling suites assert the status and the error CODE of both refusals; these cases are about the body a caller parses"). This is the same census-omission shape this crate has been corrected for before — the enrollment-gate census, the paginated-operation census, the optimistic-concurrency census and the enum-parameter-type census — and the two organization-enrollment-configuration operations are again the ones left out.

## Evidence

The claim, services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/shared_error_wording.rs:136-144:

  "/// A `clientToken` another operation already claimed is refused with HTTP 409,
   /// `IdempotencyTokenInUseException` and ONE message — on every operation of this
   /// service whose input carries a `clientToken`.
   ///
   /// The ten rows are exactly those operations
   /// (`smithy_query(query=\"digest\")`: `AssociateAccounts`,
   /// `CreateAutomationRule`, `DeleteAutomationRule`, `DisassociateAccounts`,
   /// `RollbackAutomationEvent`, `StartAutomationEvent`, `TagResource`,
   /// `UntagResource`, `UpdateAutomationRule`, `UpdateEnrollmentConfiguration`),"

and the table under it, shared_error_wording.rs:172:

  `let rows: [(&str, &str, Value); 10] = [`

The suite's own statement of what it is for, shared_error_wording.rs:21-24:

  "//! The sibling suites assert the status and the error CODE of both refusals;
   //! these cases are about the body a caller parses, and the token case spans every
   //! operation that can produce it rather than the four that happen to have a
   //! lifecycle suite."

The model binds twelve such operations, not ten — the two the census omits, from the crate's own generated OPERATIONS.md:

  OPERATIONS.md:51 (DeleteOrganizationEnrollmentConfiguration) — "- **Input:** `target` (OrganizationTarget, required), `configurationTypes` (list<OrganizationEnrollmentConfigurationType>, len 1..1, required), `clientToken` (string, pattern ^[a-zA-Z0-9_-]{1,64}$, @idempotencyToken)"
  OPERATIONS.md:168 (PutOrganizationEnrollmentConfiguration) — "- **Input:** `target` (OrganizationTarget, required), `organizationRuleMode` (OrganizationRuleMode, one of: AnyAllowed | NoneAllowed), `clientToken` (string, pattern ^[a-zA-Z0-9_-]{1,64}$, @idempotencyToken)"

(confirmed against the model: `smithy_query(query="shape",shape="PutOrganizationEnrollmentConfigurationRequest,DeleteOrganizationEnrollmentConfigurationRequest")` reports `clientToken` with `"idempotencyToken": true` on both.)

Both omitted handlers raise the refusal the census is about:

  src/ops/put_organization_enrollment_configuration.rs:313-321 —
    `crate::state::TokenOutcome::TokenInUse => {`
    `    return Err(`
    `        PutOrganizationEnrollmentConfigurationErrorModeled::IdempotencyTokenInUseException(`
    `            IdempotencyTokenInUseException {`
    `                message: Some(crate::state::IDEMPOTENCY_TOKEN_IN_USE_MESSAGE.into()),`

  src/ops/delete_organization_enrollment_configuration.rs:293-301 — the identical arm for `DeleteOrganizationEnrollmentConfigurationErrorModeled::IdempotencyTokenInUseException`.

The crate's single home for that body states the invariant over ALL tokened operations, src/state.rs:1062-1068:

  "/// The ledger is service-wide, so this is the other outcome of a token already
   /// spent ([`TokenOutcome::TokenInUse`]) beside
   /// [`IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]: every operation of this service
   /// that accepts a `clientToken` words that refusal from here, so the body a
   /// caller parses is the same whichever operation first claimed the token and
   /// whichever one re-presents it."
  `pub const IDEMPOTENCY_TOKEN_IN_USE_MESSAGE: &str = "The specified client token is already in use.";`

Test coverage of the two omitted operations' refusal: tests/all/organization_enrollment_configurations.rs:928-942 asserts only `409` and `"IdempotencyTokenInUseException"` via `assert_refused(..)` for `DeleteOrganizationEnrollmentConfiguration`, and :915-925 asserts only the code for `PutOrganizationEnrollmentConfiguration`'s parameter mismatch. No case anywhere asserts the MESSAGE either operation answers.

## Steps to Reproduce

1. Read services/.../tests/all/shared_error_wording.rs:136-144: the doc states the rule holds "on every operation of this service whose input carries a `clientToken`" and that "The ten rows are exactly those operations", listing ten names.
2. Read the table it introduces at shared_error_wording.rs:172: `let rows: [(&str, &str, Value); 10] = [` — ten rows.
3. Ask the model which operations carry a `clientToken` input member (`smithy_query(query="shape",shape="PutOrganizationEnrollmentConfigurationRequest,DeleteOrganizationEnrollmentConfigurationRequest")`, or read OPERATIONS.md:51 and OPERATIONS.md:168): twelve do — the ten named plus PutOrganizationEnrollmentConfiguration and DeleteOrganizationEnrollmentConfiguration.
4. Confirm the two omitted operations really raise the refusal the census is about: src/ops/put_organization_enrollment_configuration.rs:313 and src/ops/delete_organization_enrollment_configuration.rs:293 each carry a `crate::state::TokenOutcome::TokenInUse` arm returning `IdempotencyTokenInUseException` with `crate::state::IDEMPOTENCY_TOKEN_IN_USE_MESSAGE`.
5. Search the suite set for an assertion on the MESSAGE those two answer: tests/all/organization_enrollment_configurations.rs:928-942 asserts status and error code only, which shared_error_wording.rs:21-24 explicitly says is the sibling suites' half and not the body this suite exists to pin.
6. Observe that src/state.rs:1062-1068 asserts the invariant for "every operation of this service that accepts a `clientToken`", so the census that is supposed to hold it to that covers ten of the twelve.
