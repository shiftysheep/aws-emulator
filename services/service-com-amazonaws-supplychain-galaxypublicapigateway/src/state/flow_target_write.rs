// SPDX-License-Identifier: CC0-1.0

//! What a RUN of a data-integration flow owes the flow's TARGET once it has succeeded: the
//! object an S3 target receives, and the load a data-lake dataset target takes.
//!
//! RULE: a data-integration flow is "a data pipeline to ingest data from source systems such as
//! Amazon S3 buckets, to a predefined Amazon Web Services Supply Chain dataset … or a temporary
//! dataset" (`CreateDataIntegrationFlow`), so a run of one does not merely READ its source: when
//! the run reaches its terminal success its data is AT the flow's target — under
//! `s3://<bucketName>/<prefix>/` for an S3 target, and loaded into the dataset a DATASET target
//! names. Each kind of target is where its own reader looks: an S3 target is read by listing
//! the bucket and fetching its objects, so the run has to leave an OBJECT there, while a dataset
//! target is read as the data of that dataset, whose change begins one run of each flow reading
//! it ([`super::flow_dataset_load`]) — which is what makes two flows chained through one dataset
//! chain.
//!
//! WHEN: at the run's SETTLEMENT ([`super::DataIntegrationFlowExecutionRecord::settle`]), the
//! one instant the clock moves a run to its terminal status, and so exactly once per run. The
//! dataset load is state and nothing else, so it is made there and then; the object is written
//! by the task that holds this emulator's in-process transport ([`super::flow_s3_ingestion`]),
//! which is the only place a call into another service can be awaited, so the settlement
//! RECORDS the write that is owed ([`FlowTargetObjectWrite`]) and the task carries it out.
//!
//! WHAT THE OBJECT HOLDS: the records the run READ. A flow whose transformation is `NONE`
//! carries its records through unchanged, so the object the target receives is the object the
//! run read — fetched from Amazon S3 and written back under the target's own folder, over the
//! same in-process transport the source is listed through
//! ([`::service_common::s3_object_read::read_object`],
//! [`::service_common::s3_client::s3_client`]). A flow whose transformation is `SQL` publishes
//! the RESULT of the query its configuration carries, which is not the records the run read and
//! which this service holds no engine to evaluate: no object is written for such a run rather
//! than one whose bytes were never computed. A run over a DATASET source likewise has no bytes
//! to carry: this store keeps a dataset's data as the loads made into it rather than as records
//! (`SendDataIntegrationEvent` stores no payload either, the modelled event carrying no member
//! for one), so such a run loads a dataset target and writes no object.

use ::std::time::SystemTime;

use ::service_common::ingestion_source::MAX_OBJECT_BYTES;
use ::service_common::s3_client::s3_client;
use ::service_common::s3_object_read::{read_object, ObjectRead};
use ::smithy_server_runtime::EmbeddedEmulator;

use super::{
    ingestion_prefix, ComAmazonawsSupplychainGalaxypublicapigatewayState as ServiceState,
    DataIntegrationFlowExecutionSourceInfo, FLOW_ENDPOINT_TYPE_DATASET, FLOW_ENDPOINT_TYPE_S3,
    FLOW_TRANSFORMATION_TYPE_SQL, MAX_FLOW_EXECUTIONS_PER_INSTANCE,
};

/// How many writes this store holds, PER INSTANCE, for targets that have not been written yet.
///
/// EMULATOR RESOURCE GUARD: an entry is recorded when a run settles and taken when the flow's
/// task carries it out, so the queue is normally all but empty — it grows only while writes are
/// owed faster than they are made, or while nothing is draining them (a flow whose task has not
/// had its round yet). The bound is the per-instance run cap
/// ([`MAX_FLOW_EXECUTIONS_PER_INSTANCE`]), since a run owes at most one write, and it is counted
/// per instance for the same reason that cap is: so one instance's owed writes can neither grow
/// this store without limit nor crowd out another instance's. An entry recorded at the bound
/// drops the OLDEST write owed BY THAT INSTANCE — traced, since an object nothing writes is a
/// run whose target stays empty — so the writes still to be made are always the most recent.
const MAX_OWED_TARGET_OBJECT_WRITES: usize = MAX_FLOW_EXECUTIONS_PER_INSTANCE;

