Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: e51973f6393744cc45ce40b82ee8d92ed8fa9d99

# state.rs's enumeration of "each of the other instance-scoped sentences" names three of the four, omitting the onboarding-job sentence its own test census declares as a fifth class

_Filed: 2026-12-23T03:03:40Z_
_Operation: GetInstanceOnboardingJobStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e51973f6393744cc45ce40b82ee8d92ed8fa9d99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`INSTANCE_NOT_FOUND_MESSAGE` is the home of the instance-scoped 404 sentence for the usability class, and its doc is where `src/state.rs` states, for a reader, WHICH other sentence each remaining instance-scoped operation answers with. That statement is written as an exhaustive one — "Each of the other instance-scoped sentences is stated by its own operations" — and then names three: `instance_config_not_found_message`, `instance_id_not_found_message` and `INSTANCE_NOT_ONBOARDED_MESSAGE`.

The crate holds FOUR others, not three. `onboarding_job_not_found_message` is a fifth instance-scoped 404 sentence, documented in the same file as "The one text the two operations whose own resource IS that job (`GetInstanceOnboardingJobStatus` and `DeleteInstanceOnboardingJob`) share", and it is what both of those handlers really answer a 404 with — on both halves of their instance resolution (the Amazon Connect registry half and this service's own store half). The crate's own census for this exact rule, `tests/all/instance_refusal_messages.rs`, says so explicitly: its header generalises over "every instance-scoped one, across all FIVE classes the `Refusal` enum below declares", and that enum declares `Config`, `Instance`, `NotOnboarded`, `Job`, `InstanceId` — the `Job` class being precisely the sentence the `state.rs` enumeration leaves out.

So the crate again holds two statements of one membership rule that disagree: the test census tables five classes and the doc that exists to tell a reader where each sentence lives accounts for four. There is no wire divergence — both handlers compose `crate::state::onboarding_job_not_found_message` and the census drives and asserts it — which is why this is LOW. The hazard is the one the already-fixed `20261218T182029Z-connectcampaignsv2-startinstanceonboardingjob-wrong-behavior--r4` was written to prevent, in the other home of the same rule: that fix corrected the TEST census (it added the `InstanceId` row and class and the "all five classes" count), and left this `src/state.rs` enumeration naming only three of the four others, so a reader who takes it as the index of this service's instance-scoped sentences concludes the onboarding-job pair states one of the three listed classes and words a later refusal of that pair with the wrong one. The fix is doc-only: add the onboarding-job sentence to the enumeration (the two operations whose own resource is that job answer `onboarding_job_not_found_message`), so the list names the four the crate holds. No handler, response or existing assertion changes.

This is NOT the fixed issue above: that one cites `tests/all/instance_refusal_messages.rs:29-34/:112-116` and `src/state.rs:2608-2621` (the `instance_id_not_found_message` helper), neither of which is the sentence quoted here, and its fix is visible in the file as the now-present fifth class.

## Evidence

The unqualified enumeration, naming three of the four others — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:2909-2914 (doc of `INSTANCE_NOT_FOUND_MESSAGE`, defined at :2920):

```
/// Each of the other instance-scoped sentences is stated by its own operations: the
/// ones whose wire states the instance's CONFIGURATION answer
/// [`instance_config_not_found_message`], the onboarding START reports the instance id
/// itself as unresolved ([`instance_id_not_found_message`]), and the campaign listing
/// and the removal of an instance's configuration report the instance as not onboarded
/// ([`INSTANCE_NOT_ONBOARDED_MESSAGE`]).
```

The omitted sentence, documented in the SAME file as an instance-scoped 404 text two operations state — src/state.rs:2340-2362:

```
/// What this service answers when a Connect instance has no onboarding job to report
/// on or to delete: the region holds no record of one, because the instance was never
/// onboarded there or its job has since been deleted — or because the account's Amazon
/// Connect registry no longer holds the instance such a record would be OF
/// ([`connect_instance_registry_refusal`]), which is the half this service's own store
/// cannot answer.
...
/// The one text the two operations whose own resource IS that job
/// (`GetInstanceOnboardingJobStatus` and `DeleteInstanceOnboardingJob`) share, so the
/// two cannot disagree about a request they both refuse.
pub fn onboarding_job_not_found_message(connect_instance_id: &str) -> String {
```

The crate's own census of the very same rule, which tables FIVE classes — tests/all/instance_refusal_messages.rs:32-37 and :63-76:

```
//! The rows differ along what the rule generalises over: the operation (every
//! instance-scoped one, across all five classes the `Refusal` enum below declares),
```
```
/// Which sentence an operation's own wire states, and so which text its 404 carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Refusal {
    /// The instance's Campaigns configuration reported as not found, naming it.
    Config,
    /// The instance reported as not usable by Campaigns.
    Instance,
    /// The instance reported as not onboarded.
    NotOnboarded,
    /// The instance's onboarding job reported as not existing.
    Job,
    /// The instance id itself reported as unresolved, naming it.
    InstanceId,
}
```

with the `Job` class's own bullet in that header — tests/all/instance_refusal_messages.rs:21-24:

```
//! * the two whose own resource is the onboarding JOB report that record as not
//!   existing, naming the AWS account the call was made in beside the instance asked
//!   about — an onboarding record belongs to one account's instance, so that is how a
//!   caller tells "never onboarded in THIS account" from a cross-account mistake;
```

The handlers that really answer that sentence, on both halves of their resolution — src/ops/get_instance_onboarding_job_status.rs:184-196 and :212-222:

```
            Some(crate::state::ConnectInstanceRefusal::NoSuchInstance) => {
                return Err(
                    GetInstanceOnboardingJobStatusErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            message: crate::state::onboarding_job_not_found_message(
                                &input.connect_instance_id,
                            ),
```

and src/ops/delete_instance_onboarding_job.rs:229-239 and :288-298:

```
                return Err(
                    DeleteInstanceOnboardingJobErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            message: crate::state::onboarding_job_not_found_message(
                                &input.connect_instance_id,
                            ),
```

That these are the only two homes of the rule, and the only two sides to reconcile: `grep -n "onboarding_job_not_found_message\|instance_config_not_found_message\|instance_id_not_found_message\|INSTANCE_NOT_ONBOARDED_MESSAGE\|INSTANCE_NOT_FOUND_MESSAGE" src/` matches five sentence helpers in `src/state.rs` and their call sites in `src/ops/*.rs`; the enumeration at :2909-2914 is the only place in `src/` that claims to list them.

Test coverage surveyed (why this is doc-only and LOW): `tests/all/instance_refusal_messages.rs` drives the onboarding-job pair and asserts the exact text through `Refusal::Job` (:89-93, `"Instance onboarding record does not exist for aws account id {} and instance id {instance}"`), and `Refusal::refuses` (:102-115) keeps the `Job` rows out of only the in-progress case, so the handlers' side is pinned and correcting the sentence changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:2909-2914: "Each of the other instance-scoped sentences is stated by its own operations", followed by exactly three — `instance_config_not_found_message`, `instance_id_not_found_message`, `INSTANCE_NOT_ONBOARDED_MESSAGE`.
2. Read src/state.rs:2340-2362: `onboarding_job_not_found_message` is a further instance-scoped 404 sentence, documented as "The one text the two operations whose own resource IS that job (`GetInstanceOnboardingJobStatus` and `DeleteInstanceOnboardingJob`) share" — so the crate holds four others, not three.
3. Run `grep -n 'onboarding_job_not_found_message' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/*.rs`: four call sites across the two onboarding-job handlers (get_instance_onboarding_job_status.rs:188 and :215, delete_instance_onboarding_job.rs:232 and :291), confirming the omitted sentence is really answered by operations of this service.
4. Read tests/all/instance_refusal_messages.rs:32-37 and the `Refusal` enum at :63-76: the crate's own census for this rule generalises over "all five classes the `Refusal` enum below declares" and declares `Config`, `Instance`, `NotOnboarded`, `Job`, `InstanceId` — five, with `Job` being the class src/state.rs:2909-2914 does not name.
5. Read tests/all/instance_refusal_messages.rs:21-24 and :89-93: the header bullets the onboarding-JOB class and the census asserts its exact wording, so the handlers are right and the enumeration in src/state.rs is the drifted side.
6. Confirm this is not the already-fixed `20261218T182029Z-connectcampaignsv2-startinstanceonboardingjob-wrong-behavior--r4`: that issue cites tests/all/instance_refusal_messages.rs:29-34/:112-116 and src/state.rs:2608-2621, and its fix is present (the `InstanceId` class and the "all five classes" count), while src/state.rs:2909-2914 still lists three.
