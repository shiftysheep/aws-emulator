Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: c2e7744d32c8f267fcb0a1c24b52523a74b78ef9

# The Connect-instance registry-gate census claims "every operation of this service that merely requires a USABLE Connect instance" and "all nine", but DeleteConnectInstanceConfig — which applies that gate and answers the same 404 — is driven nowhere in the file

_Filed: 2026-12-19T20:35:07Z_
_Operation: DeleteConnectInstanceConfig | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c2e7744d32c8f267fcb0a1c24b52523a74b78ef9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/connect_instance_registry_gate.rs` is this crate's one home for the rule "an operation that requires the Connect instance it names to be usable by Campaigns is refused with HTTP 404 `ResourceNotFoundException` ... whenever EITHER half of usability fails ... and persists nothing". Its module header, its row-count sentence and the doc over its row table each make an unqualified COMPLETENESS claim about the operations it spans: "every operation of this service that merely requires a USABLE Connect instance", "all nine", and "The class is every operation that needs a USABLE instance: ..." followed by a prose enumeration of exactly the nine rows.

Twelve handlers of this crate call `crate::state::connect_instance_registry_refusal` (the gate's only entry point). Nine of them are rows of `class_operations()`. Two of the remaining three are accounted for elsewhere in the same file: `ListCampaigns` is driven by its own filter cases (:744-795, in a different status class — it answers 400 `ValidationException`), and `DeleteInstanceOnboardingJob` has its own dedicated table and test (`the_onboarding_job_delete_follows_the_registry_whatever_the_record_says`, :1154-1199), which the header even points at ("with the delete of that job driven by the tables below it").

The twelfth — `DeleteConnectInstanceConfig` — appears nowhere in the file. It is in the class on every criterion the file states: it resolves `connectInstanceId` through the same `connect_instance_registry_refusal` helper before this service's store is locked (src/ops/delete_connect_instance_config.rs:248-271) and answers the same modelled 404 `ResourceNotFoundException` carrying `INSTANCE_NOT_ONBOARDED_MESSAGE` that the class's rows answer, writing nothing.

The omission is an asymmetry rather than a deliberate exclusion, and the file says so twice. Its fourth bullet promises that "an operation on a record this service holds OF such an instance follows the registry too — its own record is no warrant to report on or to change an instance the account gave up", and then delivers that for the ONBOARDING-job record (both its read and its delete) while delivering only the READ for the CONFIGURATION record. And the case that probes the configuration record directly announces "The read and the two writes that hang off the very configuration it reports" (:857-858) and then lists `GetConnectInstanceConfig`, `PutConnectInstanceIntegration` and `DeleteConnectInstanceIntegration` — not the one operation that removes that configuration.

There is no wire-visible divergence today: the handler does apply the gate, and `tests/all/connect_instance_config_deletion.rs::an_instance_the_account_no_longer_holds_has_no_configuration_to_delete` (:618-657) asserts the 404, the sentence and "nothing was written" for exactly this operation. That is why this is LOW. The defect is the false completeness claim in the crate's named census for this rule — the file that exists so that no registry-gated operation can go unassigned. The fix is to add the `DeleteConnectInstanceConfig` row (method `DELETE`, path `{instance}/config`, body `Value::Null`, sentence `INSTANCE_NOT_ONBOARDED_MESSAGE`) and to correct "all nine"/the prose enumeration; no handler, response or existing assertion changes.

## Evidence

The completeness claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/connect_instance_registry_gate.rs:3-4:

```
//! The Amazon Connect instance registry gate, over every operation of this service
//! that merely requires a USABLE Connect instance, end to end over the wire.
```

the row count the header states — connect_instance_registry_gate.rs:27-31:

```
//! The rows differ along what the rule generalises over: which operation of the class
//! is called (all nine, spanning a write that mints a resource, the writes that
//! configure the instance, a delete and the pure reads — the reads of the instance's own
//! configuration and of its own onboarding job among them, with the delete of that job
//! driven by the tables below it), how the instance came to be
```

and the claim restated over the table itself, with its own prose enumeration — connect_instance_registry_gate.rs:131-144:

```
/// Every operation of this refusal class, each with TWO requests for `instance`: one to
/// drive while the account's registry holds the instance, which must be served, and one
/// to drive once it does not, which must be refused, plus the sentence that operation's
/// own wire states for an instance it cannot use. ...
///
/// The class is every operation that needs a USABLE instance: starting an onboarding
/// job, creating a campaign, the instance-integration operations, the two on the
/// instance's communication limits, and the two reads of the instance's own records —
/// its Campaigns configuration and the onboarding job that wrote it. ...
fn class_operations(instance: &str) -> Vec<ClassRow> {
```

The nine rows the table holds (connect_instance_registry_gate.rs:150-229), in order: `StartInstanceOnboardingJob` (:151-156), `GetInstanceOnboardingJobStatus` (:157-162), `CreateCampaign` (:163-176), `PutConnectInstanceIntegration` (:177-190), `DeleteConnectInstanceIntegration` (:191-204), `ListConnectInstanceIntegrations` (:205-210), `PutInstanceCommunicationLimits` (:211-216), `GetInstanceCommunicationLimits` (:217-222), `GetConnectInstanceConfig` (:223-228).

The file promises the WRITES on a record this service holds follow the registry too — connect_instance_registry_gate.rs:22-25:

```
//! * an operation on a record this service holds OF such an instance follows the
//!   registry too — its own record is no warrant to report on or to change an instance
//!   the account gave up — so the two operations on the instance's onboarding job are
//!   refused alike and the WRITE among them removes nothing.
```

and the case that probes the configuration record names "the two writes that hang off" it without the one that removes it — connect_instance_registry_gate.rs:857-877:

```
        // The read and the two writes that hang off the very configuration it reports,
        // each driven against the instance the account no longer holds.
        let probes: Vec<(&str, &str, String, Value)> = vec![
            (
                "GetConnectInstanceConfig",
                "GET",
                config.clone(),
                Value::Null,
            ),
            (
                "PutConnectInstanceIntegration",
...
                "DeleteConnectInstanceIntegration",
```

The omitted operation really does apply the gate and really does answer this class's 404 — src/ops/delete_connect_instance_config.rs:248-271:

```
        match crate::state::connect_instance_registry_refusal(
            &*self.engine,
            &input.connect_instance_id,
        ) {
            None => {}
            Some(crate::state::ConnectInstanceRefusal::NoSuchInstance) => {
                crate::state::audit_onboarding_change(
                    ctx.parts(),
                    Self::NAME,
                    &input.connect_instance_id,
                    "ResourceNotFoundException",
                );
                return Err(
                    DeleteConnectInstanceConfigErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            // The same sentence this operation's wire states on the
                            // onboarding half below, so the two halves of one refusal
                            // cannot be told apart by the caller.
                            message: crate::state::INSTANCE_NOT_ONBOARDED_MESSAGE.to_string(),
```

and it is one of the twelve callers of the gate — `grep -n 'connect_instance_registry_refusal(' src/ops/*.rs` matches get_instance_onboarding_job_status.rs:179, get_instance_communication_limits.rs:171, get_connect_instance_config.rs:173, put_instance_communication_limits.rs:229, delete_instance_onboarding_job.rs:215, delete_connect_instance_integration.rs:238, put_connect_instance_integration.rs:245, **delete_connect_instance_config.rs:248**, list_connect_instance_integrations.rs:180, list_campaigns.rs:185, create_campaign.rs:310, start_instance_onboarding_job.rs:280.

It is driven nowhere in the census file: `grep -n 'DeleteConnectInstanceConfig' tests/all/connect_instance_registry_gate.rs` returns no match, and the only two uses of the `/config` path in the file are GETs (`:148` inside `class_operations`, reached only by the `GetConnectInstanceConfig` row at `:223-228`, and `:834`/`:840` in the config-read case, `call(&router, region, "GET", &config, ...)`).

Test coverage surveyed (why this is LOW, not HIGH): the refusal IS asserted for this operation elsewhere — tests/all/connect_instance_config_deletion.rs:645-657:

```
        assert!(
            router.deregister_connect_instance(&instance),
            "case {case:?}: the fixture registered the instance, so removing it \
             removes a record"
        );

        let (status, body) = delete_config(&router, &instance, policy).await;
        assert_not_found(case, "the delete", status, &body);
        assert_eq!(
            error_message(&body),
            INSTANCE_NOT_ONBOARDED_MESSAGE,
            "case {case:?}: expected the not-onboarded sentence, got {body}"
        );
```

so what is missing is the census row and the row count, not the behaviour. (The sibling census `tests/all/instance_refusal_messages.rs` does table this operation, at :126-132, which is further confirmation it belongs to the class.)

## Steps to Reproduce

1. Read `tests/all/connect_instance_registry_gate.rs:3-4`, `:27-31` and `:131-143`: all three state the suite spans EVERY operation of this service that requires a usable Connect instance, numbering them "all nine" and enumerating them in prose.
2. Count the rows of `class_operations()` at `tests/all/connect_instance_registry_gate.rs:150-229`: nine, listed in the evidence above.
3. Run `grep -n 'connect_instance_registry_refusal(' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/*.rs` — twelve handlers call the gate. Nine are rows; `ListCampaigns` is driven by its own filter cases at `:744-795` and `DeleteInstanceOnboardingJob` by its own table at `:1154-1199`.
4. Run `grep -n 'DeleteConnectInstanceConfig' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/connect_instance_registry_gate.rs` — no match. The only `/config` requests in the file are GETs (`:148`, `:834`/`:840`), so the twelfth gated operation is driven nowhere in the census.
5. Read `src/ops/delete_connect_instance_config.rs:248-271`: it resolves `connectInstanceId` through `connect_instance_registry_refusal` and answers the class's own 404 `ResourceNotFoundException` carrying `INSTANCE_NOT_ONBOARDED_MESSAGE`, writing nothing — the row the census would have given it.
6. Read `tests/all/connect_instance_registry_gate.rs:22-25` and `:857-877`: the file promises the WRITES on a record this service holds of such an instance follow the registry, delivers both the read and the delete for the onboarding-job record, but lists only `GetConnectInstanceConfig`, `PutConnectInstanceIntegration` and `DeleteConnectInstanceIntegration` as "the read and the two writes that hang off the very configuration it reports" — omitting the operation that removes that configuration.
7. Read `tests/all/connect_instance_config_deletion.rs:618-657`: that suite does assert the 404, the sentence and "nothing was written" for this operation, confirming the gap is the census's false completeness claim rather than a mis-served refusal.