/// One write a settled run owes the S3 target of its flow: WHICH object the run read, and WHERE
/// under the target that data goes.
///
/// Both addresses are resolved when the run settles, from the flow's definition as it stood
/// then, so a flow pointed somewhere else afterwards does not move a write already owed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowTargetObjectWrite {
    /// The instance whose flow owes it — the flow is addressed through its instance, as every
    /// resource of this store is.
    pub instance_id: String,
    /// The flow that owes it, so the task following that flow is the one that makes it.
    pub flow_name: String,
    /// The bucket the run read its records from.
    pub source_bucket: String,
    /// The object the run read, whose bytes are the records a `NONE` transformation carries
    /// through.
    pub source_key: String,
    /// The bucket the flow's `s3Target` names.
    pub target_bucket: String,
    /// The object the target receives, under the folder the target's own `prefix` names.
    pub target_key: String,
}

/// The key the object read at `source_key` takes under an S3 target, for a source that reads the
/// folder `source_prefix` and a target that writes the folder `target_prefix`.
///
/// The data of a flow's S3 end sits under `s3://<bucketName>/<prefix>/` — the folder the end's
/// own `prefix` member names, whichever way the configuration spelled it
/// ([`ingestion_prefix`]) — so the object the target receives sits under the TARGET's folder,
/// and keeps the path it had under the source's: a source object `orders/2026/one.csv` read from
/// the folder `orders` is written to `exports/2026/one.csv` under the target folder `exports`.
/// A key that does not sit under the source folder at all keeps its whole key, having no place
/// under that folder to keep.
#[must_use]
pub fn target_object_key(target_prefix: &str, source_prefix: &str, source_key: &str) -> String {
    let under = source_key
        .strip_prefix(&ingestion_prefix(source_prefix))
        .unwrap_or(source_key);
    // A target naming no folder at all writes at the bucket's root: the modelled `@pattern`
    // admits no empty prefix, so this is only the defensive reading of one.
    if target_prefix.is_empty() {
        return under.to_string();
    }
    format!("{}{under}", ingestion_prefix(target_prefix))
}

impl ServiceState {
    /// Whether flow `flow_name` of `instance_id` WRITES Amazon S3 objects — a flow whose target
    /// is an S3 one, which is therefore owed an object per run that succeeds.
    ///
    /// Read from the flow's STORED definition, beside the question of which sources it reads
    /// ([`Self::flow_s3_sources`]), because both decide the same thing: whether this flow needs
    /// the task that holds the in-process transport
    /// ([`super::flow_s3_ingestion::watch_written_flow`]).
    #[must_use]
    pub fn flow_writes_objects(&self, instance_id: &str, flow_name: &str) -> bool {
        self.flow(instance_id, flow_name)
            .is_some_and(|flow| flow.target.target_type == FLOW_ENDPOINT_TYPE_S3)
    }

