// SPDX-License-Identifier: CC0-1.0

//! The tagging operations resolve their one ARN member through ONE path.
//!
//! The rule under test: `ListTagsForResource`, `TagResource` and `UntagResource` carry one
//! `ResourceARN` / `ResourceArn` member that may name any resource this service holds, and
//! BOTH directions — the read that reports tags and the write that sets or removes them —
//! resolve that member by the same rule: the store's maps in one order, with a virtual
//! machine resolved only once the sync that discovered it has fallen due. So a tag write
//! reaches exactly the resources a tag read reports, at exactly the same instant.
//!
//! The table below spans that class rather than one recorded request: the rows differ in
//! the KIND the ARN names (gateway, hypervisor, virtual machine — every kind this store
//! holds), in whether the service reports a resource under the ARN at all (a machine whose
//! discovering sync has not fallen due, an ARN nothing was ever minted for), and in where
//! the reading clock sits relative to a machine's discovery instant (before it, exactly on
//! it, and after it).
//!
//! Nothing here waits for the clock: the instant a machine is reported from is the one the
//! store was handed when the machine was recorded, and the clock-gate cases read the store
//! at instants they choose, so no case depends on how fast the host runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::ops::types::Tag;
use backup_gateway::state::{is_reserved_tag_key, service_state, VirtualMachineInventory};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, persisted_client_tags, Reply, REGION,
};
use crate::hypervisor_property_mappings::import;

/// Far enough ahead that a machine dated by it is not reported during this test however
/// long the test takes, and far enough that a read "an hour past" it is still a read of a
/// machine the store holds.
const AN_HOUR: Duration = Duration::from_secs(3600);

async fn tag(router: &MultiServiceRouter, arn: &str, tags: &[(&str, &str)]) -> Reply {
    call(
        router,
        "TagResource",
        &json!({
            "ResourceARN": arn,
            "Tags": tags
                .iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect::<Vec<_>>(),
        }),
    )
    .await
}

async fn untag(router: &MultiServiceRouter, arn: &str, keys: &[&str]) -> Reply {
    call(
        router,
        "UntagResource",
        &json!({ "ResourceARN": arn, "TagKeys": keys }),
    )
    .await
}

async fn list_tags(router: &MultiServiceRouter, arn: &str) -> Reply {
    call(router, "ListTagsForResource", &json!({ "ResourceArn": arn })).await
}

fn tag_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// Record one machine of `hypervisor_arn`'s inventory, reported from `discovered`, and hand
/// back the ARN the store holds it under.
///
/// A machine reaches this service as part of the inventory a metadata sync of its
/// hypervisor reads — no operation of this model creates one — so the store's own
/// inventory channel is where a test that wants one puts it, exactly as the sibling suites
/// do.
pub(crate) fn record_machine(
    engine: &Arc<engine::InMemoryEngine>,
    hypervisor_arn: &str,
    path: &str,
    discovered: SystemTime,
) -> String {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    store
        .record_virtual_machine(
            REGION,
            hypervisor_arn,
            VirtualMachineInventory {
                name: path.to_string(),
                host_name: path.to_string(),
                path: format!("/inventory/{path}"),
                last_backup_date: None,
                vmware_tags: Vec::new(),
            },
            discovered,
        )
        .unwrap_or_else(|| panic!("the store must record a machine on {hypervisor_arn}"))
        .arn
}

/// The client tags the STORE holds for `arn` as a read AT `now` resolves it, or `None` when
/// that read resolves no resource at all — the reading half, asked at an instant the test
/// chooses.
fn stored_tags_at(
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
    now: SystemTime,
) -> Option<BTreeMap<String, String>> {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    store.resource_tags(arn, now).map(|(_, tags)| {
        tags.into_iter()
            .filter(|pair| !is_reserved_tag_key(&pair.key))
            .map(|pair| (pair.key, pair.value))
            .collect()
    })
}

/// One row of the kind table: the resource an ARN names, the tags written on it, the keys
/// removed again, and what it must be left carrying.
#[derive(Debug)]
struct KindRow {
    kind: &'static str,
    arn: String,
    written: &'static [(&'static str, &'static str)],
    removed: &'static [&'static str],
    left: &'static [(&'static str, &'static str)],
}

