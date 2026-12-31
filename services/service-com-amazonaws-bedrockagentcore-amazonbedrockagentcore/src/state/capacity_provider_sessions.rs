// SPDX-License-Identifier: CC0-1.0

//! The SESSIONS a capacity provider is running, and the managed compute each one runs on.
//!
//! An agent runtime whose version names a capacity provider
//! (`AgentRuntimeVersion$capacityProviderConfiguration`) does not run its sessions on compute
//! AgentCore keeps out of sight: an AgentCore Instances provider runs each runtime session on
//! one Amazon EC2 instance of the ACCOUNT's own, launched in the provider's own subnet and
//! security groups when the session is first invoked and terminated when the session is
//! deleted. So an invocation that establishes a session on such a runtime provisions that
//! instance ([`provision_capacity_provider_session`]) and
//! `DeleteCapacityProviderSession` deprovisions it again
//! ([`deprovision_capacity_provider_session`]), and a caller can see, tag and terminate the
//! compute it is being billed for.
//!
//! The instance itself is NOT a record of this plane: it is written into Amazon EC2's own
//! store by the component that owns capacity providers
//! ([`control_plane::state::launch_capacity_provider_session_instance`]), so
//! `DescribeInstances` answers for it and the id this plane holds names an instance that
//! service really has. What this plane holds is the SESSION: which provider it belongs to,
//! which runtime established it, the host its instance is reached at and the status the
//! session reports.
//!
//! LOCKING. The component that owns capacity providers is read and written FIRST and its lock
//! released before this plane's own store is taken, which is the order every reader of that
//! store keeps ([`crate::ops::stop_runtime_session`]).

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

use super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState;

/// `CapacityProviderSessionStatus`'s `Active`: the session is running and its compute is
/// serving it (source: [`crate::ops::types::CAPACITY_PROVIDER_SESSION_STATUS_VALUES`], from
/// `smithy_query(query="shape", shape="CapacityProviderSessionStatus")`).
pub const CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE: &str = "Active";

/// `CapacityProviderSessionStatus`'s `Deprovisioning`: the session's delete has been accepted
/// and the compute it ran on is being given up, which is the status
/// `DeleteCapacityProviderSession` answers with.
pub const CAPACITY_PROVIDER_SESSION_STATUS_DEPROVISIONING: &str = "Deprovisioning";

/// The variable the runtime puts the session HOST's own name in, which is what a program of
/// that session reads its hostname from (`socket.gethostname()`, "a string containing the
/// hostname of the machine where the Python interpreter is currently executing").
///
/// The name every runtime of this workspace states a host it runs a program on under — the
/// one an Amazon ECS container and an Amazon EKS pod carry their own host name in
/// (`::service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::HOSTNAME_VARIABLE`)
/// — so a program reads one name whichever way it asks.
pub const SESSION_HOSTNAME_VARIABLE: &str = "HOSTNAME";

/// The most capacity provider sessions this emulator retains at once.
///
/// An EMULATOR ceiling, not an AWS quota: each invocation of a capacity-provider-backed
/// runtime under a fresh session id appends one record (and one EC2 instance), so the least
/// recently written record gives way once the store passes this.
pub const MAX_CAPACITY_PROVIDER_SESSIONS: usize = 64;

/// How AWS words the `ResourceNotFoundException` a capacity provider session call gets when
/// the `sessionId` it names is not a session of that provider.
///
/// Fixed text around the one variable part, which is the `sessionId` from the request, taken
/// verbatim: a session that was never started and one that is already gone are the same
/// answer, AWS telling a caller neither which it was.
pub fn capacity_provider_session_not_found(session_id: &str) -> String {
    format!("CapacityProviderSession not found: {session_id}")
}

