// SPDX-License-Identifier: CC0-1.0

//! WHO holds an AWS IoT thing a wireless device is bound to, and for HOW LONG — across the two
//! services that own the two halves of the binding.
//!
//! `iotwireless:AssociateWirelessDeviceWithThing` binds a wireless device to a record of the
//! AWS IoT control plane, so the binding is a fact about a resource this service does not own.
//! Two consequences, which these rows pin:
//!
//! **A thing is held by AT MOST ONE wireless device.** A thing one device already holds is
//! refused to a second one with 409 `ConflictException` — nothing is written, both devices
//! report what they reported before, and the thing keeps resolving to the device that holds it
//! — until the holder releases it, after which the identical call is served.
//!
//! **A binding holds for only as long as the owning plane holds the thing RECORD it was written
//! against.** Once that plane stops holding it — the thing deleted, or deleted and created
//! again, which is another record of the same name — the binding is released: the device
//! reports no `ThingArn`/`ThingName`, a lookup by that thing's name resolves no device, and the
//! device takes another thing at once.
//!
//! Only an assembly with the AWS IoT control plane mounted beside this service can ANSWER what
//! that plane holds, so only there can either rule be observed; the two-service assembly, the
//! signed call and the parsed answer are shared from
//! `iot_registry_device_thing_association` rather than copied, because the suites of
//! `tests/all` are modules of ONE test target.

use crate::iot_registry_device_thing_association::{thing_arn, Answer, Emulator};

/// The sentences AWS answers each refusal with, written here as the literals AWS answers rather
/// than read from the implementation, so a wording that drifts away from one fails this suite.
const THING_ATTACHED_TO_OTHER_DEVICE: &str = "ThingName was attached to other WirelessDevice";
const DEVICE_ALREADY_ASSOCIATED: &str = "Wireless device already associated with another IoT \
     thing, please call disassociate before retrying";
const DEVICE_RECORD_NOT_FOUND: &str = "WirelessDevice record not found";

/// The sentence a lookup addressed by the name of a thing that plane holds nothing under is
/// refused with: the fixed text around the name the request addressed.
fn record_not_found(thing_name: &str) -> String {
    format!("Record for {thing_name} not found")
}

/// `ThingName`'s modelled bound in the AWS IoT family (len 1..128), the longest name a thing can
/// be created under and so the longest a `ThingArn` can spell.
/// Source: `smithy_query(query="operation", operation="CreateThing")` — `thingName`,
/// `length 1..128`, `pattern ^[a-zA-Z0-9:_-]+$`.
const MAX_THING_NAME_CHARS: usize = 128;

/// Create the thing `name` in the plane that owns thing records.
async fn create_thing(emulator: &Emulator, case: &str, name: &str) {
    let created = emulator.create_thing(name).await;
    assert_eq!(
        created.status, 200,
        "setup {case:?}: CreateThing({name}) must answer 200, got {} {:?}",
        created.status, created.body
    );
}

/// Delete the thing `name` from the plane that owns thing records.
async fn delete_thing(emulator: &Emulator, case: &str, name: &str) {
    let deleted = emulator.delete_thing(name).await;
    assert_eq!(
        deleted.status, 200,
        "setup {case:?}: DeleteThing({name}) must answer 200, got {} {:?}",
        deleted.status, deleted.body
    );
}

/// Bind `device_id` to the thing `name`, which must be served.
async fn must_associate(emulator: &Emulator, case: &str, device_id: &str, name: &str) {
    let answered = emulator.associate(device_id, &thing_arn(name)).await;
    assert_eq!(
        answered.status, 204,
        "setup {case:?}: binding {device_id} to {name} must answer 204, got {} {:?}",
        answered.status, answered.body
    );
}

/// Assert the whole refusal of one call: the status, the error class and the sentence.
fn assert_refused(answered: &Answer, case: &str, status: u16, message: &str) {
    assert_eq!(
        answered.status, status,
        "case {case:?}: expected HTTP {status}, got {} {:?}",
        answered.status, answered.body
    );
    let expected_code = if status == 409 {
        "ConflictException"
    } else {
        "ResourceNotFoundException"
    };
    assert_eq!(
        answered.error_code, expected_code,
        "case {case:?}: expected {expected_code}, got {:?}",
        answered.error_code
    );
    assert_eq!(
        answered.text("/Message"),
        message,
        "case {case:?}: expected {message:?}, got {:?}",
        answered.body
    );
}

/// Assert what `GetWirelessDevice(WirelessDeviceId)` reports for the thing `device_id` carries:
/// the name, or nothing at all.
async fn assert_reports_thing(emulator: &Emulator, case: &str, device_id: &str, name: Option<&str>) {
    let read = emulator.read_device("WirelessDeviceId", device_id).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetWirelessDevice({device_id}) must answer 200, got {} {:?}",
        read.status, read.body
    );
    match name {
        Some(name) => assert_eq!(
            (read.text("/ThingArn"), read.text("/ThingName")),
            (thing_arn(name), name.to_string()),
            "case {case:?}: expected the device to report the thing {name:?}, got {:?}",
            read.body
        ),
        None => assert!(
            !read.carries("/ThingArn") && !read.carries("/ThingName"),
            "case {case:?}: expected the device to report no thing, got {:?}",
            read.body
        ),
    }
}