/// The whole round trip — read, write, read back, remove, read again — over every kind
/// this store holds: both halves resolve the ARN, so what the write reached is what the
/// read reports.
#[tokio::test]
async fn both_tagging_halves_resolve_every_kind_this_store_holds() {
    let engine = build_engine();
    let router = build_router(&engine);

    let hypervisor = import(&router, "hv-one-path", "192.0.2.40").await;
    let rows = [
        KindRow {
            kind: "gateway",
            arn: create(&router, "gw-one-path").await,
            written: &[("env", "gateway"), ("team", "core")],
            removed: &["env"],
            left: &[("team", "core")],
        },
        KindRow {
            kind: "hypervisor",
            arn: hypervisor.clone(),
            written: &[("env", "hypervisor"), ("team", "core")],
            removed: &["team"],
            left: &[("env", "hypervisor")],
        },
        KindRow {
            kind: "virtual machine",
            // Reported from the instant it was recorded, so it is part of its hypervisor's
            // inventory for every later reader without anything waiting for a clock.
            arn: record_machine(&engine, &hypervisor, "vm-one-path", SystemTime::now()),
            written: &[("env", "machine"), ("team", "core")],
            removed: &["env", "never-set"],
            left: &[("team", "core")],
        },
    ];

    for KindRow {
        kind,
        arn,
        written,
        removed,
        left,
    } in &rows
    {
        let case = format!("{kind} / tag round trip");

        let before = list_tags(&router, arn).await;
        assert_eq!(
            (before.status, before.str_at("/ResourceArn")),
            (200, Some(arn.as_str())),
            "case {case:?}: the read half must resolve this ARN and echo it, got {} {:?}",
            before.status,
            before.body
        );
        assert!(
            before.tags().is_empty(),
            "case {case:?}: a freshly seeded resource must carry no client tags, got {:?}",
            before.tags()
        );

        let set = tag(&router, arn, written).await;
        assert_eq!(
            (set.status, set.str_at("/ResourceARN")),
            (200, Some(arn.as_str())),
            "case {case:?}: the write half must resolve the same ARN the read half did, \
             got {} {:?}",
            set.status,
            set.body
        );

        let expected = tag_map(written);
        let listed = list_tags(&router, arn).await.tags();
        assert_eq!(
            listed, expected,
            "case {case:?}: the read half must report what the write half wrote \
             ({expected:?}), got {listed:?}"
        );
        let persisted = persisted_client_tags(&engine, arn);
        assert_eq!(
            persisted, expected,
            "case {case:?}: the STORE must hold {expected:?}, it holds {persisted:?}"
        );

        let dropped = untag(&router, arn, removed).await;
        assert_eq!(
            (dropped.status, dropped.str_at("/ResourceARN")),
            (200, Some(arn.as_str())),
            "case {case:?}: removing {removed:?} must resolve the same ARN, got {} {:?}",
            dropped.status,
            dropped.body
        );

        let remaining = tag_map(left);
        let after = list_tags(&router, arn).await.tags();
        assert_eq!(
            after, remaining,
            "case {case:?}: after removing {removed:?} the read half must report \
             {remaining:?}, got {after:?}"
        );
        let persisted_after = persisted_client_tags(&engine, arn);
        assert_eq!(
            persisted_after, remaining,
            "case {case:?}: after removing {removed:?} the STORE must hold {remaining:?}, \
             it holds {persisted_after:?}"
        );
    }
}

/// An ARN the service reports no resource under is refused by BOTH halves alike, and the
/// refused write writes nothing: the read that reports no resource and the write that
/// reaches none are the same resolution.
#[tokio::test]
async fn both_halves_refuse_the_same_arns() {
    let engine = build_engine();
    let router = build_router(&engine);

    let hypervisor = import(&router, "hv-one-path-pending", "192.0.2.41").await;
    let pending = record_machine(
        &engine,
        &hypervisor,
        "vm-one-path-pending",
        SystemTime::now() + AN_HOUR,
    );
    let never_minted = format!(
        "arn:aws:backup-gateway:{REGION}:{}:vm/vm-1111111111111111",
        engine::EMULATOR_ACCOUNT_ID
    );

    let rows = [
        (
            "a machine whose discovering sync has not fallen due",
            pending.clone(),
            true,
        ),
        ("a machine ARN nothing ever minted", never_minted, false),
    ];

    for (case, arn, stored) in &rows {
        for (operation, reply) in [
            ("ListTagsForResource", list_tags(&router, arn).await),
            ("TagResource", tag(&router, arn, &[("env", "test")]).await),
            ("UntagResource", untag(&router, arn, &["env"]).await),
        ] {
            assert_eq!(
                (
                    reply.status,
                    reply.code.as_deref(),
                    reply.str_at("/ErrorCode"),
                    reply.str_at("/Message"),
                ),
                (
                    400,
                    Some("ResourceNotFoundException"),
                    Some("VirtualMachineNotFound"),
                    Some("The virtual machine is not found."),
                ),
                "case {case:?}: {operation} must refuse this ARN 400 \
                 ResourceNotFoundException / VirtualMachineNotFound, got {} {:?}",
                reply.status,
                reply.body
            );
        }

        // The refused write reached no record: the machine the store holds but does not
        // report yet is untagged once the clock reaches it.
        let later = stored_tags_at(&engine, arn, SystemTime::now() + AN_HOUR * 2);
        assert_eq!(
            later.is_some(),
            *stored,
            "case {case:?}: the store must {} a record a later read resolves, it resolved \
             {later:?}",
            if *stored { "hold" } else { "hold no" }
        );
        if let Some(tags) = later {
            assert!(
                tags.is_empty(),
                "case {case:?}: a refused tag write must have written nothing, the record \
                 carries {tags:?}"
            );
        }
    }
}