/// One session of one capacity provider, as the invocation that established it left it.
#[derive(Debug, Clone)]
pub struct CapacityProviderSessionRecord {
    /// The `capacityProviderId` of the provider running the session.
    pub capacity_provider_id: String,
    /// That provider's own ARN, as the component that owns it minted it — the ARN a delete of
    /// this session reports.
    pub capacity_provider_arn: String,
    /// The `runtimeSessionId` the session is addressed by, which is also the `sessionId` a
    /// delete of it names.
    pub session_id: String,
    /// The `agentRuntimeId` of the runtime whose invocation established the session.
    pub agent_runtime_id: String,
    /// The managed EC2 instance the session runs on, as Amazon EC2 minted it.
    pub instance_id: String,
    /// The PERSISTENT VOLUMES provisioned for this session, as Amazon EBS minted them: the
    /// logical name of each capacity provider volume the runtime's version mounts, to the
    /// `vol-` id of the volume created for it.
    ///
    /// Held against the NAME rather than in the order the deployment lists them, so a volume
    /// this account could not provision leaves that name with no volume rather than shifting
    /// the one beside it onto the wrong mount.
    ///
    /// They "survive instance termination" and "persist until you delete the session"
    /// (`smithy_query query="shape" shape="EbsVolumeConfiguration"` on the control plane's
    /// model), so they are held with the SESSION and given up when its delete is accepted
    /// ([`deprovision_capacity_provider_session`]).
    pub volumes: BTreeMap<String, String>,
    /// "The private DNS hostname name assigned to the instance" (`Instance$PrivateDnsName`),
    /// which is the host the session's own processes report as the machine they run on.
    pub private_dns_name: String,
    /// The status the session reports: [`CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE`] until a
    /// delete is accepted for it, and [`CAPACITY_PROVIDER_SESSION_STATUS_DEPROVISIONING`]
    /// from then on.
    pub status: &'static str,
    /// When the invocation that established the session arrived.
    pub started_at: SystemTime,
    /// When the record was last written, which the eviction order is taken from.
    pub written_at: SystemTime,
}

impl CapacityProviderSessionRecord {
    /// Whether this session still has compute of its own: a session whose delete has been
    /// accepted is giving its instance up, so nothing is provisioned for it again under the
    /// same id.
    pub fn is_live(&self) -> bool {
        self.status == CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE
    }
}

/// WHICH session an invocation or a delete addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityProviderSessionTarget<'a> {
    /// The Region the request was made in.
    pub region: &'a str,
    /// The capacity provider the runtime's version names.
    pub capacity_provider_id: &'a str,
    /// The runtime whose invocation established the session.
    pub agent_runtime_id: &'a str,
    /// The `runtimeSessionId` the invocation ran under.
    pub runtime_session_id: &'a str,
    /// The logical names of the capacity provider VOLUMES the runtime's version mounts
    /// ([`super::DeployedAgent::capacity_provider_volumes`]), in the order the deployment
    /// lists them: the session's first invocation provisions one persistent volume of the
    /// account's own per entry.
    pub volume_names: &'a [String],
}

/// WHAT a session of a capacity provider was provisioned: the host its invocations run on and
/// the persistent storage they work over.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProvisionedSession {
    /// "The private DNS hostname name assigned to the instance" (`Instance$PrivateDnsName`) of
    /// the managed instance the session runs on, which is the host its own processes report.
    pub host: String,
    /// The PERSISTENT VOLUMES the session mounts, as `(volume name, size in bytes)` read off
    /// the volumes Amazon EBS really holds — so what a filesystem reading inside the agent
    /// reports and what `DescribeVolumes` answers cannot disagree.
    pub volumes: Vec<(String, u64)>,
}

