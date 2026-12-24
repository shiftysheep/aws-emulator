Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 4f02d7b3f9495ad1c282d5c3e25cece700799ead

# A batch membership change moves the resource set's LastUpdateTime but never rotates its UpdateToken, so the optimistic lock misses the change

_Filed: 2026-12-17T16:23:48Z_
_Operation: BatchAssociateResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4f02d7b3f9495ad1c282d5c3e25cece700799ead`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchAssociateResource` and `BatchDisassociateResource` write a resource set's membership through `crate::state::write_resource_set_resources` -> `ResourceSetRecord::set_resources`, which moves the record's `updated_at` (projected as `ResourceSet$LastUpdateTime`) but leaves `ResourceSetRecord::update_token` untouched.

The crate decides, in `set_resources`' own doc, that a membership change IS a change to the resource set and that it is to be treated "exactly as a rewrite of the set's document" — which is why `LastUpdateTime` moves. But a rewrite of the document (`PutResourceSet`) ALSO mints a fresh `UpdateToken` precisely so "a successful write makes the caller's token stale". The membership writers do only half of that, so:

* A client that reads the set (`GetResourceSet` -> token T), then associates or disassociates resources, then sends a CONDITIONAL `PutResourceSet` carrying T, is accepted — even though the resource set has changed since the token was retrieved. That is exactly the lost update the modelled optimistic lock exists to prevent.
* One and the same `ResourceSet` response then self-contradicts: `LastUpdateTime` reports that the set changed while `UpdateToken` is still the value handed out before the change, so a client using the token as the change detector (which is what the member is documented for) sees no change at all.

The membership writers do not report a changed token, and nothing else in the crate rotates it.

## Evidence

Smithy, `com.amazonaws.fms#ResourceSet$UpdateToken` (smithy_query query="doc"):

> "An optional token that you can use for optimistic locking. Firewall Manager returns a token to your requests that access the resource set. **The token marks the state of the resource set resource at the time of the request.** … To make a conditional change to the resource set, provide the token in your update request. **Firewall Manager uses the token to ensure that the resource set hasn't changed since you last retrieved it.** If it has changed, the operation fails …"

The crate's own rule that a membership change IS a change to the set — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:653-673:

```
    /// Make `resources` this resource set's membership, recording `now` as the
    /// instant the set changed exactly when the membership it holds changed.
    ///
    /// The ONE writer of [`Self::resources`] after a record is created, used by
    /// both batch membership writers. Which resources a set holds is part of the
    /// set, so a call that adds or removes a member changed the set and
    /// `LastUpdateTime` — the member every reader projects from
    /// [`Self::updated_at`] — moves to that instant, exactly as a rewrite of the
    /// set's document moves it.
    …
    pub fn set_resources(&mut self, resources: BTreeSet<String>, now: SystemTime) -> bool {
        if self.resources == resources {
            return false;
        }
        self.resources = resources;
        self.updated_at = now;
        true
    }
```

Note: `updated_at` is assigned; `update_token` is not. Neither is it in the shared writer — state.rs:3462-3473:

```
pub fn write_resource_set_resources(
    store: &mut ComAmazonawsFmsAwsfms20180101State,
    id: &str,
    resources: BTreeSet<String>,
    now: SystemTime,
) -> Result<(), ResourceNotFoundException> {
    let Some(record) = store.resource_sets.get_mut(id) else {
        return Err(resource_not_found());
    };
    record.set_resources(resources, now);
    Ok(())
}
```

The OTHER half of "exactly as a rewrite of the set's document", which the document rewriter does do — src/ops/put_resource_set.rs:300-302:

```
                    // A successful write makes the caller's token stale, so the
                    // next conditional update has to read the current one back.
                    update_token: crate::state::mint_identifier(),
```

and the conditional check that is therefore satisfied by a pre-batch token — src/ops/put_resource_set.rs:278-292:

```
                if requested_token
                    .as_deref()
                    .is_some_and(|token| token != existing.update_token)
                {
                    return Err(PutResourceSetErrorModeled::InvalidOperationException(
                        InvalidOperationException {
                            message: Some(
                                "the UpdateToken in the request does not match the UpdateToken \
                                 of the current resource set"
                                    .to_string(),
                            ),
                        },
                    )
                    .into());
                }
```

The two call sites of the membership writer — src/ops/batch_associate_resource.rs:345-346 and src/ops/batch_disassociate_resource.rs:315-316:

```
        crate::state::write_resource_set_resources(&mut store, &id, membership, now)
            .map_err(BatchAssociateResourceErrorModeled::ResourceNotFoundException)?;
```

This crate's own test suite states the rule the membership path breaks — tests/all/administrator_gated_operations.rs:660-663:

```
/// The `UpdateToken` rules the member's own documentation states: not allowed on
/// a create, optional on an update (a token that is sent must match), rotated by
/// every successful write; a resource set cannot be renamed; and an `Id` that
/// names nothing is refused.
```

Test coverage of the membership path: tests/all/resource_set_membership_last_update_time.rs pins only `LastUpdateTime` (a grep for `token`/`UpdateToken` in that file returns no matches), and tests/all/resource_set_disassociation.rs:462 re-reads the token out of the store immediately before its `PutResourceSet` (`let token = with_store(&engine, |store| store.resource_sets[&id].update_token.clone());`), so no existing test pins the token staying put across a batch call.

## Steps to Reproduce

1. AssociateAdminAccount with the emulator's account so the administrator gate at batch_associate_resource.rs:239 admits the calls.
2. PutResourceSet with {"ResourceSet": {"Name": "s", "ResourceTypeList": ["AWS::EC2::Instance"]}}. Record the minted `ResourceSet.UpdateToken` as T and `ResourceSet.LastUpdateTime` as L0.
3. BatchAssociateResource on that set with one well-formed, in-scope instance ARN. It answers 200 with an empty `FailedItems`.
4. GetResourceSet for the same `Identifier`. Observed: `LastUpdateTime` has moved past L0 (the membership changed the set), while `UpdateToken` is still T.
5. PutResourceSet with {"ResourceSet": {"Id": <id>, "Name": "s", "ResourceTypeList": ["AWS::EC2::VPC"], "UpdateToken": T}} — i.e. a CONDITIONAL update carrying the token retrieved before step 3. Observed: 200, the update is applied. Expected per `ResourceSet$UpdateToken` ("Firewall Manager uses the token to ensure that the resource set hasn't changed since you last retrieved it") and per the crate's own "exactly as a rewrite of the set's document" rule at state.rs:659-661: the set HAS changed since T was retrieved, so T is stale.
