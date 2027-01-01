Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 919358adeac8eda15dc8c4eeb1aa3f36de52d5fb

# The batch item classifier's account set is read for the REQUEST's Region, so the same stored resource set classifies the same item differently depending on which Region the call was signed for

_Filed: 2027-01-01T05:07:47Z_
_Operation: BatchDisassociateResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `919358adeac8eda15dc8c4eeb1aa3f36de52d5fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchDisassociateResource` classifies each item with `crate::state::resource_set_item_failure_reason(uri, &region, &partition, &accounts, &resource_types)`. Four of those five arguments are properties of the stored SET (its Region, its `ResourceTypeList`, the emulator's partition, the item itself). The fifth, `accounts`, is not: it is built from `crate::state::discoverable_accounts(&*self.engine, &request_region)` — the accounts the discoverable inventory reports resources in **in the Region the call was signed for** — so one of the inputs that decides `NOT_VALID_ACCOUNT_ID` is the CALLER's Region.

That contradicts the handler's own comment five lines above the read, and the documented invariant of `ResourceSetBatchBasis::region` and of `resource_set_item_failure_reason`, both of which state that which items a set may hold is a property of the set and not of the caller.

Observable effect: take a resource set in `eu-west-1` and an item `arn:aws:ec2:eu-west-1:555555555555:instance/i-1`, where 555555555555 owns a discoverable EC2 instance in `eu-west-1` and is in neither the Firewall Manager-local roster nor the AWS Organizations roster. Signed for `eu-west-1` the call reports no failure for that item; signed for `us-east-1` the same call against the same stored set reports it `NOT_VALID_ACCOUNT_ID`. Nothing about the set or the item changed — only the Region the request was signed for.

The identical copy of the read is in `BatchAssociateResource` (batch_associate_resource.rs:247-252), where the same item is accepted or refused association for the same reason; that handler already carries an open wrong-behavior issue, so this one is filed against the handler whose own copy of the defect is independent.

## Evidence

The handler says the request's Region decides nothing about which resources the set may hold — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/batch_disassociate_resource.rs:212-216:

```
        // The Region the REQUEST addresses, which is what the authorization gate
        // names in its refusal. It is NOT what decides which resources the set
        // may hold: that is the set's own Region, read off the stored record
        // below (`crate::state::ResourceSetBatchBasis::region`).
        let request_region = crate::state::request_region(ctx.parts());
```

…and then derives one of the classifier's inputs from exactly that Region — batch_disassociate_resource.rs:221:

```
        let discoverable = crate::state::discoverable_accounts(&*self.engine, &request_region);
```

which is fed into the account set — batch_disassociate_resource.rs:293-296:

```
        let accounts = crate::state::organization_member_accounts(
            roster,
            crate::state::organization_accounts(&store, discoverable, now),
        );
```

and handed straight to the item classifier — batch_disassociate_resource.rs:312-318:

```
            if let Some(reason) = crate::state::resource_set_item_failure_reason(
                uri,
                &region,
                &partition,
                &accounts,
                &resource_types,
            ) {
```

`discoverable_accounts` is Region-scoped — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:4897-4907:

```
pub fn discoverable_accounts<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
) -> BTreeSet<String> {
    DISCOVERABLE_RESOURCE_TYPES
        .iter()
        .flat_map(|resource_type| held_resources(engine, region, resource_type))
        .filter(|held| in_region(&held.uri, region))
        .map(|held| held.account)
        .collect()
}
```

The invariant that is broken — state.rs:3481-3490 (doc of `ResourceSetBatchBasis::region`):

```
    /// against. A resource set is a REGIONAL resource holding the resources of
    /// its own Region, so which resources it can hold is a property of the SET,
    /// not of the caller: the same stored set admits and refuses the same items
    /// whichever Region the call that edits it was signed for.
```

and state.rs:3746-3752 (doc of `resource_set_item_failure_reason`):

```
/// `region` is the Region of the SET … and not the Region the calling request
/// was signed for: a resource set is a regional resource holding the resources
/// of its Region, … so one call cannot decide
/// whether the set may be edited from the set's Region and which resources it
/// may hold from the caller's.
```

Test coverage: tests/all/resource_set_batch_basis/region_scope.rs:113-118 states the same rule —

```
/// RULE: a resource set holds the resources of ITS OWN Region, so the same stored
/// set admits and refuses exactly the same items whichever Region the call that
/// edits it was signed for …
async fn a_set_holds_the_resources_of_its_own_region_whichever_region_edits_it() {
```

— but every item in its table names the emulator's own account (`instance_in` / `distribution`), which is always in the roster, so the account dimension of that rule is never exercised.

## Steps to Reproduce

1. Start the emulator with Firewall Manager, AWS Organizations and Amazon EC2 mounted, and call `AssociateAdminAccount` for the caller's account.
2. Create an EC2 instance in eu-west-1 owned by account 555555555555 (an account the Organizations store does not record as a member and that Firewall Manager has no record of), so its ARN is `arn:aws:ec2:eu-west-1:555555555555:instance/i-1`.
3. Call `PutResourceSet` signed for eu-west-1 with `{"ResourceSet": {"Name": "region-probe", "ResourceTypeList": ["AWS::EC2::Instance"]}}` and note the returned `Id`.
4. Call `BatchDisassociateResource` signed for eu-west-1 with `{"ResourceSetIdentifier": "<Id>", "Items": ["arn:aws:ec2:eu-west-1:555555555555:instance/i-1"]}` — `FailedItems` is empty.
5. Call the identical `BatchDisassociateResource` signed for us-east-1 — `FailedItems` now contains that URI with `Reason: NOT_VALID_ACCOUNT_ID`.
6. The stored set, its Region and the item are unchanged between the two calls, so the answer depended on the Region the request was signed for, which batch_disassociate_resource.rs:212-216 and state.rs:3481-3490 both say it must not.
