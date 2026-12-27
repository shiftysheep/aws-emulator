Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 8abec549b3ba46a1e6a95bb96d9962f072590f33

# ClusterStorage's LOCK ORDER rule says "every member is behind a plain, non-reentrant lock" and then orders only two of its three, leaving the credential lock unplaced although UpdateCluster takes it under the store lock

_Filed: 2026-12-26T16:21:38Z_
_Operation: UpdateCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8abec549b3ba46a1e6a95bb96d9962f072590f33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ClusterStorage` carries THREE independently locked members — `documents` (`SharedVolume`), `shard_keys` (`Arc<Mutex<ShardKeys>>`) and `credentials` (`Arc<Mutex<Option<ScramCredentials>>>`) — and its type doc states the deadlock-avoidance invariant for them: "every member is behind a plain, non-reentrant lock, so a path that holds more than one of them at a time takes them in ONE order and never the reverse". The order it then declares names only the control-plane store, the shard keys and the documents. `credentials` is absent from it, and so is it from the identical order restated at the head of the command layer.

Two paths in this crate do hold more than one at a time including that lock. `UpdateCluster` calls `cluster_data_plane::refresh_credentials` while it still holds the control-plane store guard, and that function takes the `credentials` mutex twice (`storage.credentials()`, then `storage.set_credentials(..)`). `cluster_facts` — the per-command facts source every data-plane command runs — likewise takes the store lock and then reads `storage.credentials()` while still holding it. Both happen to agree on store-then-credentials, so nothing deadlocks today; what is wrong is that the written rule gives no position for the lock they are taking, so a future path that takes `credentials` first and then the store (or `credentials` after the documents) violates no sentence the crate wrote down, while being exactly the reversal the invariant exists to forbid.

The omission is a census error of the same kind the crate guards against elsewhere: a FIXED issue for this service ("ClusterStorage::capture takes the documents and shard-key locks in the reverse of the order the command layer declares") established that this order is the crate's one authority on which lock comes first — and that authority enumerates two of the struct's three locks.

## Evidence

The invariant and its two-member order — `src/state/cluster_data_plane.rs:104-120`:
```
/// LOCK ORDER: every member is behind a plain, non-reentrant lock, so a path that holds more
/// than one of them at a time takes them in ONE order and never the reverse — this service's
/// control-plane store first (the facts), then the shard keys, then the documents, the order
/// the command layer declares and holds ([`commands`]). Two paths taking two of them in
/// opposite orders would each end up waiting on the lock the other holds, and the thread
/// stuck that way takes the store lock it entered with down with it.
#[derive(Clone, Default)]
pub struct ClusterStorage {
    /// The databases, collections and documents this cluster holds.
    pub documents: SharedVolume,
    /// The shard key of each sharded collection ([`sharding`]).
    pub shard_keys: Arc<Mutex<sharding::ShardKeys>>,
    /// The administrator's SCRAM credentials, derived from the password the control plane
    /// holds and replaced when `UpdateCluster` changes it. `None` for a cluster whose
    /// authentication type names a secret rather than carrying a password.
    pub credentials: Arc<Mutex<Option<ScramCredentials>>>,
}
```

The same order restated with the same omission — `src/state/cluster_data_plane/commands.rs:31-32`:
```
//! LOCK ORDER inside one command: the control-plane store first (the facts), then this
//! cluster's shard keys, then its documents. Nothing here takes them the other way round.
```

`credentials` IS locked, through its own accessors — `src/state/cluster_data_plane.rs:214-228`:
```
    pub fn set_credentials(&self, credentials: Option<ScramCredentials>) {
        *self
            .credentials
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = credentials;
    }
...
    pub fn credentials(&self) -> Option<ScramCredentials> {
        self.credentials
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
```

…and `UpdateCluster` takes it while still holding the control-plane store guard — `src/ops/update_cluster.rs:334-341`:
```
        // The credential the cluster's endpoint authenticates a session against is derived
        // from the administrator's password and the authentication type, so an update that
        // changed either is the credential a LATER session has to present
        // (`state::cluster_data_plane`). Sessions already open are judged by it on their next
        // command, because the facts a command is judged by are read per command.
        if applied {
            state::cluster_data_plane::refresh_credentials(&guard, &input.cluster_arn);
        }
```
where `guard` is the store lock taken at `src/ops/update_cluster.rs:197` (`let mut guard = store.lock();`) and dropped only at line 355, and `refresh_credentials` locks the credential — `src/state/cluster_data_plane.rs:569-576`:
```
    let storage = plane.storage();
    let recorded = credentials_for(
        storage.credentials(),
        &record.auth_type,
        &record.admin_user_name,
        &record.admin_user_password,
    );
    storage.set_credentials(recorded);
```

The second such path — `src/state/cluster_data_plane.rs:419-443`: `let mut store = state.lock();` … `credentials: storage.credentials(),` is read inside the `EndpointFacts` built while that guard is alive.

Test coverage of the lock behaviour as it stands: `tests/all/snapshot_capture_lock_order.rs`, `tests/all/cluster_credential_in_force.rs`, `tests/all/concurrent_cluster_modification.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state/cluster_data_plane.rs` at line 104 and read the LOCK ORDER paragraph: it says "every member is behind a plain, non-reentrant lock" and then orders the control-plane store, the shard keys and the documents.
2. Read lines 110-120 of the same file: `ClusterStorage` has three locked members — `documents`, `shard_keys` and `credentials` — so the order names two of the three.
3. Read lines 214-228: `credentials` is taken through its own `Mutex` by `set_credentials` and `credentials()`.
4. Read `src/ops/update_cluster.rs:197` and `:339-341`: the store guard is held from line 197 to line 355, and `refresh_credentials` is called at line 340 inside that span.
5. Read `src/state/cluster_data_plane.rs:569-576`: `refresh_credentials` takes the credential lock while that store guard is held, i.e. a path holding two of the locks at once in an order the declared rule does not cover.
6. Read `src/state/cluster_data_plane.rs:419-443`: `cluster_facts` likewise holds the store lock while reading `storage.credentials()`.
7. Read `src/state/cluster_data_plane/commands.rs:31-32`: the same three-element order is restated there, so the omission exists in both places the crate writes the invariant down.