/// One row of the clock table: where the reading clock sits relative to the instant the
/// sync that discovered a machine reports it from, and whether the machine is resolved
/// there.
#[derive(Debug, Clone, Copy)]
struct ClockRow {
    case: &'static str,
    /// Seconds from the discovery instant — negative before it, positive after.
    offset_secs: i64,
    resolved: bool,
}

/// The discovery instant is ONE boundary for both halves: a machine is resolved from it on,
/// and by the read and the write alike. Each row gets its own machine, so no row's write is
/// visible to another.
#[tokio::test]
async fn the_clock_gate_is_one_instant_for_both_halves() {
    const ROWS: &[ClockRow] = &[
        ClockRow {
            case: "an hour before the sync reports it",
            offset_secs: -3600,
            resolved: false,
        },
        ClockRow {
            case: "a second before the sync reports it",
            offset_secs: -1,
            resolved: false,
        },
        ClockRow {
            case: "at the instant the sync reports it",
            offset_secs: 0,
            resolved: true,
        },
        ClockRow {
            case: "a second after the sync reports it",
            offset_secs: 1,
            resolved: true,
        },
        ClockRow {
            case: "an hour after the sync reports it",
            offset_secs: 3600,
            resolved: true,
        },
    ];

    let engine = build_engine();
    let router = build_router(&engine);
    let hypervisor = import(&router, "hv-one-path-clock", "192.0.2.42").await;

    // Far enough ahead that every row's clock reading, the earliest one included, is a
    // deliberate instant this test chose and not whatever the host's clock reached.
    let discovered = SystemTime::now() + AN_HOUR * 3;

    for row in ROWS {
        let arn = record_machine(
            &engine,
            &hypervisor,
            &format!("vm-clock-{}", row.offset_secs),
            discovered,
        );
        let step = Duration::from_secs(row.offset_secs.unsigned_abs());
        let at = if row.offset_secs < 0 {
            discovered - step
        } else {
            discovered + step
        };

        let state = service_state(&*engine).expect("the in-memory engine must expose this state");
        let mut store = state.lock();

        let read = store.resource_tags(&arn, at);
        let written = store.merge_resource_tags(
            &arn,
            &[Tag {
                key: "env".to_string(),
                value: "test".to_string(),
            }],
            at,
        );
        assert_eq!(
            read.is_some(),
            written.is_some(),
            "case {:?}: the read half and the write half must resolve the same machine at \
             one instant, the read resolved {:?} and the write {:?}",
            row.case,
            read.is_some(),
            written.is_some()
        );
        assert_eq!(
            read.is_some(),
            row.resolved,
            "case {:?}: the machine must {} be resolved here, the read answered {read:?}",
            row.case,
            if row.resolved { "" } else { "not" }
        );

        let removed = store.remove_resource_tags(&arn, &["env".to_string()], at);
        assert_eq!(
            removed.is_some(),
            row.resolved,
            "case {:?}: removing a tag must resolve the machine exactly where reading it \
             does, it answered {removed:?}",
            row.case
        );

        // What each half did to the record, read back at an instant that resolves the
        // machine whatever the row did: a resolved row wrote the tag and then removed it, a
        // refused row never wrote at all.
        drop(store);
        let far_ahead = stored_tags_at(&engine, &arn, discovered + AN_HOUR * 2)
            .unwrap_or_else(|| panic!("case {:?}: the store must hold the machine", row.case));
        assert!(
            far_ahead.is_empty(),
            "case {:?}: the record must carry no tags here, it carries {far_ahead:?}",
            row.case
        );
    }
}