    /// Carry the data of the run of `flow_name` of `instance_id` that just settled at `at` — the
    /// run having read the source `source_info` reports — into that flow's target.
    ///
    /// Called from the one site that settles a run — the clock's own pass over the runs — so a
    /// run's target is written exactly once: a run settles once, and nothing settles it again.
    ///
    /// A DATASET target is LOADED here, which is a change at the data of that dataset and so
    /// begins one run of each flow of this instance reading it
    /// ([`Self::begin_flow_runs_for_dataset_load`]) — the same rule, and the same site, as the
    /// load a send makes, because a load is a load whoever made it. A flow chained onto the
    /// dataset a flow of its own instance writes therefore runs whenever that flow does. (A flow
    /// whose target is its OWN source is a pipeline that feeds itself, exactly as it would be at
    /// AWS: each run begins the next, one per [`super::FLOW_EXECUTION_SETTLE_DELAY`], and the
    /// per-instance run cap is what keeps the store it grows bounded.)
    ///
    /// An S3 target is owed an OBJECT, which this records for the flow's own task to write
    /// ([`FlowTargetObjectWrite`]); the module's own documentation states which runs carry data
    /// an object can hold at all.
    pub fn write_settled_run_target(
        &mut self,
        instance_id: &str,
        flow_name: &str,
        source_info: Option<&DataIntegrationFlowExecutionSourceInfo>,
        at: SystemTime,
    ) {
        // Read from the flow's STORED definition — the target a run writes is the one the flow
        // names, never one a caller handed the run — and cloned, so the store is no longer
        // borrowed when the load below begins the runs it owes.
        let Some(flow) = self.flow(instance_id, flow_name) else {
            return;
        };
        let target = flow.target.clone();
        let transformation_type = flow.transformation.transformation_type.clone();
        let source_folders: Vec<(String, String)> = flow
            .sources
            .iter()
            .filter(|source| source.source_type == FLOW_ENDPOINT_TYPE_S3)
            .filter_map(|source| source.s3_source.as_ref())
            .map(|source| (source.bucket_name.clone(), source.prefix.clone()))
            .collect();

        if target.target_type == FLOW_ENDPOINT_TYPE_DATASET {
            if let Some(configuration) = target.dataset_target.as_ref() {
                self.begin_flow_runs_for_dataset_load(
                    instance_id,
                    &configuration.dataset_identifier,
                    at,
                );
            }
            return;
        }
        if target.target_type != FLOW_ENDPOINT_TYPE_S3 {
            return;
        }
        let Some(s3_target) = target.s3_target.as_ref() else {
            return;
        };
        // The query a `SQL` transformation carries is what such a flow publishes, and no engine
        // here evaluates it: no object is written rather than one holding bytes nothing computed.
        if transformation_type == FLOW_TRANSFORMATION_TYPE_SQL {
            return;
        }
        // Only a run that read an OBJECT carries bytes to write: a run over a data-lake dataset
        // read records this store does not keep.
        let Some(object) = source_info.and_then(|info| info.s3_source.as_ref()) else {
            return;
        };
        // Which of the flow's source folders the object sat under, so it keeps its place under
        // the target's folder; a source the flow no longer names leaves the object's own key.
        let source_prefix = source_folders
            .iter()
            .find(|(bucket, prefix)| {
                *bucket == object.bucket_name && object.key.starts_with(&ingestion_prefix(prefix))
            })
            .map_or(String::new(), |(_, prefix)| prefix.clone());
        let owed = FlowTargetObjectWrite {
            instance_id: instance_id.to_string(),
            flow_name: flow_name.to_string(),
            source_bucket: object.bucket_name.clone(),
            source_key: object.key.clone(),
            target_bucket: s3_target.bucket_name.clone(),
            target_key: target_object_key(&s3_target.prefix, &source_prefix, &object.key),
        };
        // Bounded per instance, at the one site that records a write: the instance's own owed
        // writes make room for this one, so neither this instance nor another can grow the
        // store without limit. Dropping one is traced — the run that owed it has already
        // reported its success, and its target will not receive that object.
        while self.owed_target_object_write_count(instance_id) >= MAX_OWED_TARGET_OBJECT_WRITES {
            let Some(position) = self
                .flow_target_object_writes
                .iter()
                .position(|held| held.instance_id == instance_id)
            else {
                break;
            };
            if let Some(dropped) = self.flow_target_object_writes.remove(position) {
                ::tracing::warn!(
                    bucket = %dropped.target_bucket,
                    key = %dropped.target_key,
                    "this instance owes more target writes than this store holds, so the oldest \
                     of them is dropped and its target receives no object"
                );
            }
        }
        self.flow_target_object_writes.push_back(owed);
    }

    /// How many writes `instance_id` owes the S3 targets of its flows — what
    /// [`MAX_OWED_TARGET_OBJECT_WRITES`] caps, counted over the span of the queue that instance's
    /// entries occupy.
    #[must_use]
    pub fn owed_target_object_write_count(&self, instance_id: &str) -> usize {
        self.flow_target_object_writes
            .iter()
            .filter(|held| held.instance_id == instance_id)
            .count()
    }

    /// TAKE the writes flow `flow_name` of `instance_id` owes its S3 target, in the order their
    /// runs settled.
    ///
    /// Taken rather than read: the caller is about to make them, and a write that has been
    /// handed out is no longer owed, which is what keeps one settled run from writing its
    /// object twice however many rounds the flow's task makes.
    pub fn take_flow_target_object_writes(
        &mut self,
        instance_id: &str,
        flow_name: &str,
    ) -> Vec<FlowTargetObjectWrite> {
        let mut taken = Vec::new();
        self.flow_target_object_writes.retain(|owed| {
            if owed.instance_id == instance_id && owed.flow_name == flow_name {
                taken.push(owed.clone());
                return false;
            }
            true
        });
        taken
    }

    /// Forget the writes flow `flow_name` of `instance_id` owed — what the DELETE of that flow
    /// does, a flow that is gone writing nothing further.
    pub fn drop_flow_target_object_writes(&mut self, instance_id: &str, flow_name: &str) {
        self.flow_target_object_writes
            .retain(|owed| owed.instance_id != instance_id || owed.flow_name != flow_name);
    }

