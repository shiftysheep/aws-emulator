Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: e1dbcba2db4fad62eb2765a28325eb6e7b555698

# The store's `# Growth` census states "A read never writes" and scopes idempotency-token reclamation to "a deleted group", both of which the same crate contradicts

_Filed: 2026-12-29T00:24:18Z_
_Operation: ListBillingGroups | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e1dbcba2db4fad62eb2765a28325eb6e7b555698`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsBillingconductorAwsbillingconductorState`'s doc comment carries this crate's `# Growth` census — the one place a later change reads to learn what can grow each map and what reclaims it. Two of its statements are contradicted by code in the same crate:

1. **"A read never writes."** Every payer-gated operation — which is every operation except the three tagging ones — is served through `PreHandlerChecks`, which settles the automatic account associations AND the indirect billing transfer billing groups *before* dispatching to the operation. `ListBillingGroups` is payer-gated (it is not in `PAYER_UNGATED_OPERATIONS`), so serving this `@readonly` listing runs `settle_automatic_account_associations` and `settle_automatic_transfer_billing_groups`, and those writes are not no-ops: they overwrite `observed_family_accounts`, insert account memberships through `associate_account`, and can insert a brand-new `BillingGroupRecord` into `billing_groups` plus an entry into `transfer_billing_groups`. A `ListBillingGroups` call can therefore grow `billing_groups` — the very map the bullet above the sentence bounds — and the group it inserted is reported by that same response. The settle path is deliberate and documented at length in `src/service.rs` and in the two state modules ("ahead of every operation this service serves"), so the CODE is right here and the census sentence is the stale half.

2. **"the idempotency index … additionally drops the entries that point at a deleted group."** The reclamation is not group-specific: `release_idempotent_arns` is called by all four removals of this store, and its own doc says so in as many words, naming `remove_billing_group`, `remove_custom_line_item`, `remove_pricing_rule` and `remove_pricing_plan` and stating that it is "Written ONCE … so the two statements cannot drift apart". The census is exactly the second statement that drifted: a reader following it would believe a deleted pricing plan, pricing rule or custom line item leaves its `ClientToken` entries behind, pointing at an ARN that no longer resolves — which is the replay-into-a-dead-ARN failure the helper exists to prevent, and which a later removal added for a fifth record kind would reintroduce.

There is no behavioral impact on any response: the fix is to correct the two census sentences so they describe what the crate already does (a read does settle the writes the Organizations roster has made due; every removal reclaims its tokens). Nothing about the settle path or about `release_idempotent_arns` should change — both are the behaviour earlier fixed issues put there.

## Evidence

The census, `src/state.rs:2961-2970`:
```
/// * the idempotency index is capped at [`MAX_IDEMPOTENCY_TOKENS`], evicts
///   oldest-first, and additionally drops the entries that point at a deleted
///   group.
...
/// A read never writes. The response side is capped too: every page is at most
/// the request's `MaxResults`, or [`DEFAULT_PAGE_SIZE`] when it names none.
```

The write a READ performs — `src/service.rs:515-518`, inside the pre-handler wrapper every modelled operation is registered through (`src/service.rs:265-299`, which includes `list_billing_groups::ListBillingGroups`):
```
            if self.payer_gated {
                crate::state::settle_automatic_account_associations(&*self.engine);
                crate::state::settle_automatic_transfer_billing_groups(&*self.engine);
            }
```
and `src/service.rs:186-187` shows `ListBillingGroups` is gated, so the branch is taken for it:
```
pub const PAYER_UNGATED_OPERATIONS: &[&str] =
    &["ListTagsForResource", "TagResource", "UntagResource"];
```

What those settles write — `src/state/auto_association.rs:81` and `:108`:
```
        self.observed_family_accounts = roster.into_keys().collect();
...
            self.associate_account(&account_id, &group_arn);
```
and `src/state/transfer_billing_groups.rs:203-209`:
```
                self.billing_groups.insert(arn.clone(), record);
                self.billing_group_names.insert(name, arn.clone());
                self.associate_account(account_id, &arn);
                self.transfer_billing_groups
                    .entry(transfer_arn.clone())
                    .or_default()
                    .insert(account_id.clone(), arn.clone());
```
The same file states the design the census omits, `src/state/transfer_billing_groups.rs:20-25`: "it is SETTLED — observed and materialised — ahead of every operation this service serves, through [`settle_automatic_transfer_billing_groups`]".

The other side of the idempotency statement — `src/state.rs:3265-3269`, the helper's own doc:
```
    /// reason the insert half is: every removal of this store
    /// ([`Self::remove_billing_group`], [`Self::remove_custom_line_item`],
    /// [`Self::remove_pricing_rule`], [`Self::remove_pricing_plan`], and any removal added
    /// later) reclaims its tokens through here, so the two statements cannot drift apart.
```
and its four call sites: `src/state.rs:3577` (`remove_billing_group`), `src/state.rs:3652` (`remove_custom_line_item`), `src/state.rs:3883` (`remove_pricing_rule`), `src/state.rs:3933` (`remove_pricing_plan`) — each `self.release_idempotent_arns(<arn>);`.

Test coverage of the surface this touches (none of which reads the census, which is why the drift is not caught): `tests/all/auto_associate_new_family_accounts.rs`, `tests/all/auto_associate_billing_group_cap.rs`, `tests/all/organization_linked_account_roster.rs`, `tests/all/billing_transfer_identity.rs`, `tests/all/idempotency_token_reclamation.rs`, `tests/all/pricing_plan_delete.rs`, `tests/all/delete_custom_line_item.rs`. Every response and every existing test stays unchanged by correcting the two sentences.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs:2969`: the store's `# Growth` census closes with "A read never writes."
2. Read `src/service.rs:186-187`: `PAYER_UNGATED_OPERATIONS` lists only the three tagging operations, so `ListBillingGroups` is payer-gated.
3. Read `src/service.rs:515-518`: for a payer-gated operation the wrapper calls `settle_automatic_account_associations` and `settle_automatic_transfer_billing_groups` before dispatching — i.e. before serving the `@readonly` `ListBillingGroups`.
4. Read `src/state/auto_association.rs:81,108` and `src/state/transfer_billing_groups.rs:203-209`: those settles assign `observed_family_accounts`, call `associate_account`, and `insert` into `billing_groups`, `billing_group_names` and `transfer_billing_groups` — so serving a read can grow the very maps the census bounds, and the inserted group is reported by that read.
5. Read `src/state.rs:2961-2963`: the census says the idempotency index "additionally drops the entries that point at a deleted group".
6. Read `src/state.rs:3258-3275` and the four call sites at `src/state.rs:3577`, `:3652`, `:3883`, `:3933`: `release_idempotent_arns` is called by every removal of this store — billing group, custom line item, pricing rule and pricing plan — and its own doc says exactly that, so the census names one of the four.
