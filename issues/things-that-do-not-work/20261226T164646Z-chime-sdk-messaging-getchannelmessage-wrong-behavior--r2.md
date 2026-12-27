Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 4388a68649d57224ad9d98485d7d6a18e4934fdf

# MAX_MESSAGES_PER_CHANNEL's doc says GetChannelMessage answers 404 for an evicted message, while the handler, the crate's own ABSENT_MESSAGE_REFUSAL rule and its own test all answer 403

_Filed: 2026-12-26T16:46:46Z_
_Operation: GetChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4388a68649d57224ad9d98485d7d6a18e4934fdf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs`'s `MAX_MESSAGES_PER_CHANNEL` documentation states the observable outcome of a retention eviction: that `GetChannelMessage` answers "its modelled 404" for a message the channel no longer holds. The crate does the opposite, deliberately and in three other places: the handler refuses such an id with the modelled `ForbiddenException` (403), the constant it refuses with (`ABSENT_MESSAGE_REFUSAL`) carries a doc that explicitly says a `MessageId` the channel holds nothing for is "refused as access" and that the modelled `NotFoundException` is reserved for `DescribeChannelBan` / `DescribeChannelModerator`, and the crate's own retention test asserts 403 for exactly the evicted message this sentence is about.

The statement is a leftover from before the 404 was changed to 403 (fixed issue 20261211T130215Z-chime-sdk-messaging-getchannelmessage-answers-404-notfoundexception-...). Nothing should go back to 404; the stale sentence is what is wrong, and it is the only place in the crate that tells a maintainer what a reader of an evicted message gets — so it is the one a maintainer is most likely to trust while reasoning about the retention cap.

## Evidence

The claim, in this crate's state module:

`services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:307-311`
```
/// message delete, so the Vec needs a bound of its own: past this many the OLDEST
/// message is dropped, together with the `message_idempotency` record that named it — so
/// that map can never outgrow the messages it points at. An evicted message is simply no
/// longer there: `GetChannelMessage` answers its modelled 404 for it.
pub const MAX_MESSAGES_PER_CHANNEL: usize = 1024;
```

The handler it names, which answers 403 and says the 404 is reserved elsewhere:

`services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/get_channel_message.rs:236-245`
```
                // about a message it was not shown, and the modelled `NotFoundException` is
                // kept for the sub-resources whose absence this service does report
                // (`DescribeChannelBan`, `DescribeChannelModerator`).
                forbidden(crate::state::ABSENT_MESSAGE_REFUSAL)
            })?;
```
(`fn forbidden` at `get_channel_message.rs:273-279` builds `ForbiddenException`.)

The same file's rule for that exact condition:

`services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2769-2777`
```
/// A message is one of the two sub-resources of a readable channel whose ABSENCE this service
/// does not disclose ([`ABSENT_MEMBERSHIP_REFUSAL`] is the other): where an app instance user
/// the channel does not hold as a moderator or a banned user is reported absent on the
/// modelled 404
/// ([`NOT_A_MODERATOR_MESSAGE`], [`NOT_BANNED_MESSAGE`]), a
/// `MessageId` the channel holds nothing for is refused as access, so a caller learns
/// nothing about a message it was not shown
pub const ABSENT_MESSAGE_REFUSAL: &str = INSUFFICIENT_ACCESS_MESSAGE;
```

Test coverage pinning the real answer at 403 for an evicted message:

`services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/channel_messaging.rs:1948-1953`
```
    let evicted = emulator.get_message(&channel, &first_message_id).await;
    assert_eq!(
        evicted.status, 403,
        "case the evicted message: GetChannelMessage must refuse a message the channel no longer holds, got {} {:?}",
        evicted.status, evicted.body
    );
```
(also `channel_messaging.rs:2029-2033` for the byte-budget eviction, same 403 assertion.)

## Steps to Reproduce

1. Open `src/state.rs` and read the doc comment on `MAX_MESSAGES_PER_CHANNEL` (lines 304-311): it states `GetChannelMessage` answers "its modelled 404" for an evicted message.
2. Open `src/ops/get_channel_message.rs` lines 231-245: the handler answers `forbidden(crate::state::ABSENT_MESSAGE_REFUSAL)` — the modelled `ForbiddenException`, HTTP 403 — and its comment says the `NotFoundException` is kept for `DescribeChannelBan` / `DescribeChannelModerator`.
3. Open `src/state.rs` lines 2764-2777: `ABSENT_MESSAGE_REFUSAL`'s own doc states a `MessageId` the channel holds nothing for "is refused as access", not as an absence.
4. Run the retention test `tests/all/channel_messaging.rs` (the `MAX_MESSAGES_PER_CHANNEL` case, line ~1893): it asserts the evicted message is answered 403, not 404.