    /// [`Self::drop_flow_target_object_writes`] for every flow of `instance_id` — what the
    /// removal of an instance does, since a flow does not outlive the instance it is addressed
    /// by.
    pub fn drop_instance_target_object_writes(&mut self, instance_id: &str) {
        self.flow_target_object_writes
            .retain(|owed| owed.instance_id != instance_id);
    }
}

/// Make the writes the settled runs of flow `flow_name` of `instance_id` owe its S3 target, and
/// report how many objects were written.
///
/// Called from the task following that flow, with NO store guard held: each write reads the
/// object the run read and puts it under the target, both over this emulator's own in-process
/// transport — the AWS SDK through the operation callback, which opens no socket, resolves no
/// name and reaches nothing outside this process. `region` is where the object store is
/// addressed, which is the flow's instance's Region
/// ([`ServiceState::flow_s3_following`]) exactly as the source listing's is.
///
/// BOUNDED by [`MAX_OBJECT_BYTES`], the most bytes of one object this emulator's ingestions
/// buffer: a larger object is not read, and so not written, which is traced rather than retried.
/// A write the object store would not take — a target bucket the account has since deleted, a
/// source object it no longer holds — loses that object and is traced, as every best-effort
/// delivery in this tree is; the run itself reported what it read and is not moved by it.
pub async fn write_due_flow_target_objects(
    state: &::engine::ServiceState<ServiceState>,
    callback: &EmbeddedEmulator,
    region: &str,
    instance_id: &str,
    flow_name: &str,
) -> usize {
    let owed = state
        .lock()
        .take_flow_target_object_writes(instance_id, flow_name);
    let mut written = 0;
    for write in owed {
        let read = read_object(
            callback,
            region,
            &write.source_bucket,
            &write.source_key,
            None,
            MAX_OBJECT_BYTES,
        )
        .await;
        let ObjectRead::Served(bytes) = read else {
            ::tracing::warn!(
                bucket = %write.source_bucket,
                key = %write.source_key,
                "a flow run's source object could not be read, so its target received nothing"
            );
            continue;
        };
        if let Err(error) = s3_client(callback, region)
            .put_object()
            .bucket(&write.target_bucket)
            .key(&write.target_key)
            .body(::aws_sdk_s3::primitives::ByteStream::from(bytes))
            .send()
            .await
        {
            ::tracing::warn!(
                bucket = %write.target_bucket,
                key = %write.target_key,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a flow run's data could not be written to the flow's S3 target"
            );
            continue;
        }
        written += 1;
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the object a flow's S3 target receives sits under the folder the target's own
    /// `prefix` names and keeps the path it had under the source's folder.
    #[test]
    fn a_target_object_keeps_its_place_under_the_target_folder() {
        // Rows differ along how each end spells its folder and how deep the object sits under
        // the source's: the forms the modelled `@pattern ^[/A-Za-z0-9._-]+$` admits for a
        // prefix, and a key that is not under the source folder at all.
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            ("plain folders", "exports", "orders", "orders/one.csv", "exports/one.csv"),
            (
                "the target folder spelled with its delimiter",
                "exports/",
                "orders",
                "orders/one.csv",
                "exports/one.csv",
            ),
            (
                "the source folder spelled with its delimiter",
                "exports",
                "orders/",
                "orders/one.csv",
                "exports/one.csv",
            ),
            (
                "an object nested deeper under the source folder",
                "exports",
                "orders",
                "orders/2026/01/one.json",
                "exports/2026/01/one.json",
            ),
            (
                "nested folders at both ends",
                "out/daily",
                "raw/orders",
                "raw/orders/one.csv",
                "out/daily/one.csv",
            ),
            (
                "a key carrying the admitted punctuation",
                "exports.v2-1",
                "raw.inbound-2026",
                "raw.inbound-2026/a_b-c.1.csv",
                "exports.v2-1/a_b-c.1.csv",
            ),
            (
                "a key that does not sit under the source folder",
                "exports",
                "orders",
                "elsewhere/one.csv",
                "exports/elsewhere/one.csv",
            ),
            (
                "a target naming no folder",
                "",
                "orders",
                "orders/one.csv",
                "one.csv",
            ),
        ];
        for (case, target_prefix, source_prefix, source_key, expected) in rows {
            let actual = target_object_key(target_prefix, source_prefix, source_key);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