/// One row of the single-holder table: the thing the first device takes, and whether the second
/// device already carries a thing of its own when it asks for it.
struct HolderRow {
    case: &'static str,
    thing: String,
    rivals_own: Option<&'static str>,
    /// The sentence the second device's request is refused with — its OWN binding is weighed
    /// before the holder of the thing it asks for, so a device that carries one is told about
    /// that first.
    expected_message: &'static str,
}

/// RULE: a thing one wireless device holds cannot be taken by another — the second request is
/// refused 409 and writes nothing — and the holder releasing it is what frees it.
#[tokio::test]
async fn a_thing_one_device_holds_is_refused_to_another() {
    let emulator = Emulator::new();
    let destination = "SingleHolderDest";
    let created = emulator.create_destination(destination).await;
    assert_eq!(
        created.status, 201,
        "setup: CreateDestination must answer 201, got {} {:?}",
        created.status, created.body
    );

    // The rows differ along what the rule generalises over: the FORM of the thing's name (every
    // form the IoT family's `ThingName` admits, including the one at its published bound) and
    // the state the second device is in when it asks — carrying nothing, or carrying a thing of
    // its own.
    let rows = vec![
        HolderRow {
            case: "a plain name, the rival carrying nothing",
            thing: "held-sensor".to_string(),
            rivals_own: None,
            expected_message: THING_ATTACHED_TO_OTHER_DEVICE,
        },
        HolderRow {
            case: "a name carrying the admitted punctuation",
            thing: "held_eu-1:a".to_string(),
            rivals_own: None,
            expected_message: THING_ATTACHED_TO_OTHER_DEVICE,
        },
        HolderRow {
            case: "a name of digits alone",
            thing: "90210".to_string(),
            rivals_own: None,
            expected_message: THING_ATTACHED_TO_OTHER_DEVICE,
        },
        HolderRow {
            case: "a name at the published bound",
            thing: "h".repeat(MAX_THING_NAME_CHARS),
            rivals_own: None,
            expected_message: THING_ATTACHED_TO_OTHER_DEVICE,
        },
        HolderRow {
            case: "the rival already carrying a thing of its own",
            thing: "contested-sensor".to_string(),
            rivals_own: Some("rivals-own-sensor"),
            expected_message: DEVICE_ALREADY_ASSOCIATED,
        },
    ];

    for row in rows {
        let case = row.case;
        let holder = emulator.create_device(destination).await;
        let rival = emulator.create_device(destination).await;
        create_thing(&emulator, case, &row.thing).await;
        must_associate(&emulator, case, &holder, &row.thing).await;
        if let Some(own) = row.rivals_own {
            create_thing(&emulator, case, own).await;
            must_associate(&emulator, case, &rival, own).await;
        }

        let answered = emulator.associate(&rival, &thing_arn(&row.thing)).await;
        assert_refused(&answered, case, 409, row.expected_message);

        // The refusal wrote nothing: both devices report what they reported before, and the
        // thing still resolves to the device that holds it.
        assert_reports_thing(&emulator, case, &holder, Some(&row.thing)).await;
        assert_reports_thing(&emulator, case, &rival, row.rivals_own).await;
        let by_thing = emulator.read_device("ThingName", &row.thing).await;
        assert_eq!(
            (by_thing.status, by_thing.text("/Id")),
            (200, holder.clone()),
            "case {case:?}: the thing must still resolve to its holder, got {} {:?}",
            by_thing.status,
            by_thing.body
        );

        // Releasing the binding that is held is what frees the thing: the identical call is then
        // served, and the thing resolves to the device that took it.
        if row.rivals_own.is_some() {
            let released = emulator.disassociate(&rival).await;
            assert_eq!(
                released.status, 204,
                "case {case:?}: the rival releasing its own thing expected 204, got {} {:?}",
                released.status, released.body
            );
        }
        let released = emulator.disassociate(&holder).await;
        assert_eq!(
            released.status, 204,
            "case {case:?}: the holder releasing the thing expected 204, got {} {:?}",
            released.status, released.body
        );
        let answered = emulator.associate(&rival, &thing_arn(&row.thing)).await;
        assert_eq!(
            answered.status, 204,
            "case {case:?}: the released thing must be taken, got {} {:?}",
            answered.status, answered.body
        );
        assert_reports_thing(&emulator, case, &rival, Some(&row.thing)).await;
        assert_reports_thing(&emulator, case, &holder, None).await;
        let by_thing = emulator.read_device("ThingName", &row.thing).await;
        assert_eq!(
            (by_thing.status, by_thing.text("/Id")),
            (200, rival.clone()),
            "case {case:?}: the thing must resolve to the device that took it, got {} {:?}",
            by_thing.status,
            by_thing.body
        );
    }
}