/// Provision the compute and the storage one runtime session of a capacity provider runs on,
/// and answer what it was provisioned ([`ProvisionedSession`]).
///
/// The FIRST invocation of a session on a capacity-provider-backed runtime is what launches
/// that instance and creates the persistent volumes its version mounts; every later invocation
/// of the same session runs on the one it already has, so a session has exactly one live
/// instance and one set of volumes however many times it is invoked. Both are written by the
/// component that owns capacity providers, into Amazon EC2's own store.
///
/// `None` when nothing was provisioned — the provider's configuration names no subnet this
/// account holds, or a store could not be read — in which case the invocation runs on no
/// named host rather than reporting one nothing stands behind.
pub fn provision_capacity_provider_session<Eng: Send + Sync + 'static>(
    engine: &Eng,
    session: &CapacityProviderSessionTarget<'_>,
) -> Option<ProvisionedSession> {
    let state = super::service_state(engine)?;
    // The session's own instance, where it already has one: a second invocation of one session
    // launches nothing and creates no second volume, and works over the storage the first one
    // created. The guard is given up before the sizes are read, because reading them re-enters
    // the component that owns capacity providers (see the module docs' lock order).
    {
        let store = state.lock();
        if let Some(host) = live_session_host(&store, session) {
            let held = live_session_volumes(&store, session);
            drop(store);
            return Some(ProvisionedSession {
                host,
                volumes: held_volumes(engine, &held),
            });
        }
    }
    // The provider's ARN, read off the component that OWNS it, so the delete of this session
    // reports the ARN that service minted rather than one composed here. A provider this
    // account no longer holds runs no session, so nothing is launched for one.
    let capacity_provider_arn = {
        let control = control_plane::state::service_state(engine)?;
        let store = control.lock();
        store
            .capacity_providers
            .get(session.capacity_provider_id)?
            .capacity_provider_arn
            .clone()
    };
    let launched = control_plane::state::launch_capacity_provider_session_instance(
        engine,
        &control_plane::state::SessionInstanceLaunch {
            region: session.region,
            capacity_provider_id: session.capacity_provider_id,
            runtime_session_id: session.runtime_session_id,
        },
    )?;
    let now = SystemTime::now();
    // The PERSISTENT VOLUMES of the session, created once its host exists: each capacity
    // provider volume the runtime's version mounts is one Amazon EBS volume of the account's
    // own, attached to that host — "the service creates persistent volumes when a session first
    // launches" — so an agent that writes under its mount point writes to storage the account
    // really holds and can describe. Each is held against the NAME it was created for, so a
    // volume the account could not provision leaves that name with no volume rather than
    // shifting the one beside it.
    let provisioned: BTreeMap<String, String> = session
        .volume_names
        .iter()
        .enumerate()
        .filter_map(|(index, volume_name)| {
            control_plane::state::provision_capacity_provider_session_volume(
                engine,
                &control_plane::state::SessionVolumeLaunch {
                    region: session.region,
                    capacity_provider_id: session.capacity_provider_id,
                    runtime_session_id: session.runtime_session_id,
                    volume_name,
                    instance_id: &launched.instance_id,
                    index,
                },
            )
            .map(|volume_id| (volume_name.clone(), volume_id))
        })
        .collect();
    // What those volumes ARE, read off the component that owns them BEFORE this plane's own
    // store is taken: the lock order this module keeps is that plane first, this plane second.
    let volumes = held_volumes(engine, &provisioned);
    let mut store = state.lock();
    // Another invocation of the SAME session may have provisioned it while this one was
    // launching: one session has one instance, so that one stands and the instance this call
    // launched is given straight back rather than left running beside it.
    if let Some(host) = live_session_host(&store, session) {
        let held = live_session_volumes(&store, session);
        drop(store);
        control_plane::state::terminate_capacity_provider_session_instance(
            engine,
            &launched.instance_id,
        );
        for volume_id in provisioned.values() {
            control_plane::state::release_capacity_provider_session_volume(engine, volume_id);
        }
        return Some(ProvisionedSession {
            host,
            volumes: held_volumes(engine, &held),
        });
    }
    let host = launched.private_dns_name.clone();
    store.insert_capacity_provider_session(CapacityProviderSessionRecord {
        capacity_provider_id: session.capacity_provider_id.to_string(),
        capacity_provider_arn,
        session_id: session.runtime_session_id.to_string(),
        agent_runtime_id: session.agent_runtime_id.to_string(),
        instance_id: launched.instance_id,
        volumes: provisioned,
        private_dns_name: launched.private_dns_name,
        status: CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE,
        started_at: now,
        written_at: now,
    });
    Some(ProvisionedSession { host, volumes })
}

/// The host a LIVE session of `session`'s provider is already running on, if it has one.
fn live_session_host(
    store: &ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState,
    session: &CapacityProviderSessionTarget<'_>,
) -> Option<String> {
    store
        .capacity_provider_session(session.capacity_provider_id, session.runtime_session_id)
        .filter(|record| record.is_live())
        .map(|record| record.private_dns_name.clone())
}

/// The persistent volumes a LIVE session of `session`'s provider already holds, as the record
/// holds them: the volume name the runtime mounts, to the `vol-` id Amazon EBS minted for it.
fn live_session_volumes(
    store: &ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState,
    session: &CapacityProviderSessionTarget<'_>,
) -> BTreeMap<String, String> {
    store
        .capacity_provider_session(session.capacity_provider_id, session.runtime_session_id)
        .filter(|record| record.is_live())
        .map(|record| record.volumes.clone())
        .unwrap_or_default()
}

