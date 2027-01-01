Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-provisioned-limit-round-trip
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-provisioned-limit-round-trip
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|UpdateProvisionedLimit|2xx->4xx|$.Limit
Issue-Key: cognito-idp|UpdateProvisionedLimit|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: f6b3616b2ed752cbcf9f6bd8827f6c6168e6aab5

# cognito-idp: UpdateProvisionedLimit refuses a rate equal to the limit already in force instead of provisioning it

> _Note: this issue was identified against the code base at commit `f6b3616b2ed752cbcf9f6bd8827f6c6168e6aab5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedLimit

## Description
Cause 1 of 1: UpdateProvisionedLimit invents a refusal for a RequestedLimitValue that equals the rate the limit is currently enforced at, so the ordinary round trip (read a limit, then provision the rate just read, or provision the category's included rate on an account that has adjusted nothing) is answered 400 instead of 200 and nothing is stored.

AWS: Smithy model, UpdateProvisionedLimit — input LimitDefinition (LimitDefinitionType, @required) + RequestedLimitValue (IntegerType, @required); output Limit (LimitType, @required) with LimitDefinition, ProvisionedLimitValue and FreeLimitValue all @required; modeled errors InvalidParameterException (400), ServiceQuotaExceededException (400), NotAuthorizedException (403), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500). The operation's documentation states only one constraint on the value: "The value must be between the default limit and your account-level maximum limit in Service Quotas." LimitClass has the single value API_CATEGORY; LimitDefinitionType.Attributes documents the Category key. Neither the model nor its documentation declares any refusal for re-asserting the rate a limit already stands at — a request inside that range is accepted and the operation returns the limit as it now stands. The recorded response for a request whose value equals the in-force rate is HTTP 200 carrying Limit with the definition echoed back (LimitClass API_CATEGORY, Attributes.Category the requested category) and ProvisionedLimitValue equal to the requested value; FreeLimitValue is the category's included rate, which for the recorded category equals the requested value.

Emulator: the same request is answered HTTP 400 with no Limit member at all. The handler resolves the category and then calls the state's set_api_category_limit, which compares the requested rate to the rate currently in force and, when they are equal, returns a RateRefusal::SameAsProvisioned before the documented range is even examined; that is rendered as InvalidParameterException with the message "Requested value is the same as the current provisioned limit". In that message the whole sentence is fixed text — it carries no category, no rate and no bound, so no part of it comes from the request or from state — and no AWS-documented or recorded error uses it. The refusal also stores nothing, so a subsequent read still reports the old rate and the round trip never converges.

The same code path makes the operation unsatisfiable more generally: the account's Service Quotas ceiling defaults to the category's own included rate, so the accepted range collapses to the single value equal to the included rate — and that value is exactly the one the SameAsProvisioned check rejects first. Every requested rate therefore lands on one of the three refusals (below the included rate, above the ceiling, or equal to the rate in force) and no rate can ever be provisioned on a fresh account. Hypothesis: the ceiling default and the equality check were introduced together to make the range observable, but AWS's account-level maximum is strictly above the default limit for these categories, so the ceiling default is what makes the equality check unavoidable.

Why: a client that reads a provisioned limit and writes it back — the normal idempotent configure-to-desired-state pattern used by IaC and by retry-after-timeout logic — gets a 400 InvalidParameterException instead of the limit echoed at 200, and sees a parameter error for a request AWS accepts. Because the refusal stores nothing, no amount of retrying converges, and because the ceiling collapses the accepted range onto the rejected value, provisioning any rate at all is impossible: the operation can never return success, so provisioned-limit configuration cannot be exercised against the emulator and GetProvisionedLimit always reports the unadjusted rate.

Fix: the operation's state transition for UpdateProvisionedLimit — drop the SameAsProvisioned refusal so a rate inside the documented range is stored and echoed whether or not it moves the limit, and give the account's Service Quotas ceiling a default above the category's included rate so the documented range is non-degenerate. The handler's error mapping should then no longer need an InvalidParameterException variant for an unmoved limit.

Traces: cognito-idp-provisioned-limit-round-trip#task#2 — UpdateProvisionedLimit expected HTTP 200 with Limit {LimitDefinition {LimitClass API_CATEGORY, Attributes {Category: UserRead}}, ProvisionedLimitValue 120, FreeLimitValue 120}; got HTTP 400 with Limit absent.

## Evidence
Fixture cognito-idp-provisioned-limit-round-trip, step task#2, operation UpdateProvisionedLimit (service cognito-idp).

Expected (recorded AWS): status 200, body $.Limit = {"FreeLimitValue": 120, "LimitDefinition": {"Attributes": {"Category": "UserRead"}, "LimitClass": "API_CATEGORY"}, "ProvisionedLimitValue": 120}.

Actual (emulator): status 400, $.Limit missing (got None). The replay reports: 'status: expected 200, got 400' and '$.Limit: missing'.

Error the emulator returns on that path, from the checkout: __type InvalidParameterException (HTTP 400), message "Requested value is the same as the current provisioned limit". The entire message is fixed text with no variable parts, and it matches no error AWS documents or the corpus records for this operation.

Code the behavior comes from:
- services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/state.rs:4888-4909 — set_api_category_limit returns Err(RateRefusal::SameAsProvisioned) when enforced_api_rate(category) == requested, checked before the range bounds.
- services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/state.rs:4753-4755 — default_api_category_quota_ceiling returns category.free_rate, collapsing the accepted range to a single value.
- services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/state.rs:4692-4693 — SAME_AS_PROVISIONED_MESSAGE, the invented sentence.
- services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/state.rs:4556-4559 — API category UserRead has free_rate 120, which is why a request for 120 equals the in-force rate on an unadjusted account.
- services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/update_provisioned_limit.rs:227-246 — refused() maps RateRefusal::SameAsProvisioned onto InvalidParameterException.

Model consulted via smithy_query on services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json (operation UpdateProvisionedLimit; shapes LimitType, LimitDefinitionType, LimitClass).

No open issue covers this: a search of the open issues for 'provisioned' returns only CloudFormation/ServiceCatalog/Lambda/Kinesis entries and the cognito-idp OAuth2 report (20261230T225320Z-cognito-idp-3-net-new-causes-oauth2-token--r2.md), none of which mentions UpdateProvisionedLimit. The replay cluster carries no owned_by and no stub_path.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from the checkout.
2. Replay fixture cognito-idp-provisioned-limit-round-trip and stop at step task#2, or reproduce by hand:
   a. Call GetProvisionedLimit with LimitDefinition {LimitClass: "API_CATEGORY", Attributes: {"Category": "UserRead"}} and note the ProvisionedLimitValue it reports (the category's included rate on an account that has adjusted nothing).
   b. Call UpdateProvisionedLimit with that same LimitDefinition and RequestedLimitValue set to the value just read.
3. Observe HTTP 400 with __type InvalidParameterException and message "Requested value is the same as the current provisioned limit", and no Limit member in the body.
4. AWS answers HTTP 200 with Limit carrying the echoed LimitDefinition, ProvisionedLimitValue equal to the requested value and FreeLimitValue equal to the category's included rate.
5. Also observe that no other RequestedLimitValue succeeds either: a lower value is refused BelowFreeRate and any higher value is refused AboveQuotaCeiling, because the default quota ceiling equals the included rate.
