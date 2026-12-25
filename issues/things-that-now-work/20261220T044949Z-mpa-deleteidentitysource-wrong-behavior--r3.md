Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 0da25763bf4a520322de8f91fa2f831c3660d8cd

# A delete started while an identity source is still CREATING discards the activation the clock owed, so a source that is then kept by the in-use rule reports no ApprovalPortalUrl for ever

_Filed: 2026-12-20T04:49:49Z_
_Operation: DeleteIdentitySource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0da25763bf4a520322de8f91fa2f831c3660d8cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`IdentitySource::begin_deletion` moves the record to `DELETING` and, in the same step, drops the activation instant the clock already owed it (`self.activation_due = None`). The approval portal of the IAM Identity Center instance is recorded ONLY by `IdentitySource::activate`, and `materialize_due`'s activation pass runs only for a source whose status is still `Creating` — so a source deleted inside its activation window never establishes its instance association and never records `approval_portal_url`.

That would be invisible if such a source always disappeared, but the crate deliberately keeps it: `materialize_due` carries out a scheduled removal only while nothing stored names the source, and an approval team recorded between the delete and the removal's due instant keeps it ("The removal stays owed and is carried out at the first instant nothing stored names the source any more"). The record is then stored indefinitely in `DELETING` with `activation_due == None` and `approval_portal_url == None`, so `GetIdentitySource` and `ListIdentitySources` report that source with no `ApprovalPortalUrl` for ever.

That contradicts the rule the crate states for the member in both of its readers: the portal is "absent only while the source is still `CREATING`". Here it is absent while the source is `DELETING`, permanently, and no code path can ever record it — `begin_deletion` is the only writer of `activation_due = None` outside `activate`, and `activate` is unreachable once the status has moved off `Creating`.

## Evidence

The rule the crate states for the member, in the listing's own projection:

`services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_identity_sources.rs:208-214`
```
// The approval portal is the one recorded on the source when its
// association with the IAM Identity Center instance was established
// ([`crate::state::IdentitySource::activate`]), so it is reported for
// every source that association is live for and absent only while the
// source is still `CREATING` — never recomputed here, so two reads of
// one source cannot report two portals.
approval_portal_url: source.approval_portal_url.clone(),
```

and on the stored field itself, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:1986-1991`:
```
/// The portal exists once the association with the instance does, so it is recorded
/// when this source's activation comes due ([`IdentitySource::activate`]) and is
/// `None` for as long as the source is still `CREATING`. ...
pub approval_portal_url: Option<String>,
```

The code that breaks it — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:2072-2083`:
```
pub fn begin_deletion(&mut self, now: SystemTime) -> bool {
    if self.status == IdentitySourceStatus::Deleting {
        return true;
    }
    let Some(deletion_due) = now.checked_add(IDENTITY_SOURCE_DELETION_DELAY) else {
        return false;
    };
    self.status = IdentitySourceStatus::Deleting;
    self.activation_due = None;
    self.deletion_due = Some(deletion_due);
    true
}
```

The portal is written nowhere else — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:2046-2051`:
```
pub fn activate(&mut self) {
    self.status = IdentitySourceStatus::Active;
    self.activation_due = None;
    self.approval_portal_url =
        Some(approval_portal_url(&self.instance_arn, &self.instance_region));
}
```

and `activate` is unreachable once the status has moved off `Creating` — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3442-3453`:
```
for source in self.identity_sources.values_mut() {
    if source.status != IdentitySourceStatus::Creating {
        continue;
    }
    let Some(due) = source.activation_due else {
        continue;
    };
    ...
    source.activate();
}
```

The record is kept rather than removed — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3650-3669`:
```
// ... a reference
// recorded after that request was accepted keeps the source, so no read ever
// reports an approver authenticated by a source this store no longer holds. The
// removal stays owed and is carried out at the first instant nothing stored names
// the source any more.
let removable: Vec<String> = self
    .identity_sources
    .values()
    .filter(|source| {
        source.status == IdentitySourceStatus::Deleting
            && source.deletion_due.is_some_and(|due| due <= now)
            && self.team_arn_using_identity_source(&source.arn).is_none()
    })
```

and the in-use ConflictException that would have blocked the delete is decided only at REQUEST time, against the store as it stood then — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/delete_identity_source.rs:290-302`:
```
if let Some(team_arn) = state.team_arn_using_identity_source(&input.identity_source_arn) {
    ...
    return Err(DeleteIdentitySourceErrorModeled::ConflictException(ConflictException { message }).into());
}
```

Test coverage: `tests/all/identity_source_approval_portal.rs` pins the rule only for the activated and the still-`CREATING` cases — its header (lines 5-9) states "once that association is live the service reports a portal URL ... and reports none while the association is still being established", and every row activates the source (`CLOCK_SLACK` over `state::IDENTITY_SOURCE_ACTIVATION_DELAY`, line 41-43). No row covers a source deleted before its activation came due, so nothing pins the current answer with a stated reason. `tests/all/identity_source_in_use_by_pending_update.rs` and `tests/all/identity_source_removal_in_use.rs` cover the in-use retention, but for sources that were already `ACTIVE`.

## Steps to Reproduce

1. Make the caller the organization's management account (so the gated creates are served).
2. `CreateIdentitySource` with a valid `IamIdentityCenter.InstanceArn` and `Region`; the source is recorded `CREATING` with `activation_due = now + IDENTITY_SOURCE_ACTIVATION_DELAY` (500 ms).
3. Within that 500 ms, call `DeleteIdentitySource` on the returned `IdentitySourceArn`. No team names it yet, so the in-use `ConflictException` is not raised and `begin_deletion` sets `status = DELETING`, `activation_due = None`, `deletion_due = now + IDENTITY_SOURCE_DELETION_DELAY`.
4. Before that removal comes due (another 500 ms), call `CreateApprovalTeam` with an approver whose `PrimaryIdentitySourceArn` is that identity source's ARN.
5. Wait past `deletion_due` and call `GetIdentitySource` (or `ListIdentitySources`) for the source. `materialize_due` leaves the record in place because the stored team names it.
6. Observe: `Status` is `DELETING` and `IdentitySourceParameters.IamIdentityCenter.ApprovalPortalUrl` is absent, and stays absent on every later read, although `list_identity_sources.rs:211-212` states the portal is "absent only while the source is still `CREATING`".