/// RULE: the binding lasts exactly as long as the plane that owns the thing holds it — a deleted
/// thing releases it, a thing still held keeps it.
#[tokio::test]
async fn deleting_the_thing_releases_the_devices_binding() {
    let emulator = Emulator::new();
    let destination = "ReleasedByDeleteDest";
    let created = emulator.create_destination(destination).await;
    assert_eq!(
        created.status, 201,
        "setup: CreateDestination must answer 201, got {} {:?}",
        created.status, created.body
    );

    // A `ThingName` lookup is answered about the THING RECORD: a name that plane never held
    // addresses no record at all, which is the same answer as one it has stopped holding.
    let never = "never-created-sensor";
    let answered = emulator.read_device("ThingName", never).await;
    assert_refused(
        &answered,
        "a thing name the registry never held",
        404,
        &record_not_found(never),
    );

    // The rows differ along the FORM of the thing's name and along whether that plane still
    // holds the thing when the device is read — the last row being the control, where nothing
    // was deleted and the binding must stand.
    let rows: Vec<(&str, String, bool)> = vec![
        ("a plain name, deleted", "freed-sensor".to_string(), true),
        (
            "a name carrying the admitted punctuation, deleted",
            "freed_eu-1:a".to_string(),
            true,
        ),
        (
            "a name at the published bound, deleted",
            "f".repeat(MAX_THING_NAME_CHARS),
            true,
        ),
        ("a thing still held", "kept-sensor".to_string(), false),
    ];

    for (case, thing, deleted) in rows {
        let device = emulator.create_device(destination).await;
        create_thing(&emulator, case, &thing).await;
        must_associate(&emulator, case, &device, &thing).await;
        assert_reports_thing(&emulator, case, &device, Some(&thing)).await;
        if deleted {
            delete_thing(&emulator, case, &thing).await;
        }

        // What the device reports, and what its thing's name resolves to.
        assert_reports_thing(
            &emulator,
            case,
            &device,
            if deleted { None } else { Some(&thing) },
        )
        .await;
        let by_thing = emulator.read_device("ThingName", &thing).await;
        if deleted {
            assert_refused(&by_thing, case, 404, &record_not_found(&thing));
        } else {
            assert_eq!(
                (by_thing.status, by_thing.text("/Id")),
                (200, device.clone()),
                "case {case:?}: a thing still held must resolve to its device, got {} {:?}",
                by_thing.status,
                by_thing.body
            );
        }

        // A released device takes another thing at once; one whose thing is still held must
        // release it first.
        let successor = format!("{thing}-successor");
        let successor = &successor[successor.len().saturating_sub(MAX_THING_NAME_CHARS)..];
        create_thing(&emulator, case, successor).await;
        let answered = emulator.associate(&device, &thing_arn(successor)).await;
        if deleted {
            assert_eq!(
                answered.status, 204,
                "case {case:?}: a device whose thing is gone must take another, got {} {:?}",
                answered.status, answered.body
            );
            assert_reports_thing(&emulator, case, &device, Some(successor)).await;
        } else {
            assert_refused(&answered, case, 409, DEVICE_ALREADY_ASSOCIATED);
            assert_reports_thing(&emulator, case, &device, Some(&thing)).await;
        }
    }
}

/// RULE: the binding names one RECORD of that plane, not a name — a thing deleted and created
/// again under the same name is another record, so the released binding stays released and the
/// new thing is free for any device.
#[tokio::test]
async fn a_thing_created_again_is_another_record() {
    let emulator = Emulator::new();
    let destination = "RecreatedThingDest";
    let created = emulator.create_destination(destination).await;
    assert_eq!(
        created.status, 201,
        "setup: CreateDestination must answer 201, got {} {:?}",
        created.status, created.body
    );

    let case = "a thing deleted and created again under the same name";
    let thing = "reborn-sensor";
    let bound = emulator.create_device(destination).await;
    let next = emulator.create_device(destination).await;
    create_thing(&emulator, case, thing).await;
    must_associate(&emulator, case, &bound, thing).await;

    delete_thing(&emulator, case, thing).await;
    create_thing(&emulator, case, thing).await;

    // The thing of that name exists again, so the name resolves — but it resolves to no device:
    // the binding was written against the record that was deleted.
    assert_reports_thing(&emulator, case, &bound, None).await;
    let by_thing = emulator.read_device("ThingName", thing).await;
    assert_refused(&by_thing, case, 404, DEVICE_RECORD_NOT_FOUND);

    // So the new thing is free: another device takes it, and then holds it against the first.
    let answered = emulator.associate(&next, &thing_arn(thing)).await;
    assert_eq!(
        answered.status, 204,
        "case {case:?}: the thing created again must be free to take, got {} {:?}",
        answered.status, answered.body
    );
    assert_reports_thing(&emulator, case, &next, Some(thing)).await;
    let by_thing = emulator.read_device("ThingName", thing).await;
    assert_eq!(
        (by_thing.status, by_thing.text("/Id")),
        (200, next.clone()),
        "case {case:?}: the thing must resolve to the device that took it, got {} {:?}",
        by_thing.status,
        by_thing.body
    );
    let answered = emulator.associate(&bound, &thing_arn(thing)).await;
    assert_refused(&answered, case, 409, THING_ATTACHED_TO_OTHER_DEVICE);
}
