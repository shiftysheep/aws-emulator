Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# An expired channel is deleted on entry to every handler, so the documented "expired but not yet deleted" channel can never have its expiration settings updated

_Filed: 2026-12-17T12:54:55Z_
_Operation: PutChannelExpirationSettings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents that a channel whose expiration interval has elapsed is NOT gone the instant it falls due: it stays visible ("appear as active") until a background process removes it, and in the meantime a caller may call PutChannelExpirationSettings on it and the service honours the new settings. That is the one recovery path the operation's own documentation calls out.

This crate makes that state unreachable. Every handler of this service reaches the store through `crate::state::service_state`, and that function materialises the deletion of every channel whose interval has elapsed BEFORE handing the guard back, using `now >= due` as the test. `PutChannelExpirationSettings` calls `service_state` as its very first statement, so by the time its body runs the channel it was addressed to has already been removed from `store.channels` and WITHDRAWN in the shared Chime tag directory. `resolve_channel_mut` then fails and the put answers the modelled 403 ForbiddenException with the insufficient-access sentence — exactly as for a channel `DeleteChannel` took away.

So the "expired but not yet deleted" window has ZERO extent in this emulator: an expired channel never appears as active to any read, and no put can lengthen (or clear) an expired channel's settings to retain it, which is precisely the case the model states the service honours. The handler's own module header admits the gap in the same file that quotes the model sentence forty lines below it.

## Evidence

Side 1 — the model sentence, mirrored VERBATIM into the handler's own module doc (`smithy_query(query="doc", shape="PutChannelExpirationSettings")`):

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/put_channel_expiration_settings.rs:63-68
```
//! Sets the number of days before the channel is automatically deleted. A background
//! process deletes expired channels within 6 hours of expiration. Actual deletion times may
//! vary. Expired channels that have not yet been deleted appear as active, and you can
//! update their expiration settings. The system honors the new settings. The
//! x-amz-chime-bearer request header is mandatory. Use the ARN of the AppInstanceUser or
//! AppInstanceBot that makes the API call as the value in the header.
```

Side 2 — the same file's header admitting that the documented state cannot be reached:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/put_channel_expiration_settings.rs:19-23
```
//! keeps a channel the shorter one would have deleted. What it cannot do is bring one back:
//! the sweep runs whenever a request reaches the store, which is this emulator's choice of
//! "within 6 hours of expiration", so by the time this call is served a channel whose
//! interval had already elapsed is one the service no longer holds and the call is refused
//! for it, exactly as it is for a channel `DeleteChannel` took away.
```

The code that makes it unreachable — the ONE store entry every handler uses:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:3073-3081
```
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsChimesdkmessagingChimemessagingserviceState>> {
    let store = (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>)?;
    delete_expired_channels(engine, &store);
    Some(store)
}
```

The due test, with no grace at all — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state/channel_expiry.rs:80-82
```
    pub fn has_expired_at(&self, now: i64) -> bool {
        self.expires_at_millis().is_some_and(|due| now >= due)
    }
```
and the removal it drives — src/state/channel_expiry.rs:93-104 (`expire_due_channels`) plus src/state/channel_expiry.rs:130-132, which withdraws the ARN in the shared tag directory.

The put calls `service_state` first, so the sweep runs before its body:
src/ops/put_channel_expiration_settings.rs:180
```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
```
and then cannot resolve the channel it was addressed to:
src/ops/put_channel_expiration_settings.rs:208-210
```
        let channel = store
            .resolve_channel_mut(&input.channel_arn)
            .map_err(forbidden)?;
```
with `resolve_channel_mut` answering `INSUFFICIENT_ACCESS_MESSAGE` for an ARN the store no longer holds (src/state.rs:1004-1011) and `forbidden` raising the modelled 403 (src/ops/put_channel_expiration_settings.rs:275-281).

Test coverage: no existing test exercises a put against an ALREADY-expired channel. In tests/all/channel_expiry.rs:406-465 (`the_interval_in_force_is_the_one_the_latest_write_left`) the put at line 447 (`put_expiration_settings(&emulator, &channel_arn, wire.as_ref()).await`) always runs BEFORE the ageing at line 454 (`age_channel(&emulator, label, &channel_arn, *created_days_back, 0);`), so every row writes its settings while the channel is still inside its interval. tests/all/channel_expiry.rs:219-227 pins only the opposite side (`a_channel_is_deleted_once_its_configured_interval_has_elapsed`).

## Steps to Reproduce

1. Start the emulator and point a chime-sdk-messaging client at it (an app instance created through chime-sdk-identity, bearer = its creating AppInstanceUser).
2. POST /channels with that AppInstanceArn, Name="demo", ClientRequestToken="tok-1" and ExpirationSettings {ExpirationDays: 1, ExpirationCriterion: "CREATED_TIMESTAMP"} -> 201, note ChannelArn.
3. Put the channel past its due instant: let a day elapse, or age its stored created_millis the way tests/all/channel_expiry.rs:454 `age_channel` does.
4. GET /channels/{ChannelArn} (DescribeChannel). Expected per the model sentence quoted above: the expired channel still "appears as active" because the background deletion has not run yet. Actual: 403 ForbiddenException — `service_state` deleted it on entry.
5. PUT /channels/{ChannelArn}/expiration-settings with ExpirationSettings {ExpirationDays: 5475, ExpirationCriterion: "CREATED_TIMESTAMP"}. Expected per the model: 200 with the new settings honoured and the channel retained. Actual: 403 ForbiddenException — the channel was deleted before the handler body ran, so an expired channel's settings can never be updated.