/// The persistent volumes `provisioned` holds, as `(volume name, size in bytes)`: the size each
/// one reports is read off the volume Amazon EBS really holds, so a volume that service no
/// longer holds is reported as no volume of the session at all.
///
/// Called with NO lock of this plane held: it reads the component that owns the volumes, which
/// is taken before this plane's own store (see the module docs' lock order).
fn held_volumes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    provisioned: &BTreeMap<String, String>,
) -> Vec<(String, u64)> {
    provisioned
        .iter()
        .filter_map(|(volume_name, volume_id)| {
            control_plane::state::capacity_provider_session_volume_bytes(engine, volume_id)
                .map(|size_bytes| (volume_name.clone(), size_bytes))
        })
        .collect()
}

/// What a delete of a capacity provider session came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionDeprovisioned {
    /// The session was deprovisioned (or already is): the provider's ARN and the status the
    /// session reports from now on.
    Accepted {
        capacity_provider_arn: String,
        status: &'static str,
    },
    /// This provider is running no session under that id, which is what
    /// [`capacity_provider_session_not_found`] words.
    NoSuchSession,
    /// This plane's own store could not be reached at all: a modelled server error rather than
    /// a statement about the session.
    StoreUnavailable,
}

/// Accept the delete of the session `session_id` of the capacity provider
/// `capacity_provider_id`: the session reports
/// [`CAPACITY_PROVIDER_SESSION_STATUS_DEPROVISIONING`] from now on and the instance it ran on
/// is terminated in Amazon EC2's own store.
///
/// IDEMPOTENT, as the operation that takes it is (`smithy_query
/// operation=DeleteCapacityProviderSession` reports `idempotent: true`): a session already
/// being deprovisioned answers the same status again and its instance is not terminated twice.
/// The RECORD is kept, so a repeat of the delete is answered rather than refused as a session
/// the provider never had.
pub fn deprovision_capacity_provider_session<Eng: Send + Sync + 'static>(
    engine: &Eng,
    capacity_provider_id: &str,
    session_id: &str,
) -> SessionDeprovisioned {
    let Some(state) = super::service_state(engine) else {
        return SessionDeprovisioned::StoreUnavailable;
    };
    let now = SystemTime::now();
    let (capacity_provider_arn, terminate) = {
        let mut store = state.lock();
        let Some(record) =
            store.capacity_provider_session_mut(capacity_provider_id, session_id)
        else {
            return SessionDeprovisioned::NoSuchSession;
        };
        // The instance and the volumes are given up once: a session already deprovisioning has
        // already had its compute terminated and its storage released, so the repeat reports
        // the status and moves nothing.
        let terminate = record
            .is_live()
            .then(|| (record.instance_id.clone(), record.volumes.clone()));
        if terminate.is_some() {
            record.status = CAPACITY_PROVIDER_SESSION_STATUS_DEPROVISIONING;
            record.written_at = now;
        }
        (record.capacity_provider_arn.clone(), terminate)
    };
    if let Some((instance_id, volumes)) = terminate {
        control_plane::state::terminate_capacity_provider_session_instance(engine, &instance_id);
        // The volumes outlive the host but not the session: "the volumes persist until you
        // delete the session", and this delete is that.
        for volume_id in volumes.values() {
            control_plane::state::release_capacity_provider_session_volume(engine, volume_id);
        }
    }
    SessionDeprovisioned::Accepted {
        capacity_provider_arn,
        status: CAPACITY_PROVIDER_SESSION_STATUS_DEPROVISIONING,
    }
}

/// The key one capacity provider session is held under: the provider running it and the
/// session id it was invoked with, so two providers' sessions cannot collide on one id.
fn session_key(capacity_provider_id: &str, session_id: &str) -> String {
    format!("{capacity_provider_id}/{session_id}")
}

impl ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState {
    /// Record a provisioned capacity provider session, evicting the least recently written
    /// record once the store passes [`MAX_CAPACITY_PROVIDER_SESSIONS`].
    pub fn insert_capacity_provider_session(&mut self, session: CapacityProviderSessionRecord) {
        let key = session_key(&session.capacity_provider_id, &session.session_id);
        self.capacity_provider_sessions.insert(key, session);
        while self.capacity_provider_sessions.len() > MAX_CAPACITY_PROVIDER_SESSIONS {
            let Some(oldest) = self
                .capacity_provider_sessions
                .iter()
                .min_by(|left, right| {
                    (left.1.written_at, left.0.as_str())
                        .cmp(&(right.1.written_at, right.0.as_str()))
                })
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.capacity_provider_sessions.remove(&oldest);
        }
    }

