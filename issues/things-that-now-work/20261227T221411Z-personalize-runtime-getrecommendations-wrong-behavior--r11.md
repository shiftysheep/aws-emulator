Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 7a0c265d649e198afc4a6438f2178789303f7368

# The test harness's headline statement of the ARN rule says an endpoint resolves only references of its own Region, which state.rs and the suite that owns that rule both deny

_Filed: 2026-12-27T22:14:11Z_
_Operation: GetRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7a0c265d649e198afc4a6438f2178789303f7368`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate fixes ONE rule for how an ARN-carrying member is read as a reference: the resource TYPE, the owning ACCOUNT and a non-empty resource id decide it, and the PARTITION and REGION are deliberately not read at all. `src/state.rs`'s `resource_reference` states that explicitly, and `tests/all/arn_locality.rs` — the suite its own doc names as the owner of the rule — asserts it end to end: a campaign minted for `us-east-1` is served HTTP 200 from the `eu-west-1` and `ap-southeast-2` endpoints, and a campaign ARN of another Region earns the ordinary existence refusal rather than an invalid-reference one.

The shared harness `tests/all/support.rs` states the OPPOSITE as the reason its `REGION` constant exists: "a campaign, recommender or filter is a REGIONAL resource, so the endpoint serving a request resolves only references of its own Region (see `arn_locality.rs`, which owns that rule)". That is the one place in the crate a reader meets the rule first — every suite imports `REGION` from it — and it points at the very file that asserts the contrary.

Nothing on the wire is wrong today: the three handlers resolve through `ComAmazonawsPersonalizeruntimeAmazonpersonalizeruntimeState::resolve` -> `require_reference` -> `resource_reference`, which reads neither partition nor Region, and every assertion in the crate agrees with that. The defect is that the harness's stated rule denies the rule the production code and the owning suite hold, which is exactly the drift this member has already been corrected on repeatedly (see the fixed issues on invalid-ARN vs. unresolvable wording). A maintainer extending a suite from `support.rs`'s statement would seed resources in the served Region only, or add a Region gate to `resource_reference`, and break `the_refusal_is_the_same_whichever_region_serves_the_request`. Fixing it changes prose only; every response and every existing assertion stays exactly as it is.

## Evidence

The harness's statement of the rule — services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/tests/all/support.rs:27-31:
```
/// The Region every suite's requests are signed for, and the Region the ARNs they name
/// live in: a campaign, recommender or filter is a REGIONAL resource, so the endpoint
/// serving a request resolves only references of its own Region (see `arn_locality.rs`,
/// which owns that rule).
pub const REGION: &str = "us-east-1";
```

The suite it names as the owner of the rule, stating the opposite — services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/tests/all/arn_locality.rs:30-36:
```
//! What is NOT part of the rule, and is asserted here so the gate cannot drift into it: the
//! partition and the Region a reference names. Those two and the account are this suite's
//! other half, and what its name is about: WHERE a reference points decides whether it names
//! a resource only through the account. A campaign ARN of another Region is a reference this
//! registry simply does not hold, so it earns the existence refusal — the same answer as one
//! of the served Region that was never created — and an endpoint resolves a reference it
//! holds whatever Region the request was signed for.
```

The production rule the three handlers resolve through — services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:970-974:
```
/// The partition and the Region are deliberately NOT read: a complete reference of this
/// kind that this registry does not hold is the condition [`Denied::unresolvable`] states,
/// whatever Region it names. Whether the CALLER may reference a resource of ANOTHER
/// account is decided before any of this, and an account-less value is left to this check
/// by that gate on purpose (see [`authorization`]).
```
and its implementation at src/state.rs:975-986, which reads only `parsed.resource_type()`, `parsed.account` and the resource id — never `parsed.region`.

Test coverage of the behaviour, all of it agreeing with `state.rs` and none with `support.rs` — services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/tests/all/arn_locality.rs:470-491:
```
async fn the_refusal_is_the_same_whichever_region_serves_the_request() {
    // The rule reads the value, not the endpoint: every Region's endpoint refuses a value
    // that names no resource the same way, and resolves the references it holds — including
    // one minted for ANOTHER Region, which is a resource this registry holds like any other.
    ...
        assert_eq!(
            status, 200,
            "case served from {served}: a registered campaign must be served whatever Region \
             the request is signed for, got {status} with {parsed}"
        );
```
and arn_locality.rs:421-464 (`a_complete_reference_the_registry_does_not_hold_still_earns_the_existence_refusal`), whose rows include "another commercial Region", "a Region differing in one character" and "a Region of another partition" and assert the plain `<arn> does not exist or is not active yet.` sentence for every ARN member of all three operations.

## Steps to Reproduce

1. Read services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/tests/all/support.rs:27-31 — the harness says the endpoint serving a request 'resolves only references of its own Region' and names tests/all/arn_locality.rs as the owner of that rule.
2. Read tests/all/arn_locality.rs:30-36 — that suite states the partition and the Region are explicitly NOT part of the rule, and that 'an endpoint resolves a reference it holds whatever Region the request was signed for'.
3. Read src/state.rs:970-986 — `resource_reference`, the one check every ARN member of all three operations resolves through, documents that the partition and Region are deliberately not read and inspects only the resource type, the account and the resource id.
4. Run `cargo test -p service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime the_refusal_is_the_same_whichever_region_serves_the_request` — it passes by asserting HTTP 200 when a campaign minted for us-east-1 is served from the eu-west-1 and ap-southeast-2 endpoints, i.e. the exact case support.rs's doc says the endpoint will not resolve.
5. Boot the emulator, register a campaign under arn:aws:personalize:us-east-1:<account>:campaign/c, then POST /recommendations signed for eu-west-1 with that campaignArn: the call answers 200 with an itemList, not a refusal.