    /// The session `session_id` of the capacity provider `capacity_provider_id`, however it
    /// ended.
    pub fn capacity_provider_session(
        &self,
        capacity_provider_id: &str,
        session_id: &str,
    ) -> Option<&CapacityProviderSessionRecord> {
        self.capacity_provider_sessions
            .get(&session_key(capacity_provider_id, session_id))
    }

    /// The same session, to be written by the delete that deprovisions it.
    pub fn capacity_provider_session_mut(
        &mut self,
        capacity_provider_id: &str,
        session_id: &str,
    ) -> Option<&mut CapacityProviderSessionRecord> {
        self.capacity_provider_sessions
            .get_mut(&session_key(capacity_provider_id, session_id))
    }
}

/// Every capacity provider session this plane holds, keyed by [`session_key`].
pub type CapacityProviderSessions = BTreeMap<String, CapacityProviderSessionRecord>;

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal names the `sessionId` the request carried, verbatim, and nothing
    /// else of the request.
    #[test]
    fn the_refusal_names_the_session_the_request_carried() {
        // (case, the `sessionId` the request carried)
        for (case, session_id) in [
            ("a session id a caller chose", "my-session-1"),
            ("a minted runtime session id", &super::super::mint_runtime_session_id(3)),
            ("the longest id the shape admits", &"a".repeat(100)),
        ] {
            let stated = capacity_provider_session_not_found(session_id);
            let expected = format!("CapacityProviderSession not found: {session_id}");
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a session is addressed by the provider running it and the id it was invoked
    /// with, so one id under two providers is two sessions.
    #[test]
    fn a_session_is_addressed_by_its_provider_and_its_id() {
        let mut store = ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::default();
        let at = SystemTime::now();
        for provider in ["left-0a1b2c3d4e", "right-5f6a7b8c9d"] {
            store.insert_capacity_provider_session(CapacityProviderSessionRecord {
                capacity_provider_id: provider.to_string(),
                capacity_provider_arn: format!("arn:aws:bedrock-agentcore:us-east-1:000000000000:capacity-provider/{provider}"),
                session_id: "shared-session".to_string(),
                agent_runtime_id: "runtime-1a2b3c4d5e".to_string(),
                instance_id: format!("i-{provider:0>17}"),
                volumes: BTreeMap::new(),
                private_dns_name: format!("ip-10-0-0-1.{provider}.internal"),
                status: CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE,
                started_at: at,
                written_at: at,
            });
        }
        for provider in ["left-0a1b2c3d4e", "right-5f6a7b8c9d"] {
            let held = store
                .capacity_provider_session(provider, "shared-session")
                .unwrap_or_else(|| panic!("case {provider:?}: expected the provider's own session"));
            assert_eq!(
                held.capacity_provider_id, provider,
                "case {provider:?}: expected the session of {provider}, got {:?}",
                held.capacity_provider_id
            );
        }
        assert!(
            store
                .capacity_provider_session("other-1234567890", "shared-session")
                .is_none(),
            "case {:?}: expected no session, got one",
            "a provider running no session of that id"
        );
    }

    /// One session record of this plane, in the status `status`, for the provider and session
    /// id a target addresses.
    fn record_in(
        session: &CapacityProviderSessionTarget<'_>,
        status: &'static str,
        instance_id: &str,
    ) -> CapacityProviderSessionRecord {
        let at = SystemTime::now();
        CapacityProviderSessionRecord {
            capacity_provider_id: session.capacity_provider_id.to_string(),
            capacity_provider_arn: format!(
                "arn:aws:bedrock-agentcore:{}:000000000000:capacity-provider/{}",
                session.region, session.capacity_provider_id
            ),
            session_id: session.runtime_session_id.to_string(),
            agent_runtime_id: session.agent_runtime_id.to_string(),
            instance_id: instance_id.to_string(),
            // The sessions these rows address mount no capacity provider volume, so none was
            // provisioned for them.
            volumes: BTreeMap::new(),
            private_dns_name: format!("ip-10-0-0-7.{}.compute.internal", session.region),
            status,
            started_at: at,
            written_at: at,
        }
    }

    /// RULE: a session has compute of its own only while it is running, so the host a later
    /// invocation of one session is given back is the host of its ACTIVE session and nothing
    /// else — a session in any other status the model admits reports no host, which is what
    /// makes the first invocation of a session the one that launches its instance and keeps a
    /// deprovisioned session from being handed an instance that has been terminated.
    #[test]
    fn only_a_running_session_is_handed_the_host_it_already_has() {
        // Every status `CapacityProviderSessionStatus` admits (source:
        // `crate::ops::types::CAPACITY_PROVIDER_SESSION_STATUS_VALUES`), including the two this
        // module writes, so a status added to the shape is tested here too.
        for status in crate::ops::types::CAPACITY_PROVIDER_SESSION_STATUS_VALUES {
            let session = CapacityProviderSessionTarget {
                region: "us-east-1",
                capacity_provider_id: "hosted-0a1b2c3d4e",
                agent_runtime_id: "runtime-1a2b3c4d5e",
                runtime_session_id: "session-in-status",
                volume_names: &[],
            };
            let mut store = ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::default();
            let held = record_in(&session, status, "i-0123456789abcdef0");
            let host = held.private_dns_name.clone();
            store.insert_capacity_provider_session(held);

            let expected = (*status == CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE).then_some(host);
            let answered = live_session_host(&store, &session);
            assert_eq!(
                answered, expected,
                "case {status:?}: expected {expected:?} as the host a session in that status is \
                 handed, got {answered:?}"
            );
            let live = store
                .capacity_provider_session(
                    session.capacity_provider_id,
                    session.runtime_session_id,
                )
                .is_some_and(CapacityProviderSessionRecord::is_live);
            assert_eq!(
                live,
                expected.is_some(),
                "case {status:?}: expected the session to be live={}, got live={live}",
                expected.is_some()
            );
        }
    }

    /// RULE: one session is one record of this plane, so however often a session is written it
    /// holds exactly one instance — the last one launched for it — and two sessions of one
    /// provider stay two records.
    #[test]
    fn a_session_holds_exactly_one_instance_however_often_it_is_written() {
        let mut store = ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::default();
        let session = CapacityProviderSessionTarget {
            region: "eu-west-1",
            capacity_provider_id: "hosted-5f6a7b8c9d",
            agent_runtime_id: "runtime-1a2b3c4d5e",
            runtime_session_id: "session-written-twice",
            volume_names: &[],
        };
        // (case, the instance the write names) — the shortest and the longest `i-` id Amazon
        // EC2 mints, written one after the other for the SAME session.
        for (case, instance_id) in [
            ("the instance the first invocation launched", "i-0123abcd"),
            (
                "an instance a later write names for the same session",
                "i-0123456789abcdef0",
            ),
        ] {
            store.insert_capacity_provider_session(record_in(
                &session,
                CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE,
                instance_id,
            ));
            assert_eq!(
                store.capacity_provider_sessions.len(),
                1,
                "case {case:?}: expected one session to hold one record, got {}",
                store.capacity_provider_sessions.len()
            );
            let held = store
                .capacity_provider_session(
                    session.capacity_provider_id,
                    session.runtime_session_id,
                )
                .unwrap_or_else(|| panic!("case {case:?}: expected the session's own record"));
            assert_eq!(
                held.instance_id, instance_id,
                "case {case:?}: expected the session to name instance {instance_id:?}, got {:?}",
                held.instance_id
            );
        }

        // A second session of the same provider is a second record: the key is the pair, so one
        // session's instance is never reported for another's.
        let other = CapacityProviderSessionTarget {
            runtime_session_id: "session-of-its-own",
            ..session.clone()
        };
        store.insert_capacity_provider_session(record_in(
            &other,
            CAPACITY_PROVIDER_SESSION_STATUS_ACTIVE,
            "i-00112233445566778",
        ));
        assert_eq!(
            store.capacity_provider_sessions.len(),
            2,
            "case {:?}: expected two sessions of one provider to hold two records, got {}",
            "a second session of the same provider",
            store.capacity_provider_sessions.len()
        );
    }
}
