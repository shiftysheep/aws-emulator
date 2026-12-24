// SPDX-License-Identifier: CC0-1.0

//! WHAT DATA each data-integration flow has ALREADY READ, remembered apart from the runs it
//! reports.
//!
//! RULE: a flow triggered by a change at its source
//! ([`super::FLOW_TRIGGER_TYPE_SOURCE_CHANGE`]) is owed ONE run per piece of data a source was
//! already holding ([`super::FlowSourceChange::DataAlreadyHeld`]), so a further look at the
//! same definition — a re-stated flow, a second listing of an unchanged bucket prefix —
//! begins nothing. Answering that question needs a record of what the flow has read, and that
//! record is NOT the flow's run history: the run history is a bounded, evictable report
//! ([`super::MAX_FLOW_EXECUTIONS_PER_INSTANCE`] runs per instance, the oldest dropped to make
//! room for a new one), and a question asked of evictable state loses its own answer — the
//! data whose run was dropped would look unread, be read again, and drop another run, round
//! after round, so the runs a client reads would never settle and the following would never
//! go quiet. So what has been read is kept here, in a ledger of its own that no run eviction
//! touches, and the run history stays free to report only the most recent runs.
//!
//! The ledger is bounded too, as every table of this store is, but by a bound no round of
//! following can reach: one round offers at most [`MAX_OBJECTS_PER_ROUND`] keys per source and
//! a flow reads at most 40 sources (the modelled `@length` maximum of
//! `DataIntegrationFlowSourceList`), so everything one round can offer fits with room to
//! spare and repeated rounds over unchanged sources add nothing. Past that bound the
//! longest-held entry gives way, which bounds the memory a flow followed for the life of the
//! process holds.
//!
//! A ledger belongs to its flow: it is dropped with the flow ([`ServiceState::remove_flow`])
//! and with the instance that addressed it ([`ServiceState::drop_instance_flows`]), so a
//! re-created flow reads its sources afresh exactly as it reports no run of an earlier flow of
//! the same name.

use ::std::collections::{BTreeSet, VecDeque};

use ::service_common::ingestion_source::MAX_OBJECTS_PER_ROUND;

use super::{
    flow_key, ComAmazonawsSupplychainGalaxypublicapigatewayState as ServiceState,
    DataIntegrationFlowExecutionSourceInfo,
};

/// The most pieces of data ONE flow's ledger remembers having read.
///
/// An emulator bound rather than an AWS one, chosen so that no round of following can reach
/// it: the keys one listing answers are capped at [`MAX_OBJECTS_PER_ROUND`] per source and
/// `DataIntegrationFlowSourceList` admits at most 40 sources, so the product is everything a
/// single round of one flow can offer and a flow whose sources are unchanged never grows its
/// ledger at all. It is what keeps the ledger of a flow followed for the life of the process
/// from growing with every object ever put under its prefixes.
///
/// What one STORE holds is this bound times the flows it holds: a flow does not outlive its
/// instance and each instance is held to [`super::MAX_FLOWS_PER_INSTANCE`] flows, while each
/// identity's own size is bounded by the modelled `@length` of the members it is built from —
/// so the table is bounded by the same per-instance discipline every other table of this store
/// keeps.
pub const MAX_READ_SOURCES_PER_FLOW: usize = 40 * MAX_OBJECTS_PER_ROUND as usize;

/// WHICH data at a source one run read, as a value two runs can be compared by: the source's
/// type, the dataset it names and the S3 object it names.
///
/// What makes two runs runs over the SAME data — the question
/// [`ServiceState::flow_has_read`] puts before a run is begun over data a source was ALREADY
/// holding. A dataset source is named by its identifier alone, so a flow re-stated over one
/// dataset has already read what that dataset held; an S3 source is named by the OBJECT a run
/// read, bucket and key, so a second listing reporting an object already read reports no data
/// the flow has not read.
pub type FlowSourceIdentity = (String, Option<String>, Option<(String, String)>);

/// The [`FlowSourceIdentity`] of the source `info` describes.
#[must_use]
pub fn flow_run_source_identity(
    info: &DataIntegrationFlowExecutionSourceInfo,
) -> FlowSourceIdentity {
    (
        info.source_type.clone(),
        info.dataset_source
            .as_ref()
            .map(|source| source.dataset_identifier.clone()),
        info.s3_source
            .as_ref()
            .map(|source| (source.bucket_name.clone(), source.key.clone())),
    )
}

/// What ONE flow has already read: the data it holds a run over, independently of which of
/// those runs the store still reports.
///
/// Two structures over the same identities, because the ledger answers two questions: whether
/// a piece of data has been read, and which entry gives way when the ledger is full. The set
/// answers the first in logarithmic time; the queue remembers the order the identities were
/// first read in, so the entry that goes is the one held longest. An identity read again keeps
/// the position it already had — reading is not re-reading, so a source listed round after
/// round never moves its own evidence towards eviction.
#[derive(Debug, Default, Clone)]
pub struct FlowReadLedger {
    /// Every identity this flow has read.
    read: BTreeSet<FlowSourceIdentity>,
    /// The same identities in the order they were first read, oldest first.
    order: VecDeque<FlowSourceIdentity>,
}

impl FlowReadLedger {
    /// Whether this flow has already read the data `identity` names.
    #[must_use]
    pub fn holds(&self, identity: &FlowSourceIdentity) -> bool {
        self.read.contains(identity)
    }

    /// Remember that this flow has read the data `identity` names, dropping the
    /// longest-held entry when that takes the ledger past
    /// [`MAX_READ_SOURCES_PER_FLOW`].
    pub fn record(&mut self, identity: FlowSourceIdentity) {
        if !self.read.insert(identity.clone()) {
            return;
        }
        self.order.push_back(identity);
        while self.order.len() > MAX_READ_SOURCES_PER_FLOW {
            if let Some(oldest) = self.order.pop_front() {
                self.read.remove(&oldest);
            }
        }
    }

    /// How many pieces of data this flow is remembered to have read — what
    /// [`MAX_READ_SOURCES_PER_FLOW`] caps.
    #[must_use]
    pub fn len(&self) -> usize {
        self.read.len()
    }

    /// Whether this flow is remembered to have read nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.read.is_empty()
    }
}

impl ServiceState {
    /// Whether flow `flow_name` of `instance_id` has already read the data `source_info`
    /// describes.
    ///
    /// Asked of the flow's own ledger rather than of its runs, so the answer does not depend
    /// on how many runs the instance's cap has since evicted: data read once stays read.
    #[must_use]
    pub fn flow_has_read(
        &self,
        instance_id: &str,
        flow_name: &str,
        source_info: &DataIntegrationFlowExecutionSourceInfo,
    ) -> bool {
        let identity = flow_run_source_identity(source_info);
        self.flow_reads
            .get(&flow_key(instance_id, flow_name))
            .is_some_and(|ledger| ledger.holds(&identity))
    }

    /// Remember that flow `flow_name` of `instance_id` has read the data `source_info`
    /// describes — written beside the run that read it, at the one site that records a run
    /// ([`ServiceState::begin_flow_run`]).
    pub fn record_flow_read(
        &mut self,
        instance_id: &str,
        flow_name: &str,
        source_info: &DataIntegrationFlowExecutionSourceInfo,
    ) {
        self.flow_reads
            .entry(flow_key(instance_id, flow_name))
            .or_default()
            .record(flow_run_source_identity(source_info));
    }

    /// Forget what flow `flow_name` of `instance_id` had read — what the removal of that flow
    /// does, since the ledger is the flow's own and a flow re-created under the name is a
    /// flow that has read nothing.
    pub fn drop_flow_reads(&mut self, instance_id: &str, flow_name: &str) {
        self.flow_reads.remove(&flow_key(instance_id, flow_name));
    }

    /// [`Self::drop_flow_reads`] for every flow of `instance_id` — what the removal of an
    /// instance does, since a flow does not outlive the instance it is addressed by.
    pub fn drop_instance_flow_reads(&mut self, instance_id: &str) {
        self.flow_reads
            .retain(|(instance, _), _| instance != instance_id);
    }

    /// How many pieces of data flow `flow_name` of `instance_id` is remembered to have read.
    #[must_use]
    pub fn flow_read_count(&self, instance_id: &str, flow_name: &str) -> usize {
        self.flow_reads
            .get(&flow_key(instance_id, flow_name))
            .map_or(0, FlowReadLedger::len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::std::collections::BTreeMap;
    use ::std::time::{Duration, SystemTime};

    use crate::ops::types::{DataIntegrationFlowTarget, DataIntegrationFlowTransformation};
    use crate::state::{
        dataset_run_info, s3_object_run_info, DataIntegrationFlowRecord, FlowSourceChange,
        FLOW_MANAGED_BY_CUSTOMER, FLOW_TRIGGER_TYPE_SOURCE_CHANGE,
        MAX_FLOW_EXECUTIONS_PER_INSTANCE,
    };

    /// The instance the cases below address, of the modelled `UUID` form.
    const INSTANCE: &str = "11111111-2222-4333-8444-555555555555";

    /// The flow the cases below follow.
    const FLOW: &str = "churn-flow";

    /// The bucket the offered objects sit in.
    const BUCKET: &str = "supply-landing";

    /// A store holding one flow of [`INSTANCE`], which is all
    /// [`ServiceState::begin_flow_run`] asks of the store before it records a run.
    fn store_with_a_flow() -> ServiceState {
        let mut store = ServiceState::default();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        store.flows.insert(
            flow_key(INSTANCE, FLOW),
            DataIntegrationFlowRecord {
                instance_id: INSTANCE.to_string(),
                name: FLOW.to_string(),
                sources: Vec::new(),
                transformation: DataIntegrationFlowTransformation::default(),
                target: DataIntegrationFlowTarget::default(),
                created_time: now,
                last_modified_time: now,
                managed_by: FLOW_MANAGED_BY_CUSTOMER.to_string(),
                trigger_type: FLOW_TRIGGER_TYPE_SOURCE_CHANGE.to_string(),
                tags: BTreeMap::new(),
            },
        );
        store
    }

    /// The keys one round of following offers, `count` of them.
    fn offered_keys(count: usize) -> Vec<String> {
        (0..count).map(|index| format!("raw/{index:05}.csv")).collect()
    }

    /// RULE: data a flow has already read begins no further run, however many of the flow's
    /// runs the instance's bounded run history has since evicted — so a second look at an
    /// unchanged source begins nothing and the stored runs settle.
    ///
    /// Rows differ along how the objects offered stand to the run cap: fewer than it, exactly
    /// it, one more, and well past it (the six-source, 600-object reach the cap cannot hold).
    #[test]
    fn data_a_flow_has_read_begins_no_second_run_after_its_runs_were_evicted() {
        let rows: &[(&str, usize)] = &[
            ("fewer objects than the run cap", 10),
            ("exactly the run cap", MAX_FLOW_EXECUTIONS_PER_INSTANCE),
            ("one object past the run cap", MAX_FLOW_EXECUTIONS_PER_INSTANCE + 1),
            ("more objects than the run cap can hold", 600),
        ];
        for (case, count) in rows {
            let mut store = store_with_a_flow();
            let keys = offered_keys(*count);
            let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            let first = store.begin_flow_s3_runs(INSTANCE, FLOW, BUCKET, &keys, now);
            assert_eq!(
                first, *count,
                "case {case:?}: every object offered the first time is one the flow had not \
                 read, so each begins a run, got {first}"
            );
            let held = store.instance_flow_execution_count(INSTANCE);
            assert_eq!(
                held,
                (*count).min(MAX_FLOW_EXECUTIONS_PER_INSTANCE),
                "case {case:?}: the stored run population is held to the cap, got {held}"
            );

            // The same listing again, as the next round of following offers it.
            let again = store.begin_flow_s3_runs(
                INSTANCE,
                FLOW,
                BUCKET,
                &keys,
                now + Duration::from_millis(200),
            );
            assert_eq!(
                again, 0,
                "case {case:?}: objects the flow has already read begin no run, got {again}"
            );
            let settled = store.instance_flow_execution_count(INSTANCE);
            assert_eq!(
                settled, held,
                "case {case:?}: a round that begins nothing evicts nothing, so the runs a \
                 client reads stay the same, got {settled}"
            );
            let remembered = store.flow_read_count(INSTANCE, FLOW);
            assert_eq!(
                remembered, *count,
                "case {case:?}: the flow remembers every object it read, got {remembered}"
            );
        }
    }

    /// RULE: the same holds for every kind of source a flow reads — data a DATASET source was
    /// already holding is read once too, so a re-stated definition begins no second run after
    /// the run it began was evicted.
    #[test]
    fn a_dataset_a_flow_has_read_begins_no_second_run_after_eviction() {
        let dataset = format!(
            "arn:aws:scn:us-east-1:000000000000:instance/{INSTANCE}/namespaces/warehouse/\
             datasets/orders"
        );
        let mut store = store_with_a_flow();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let began = store.begin_flow_run(
            INSTANCE,
            FLOW,
            dataset_run_info(&dataset),
            FlowSourceChange::DataAlreadyHeld,
            now,
        );
        assert!(
            began,
            "case \"the first look at the dataset\": the data the dataset held is data the \
             flow had not read, so it begins a run"
        );

        // The instance's run population taken past its cap by objects arriving afterwards,
        // which evicts the dataset run — the oldest the instance holds.
        let keys = offered_keys(MAX_FLOW_EXECUTIONS_PER_INSTANCE);
        store.begin_flow_s3_runs(
            INSTANCE,
            FLOW,
            BUCKET,
            &keys,
            now + Duration::from_secs(1),
        );
        let dataset_runs = store
            .flow_executions_from(INSTANCE, FLOW, "")
            .filter(|record| {
                record
                    .source_info
                    .as_ref()
                    .is_some_and(|info| info.dataset_source.is_some())
            })
            .count();
        assert_eq!(
            dataset_runs, 0,
            "case \"the dataset run evicted\": the oldest run must have made room for the \
             objects, got {dataset_runs}"
        );

        // The definition re-stated, as every later flow write states it.
        let restated = store.begin_flow_run(
            INSTANCE,
            FLOW,
            dataset_run_info(&dataset),
            FlowSourceChange::DataAlreadyHeld,
            now + Duration::from_secs(2),
        );
        assert!(
            !restated,
            "case \"the definition re-stated\": a dataset the flow has already read begins no \
             second run, got a run begun"
        );
    }

    /// RULE: data WRITTEN into a source is data no earlier run read, so each write begins its
    /// own run however much the flow has already read — the ledger answers for data a source
    /// was already HOLDING, and nothing else.
    #[test]
    fn data_written_into_a_source_begins_a_run_every_time() {
        let dataset = format!(
            "arn:aws:scn:us-east-1:000000000000:instance/{INSTANCE}/namespaces/warehouse/\
             datasets/orders"
        );
        let mut store = store_with_a_flow();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for round in 1..=3u64 {
            let began = store.begin_flow_run(
                INSTANCE,
                FLOW,
                dataset_run_info(&dataset),
                FlowSourceChange::DataWrittenIn,
                now + Duration::from_secs(round),
            );
            assert!(
                began,
                "case \"load {round}\": a load writes data no earlier run read, so it begins \
                 its own run"
            );
        }
        let runs = store.instance_flow_execution_count(INSTANCE);
        assert_eq!(
            runs, 3,
            "case \"three loads\": each load begins one run, got {runs}"
        );
    }

    /// RULE: the ledger is bounded like every table of this store — past
    /// [`MAX_READ_SOURCES_PER_FLOW`] the longest-held entry gives way — and a flow's ledger
    /// goes with the flow.
    #[test]
    fn the_ledger_is_bounded_and_does_not_outlive_its_flow() {
        let mut ledger = FlowReadLedger::default();
        assert!(
            ledger.is_empty(),
            "case \"a fresh ledger\": a flow that has read nothing remembers nothing"
        );
        // One past the bound, so the entry held longest is the one that gives way.
        for index in 0..=MAX_READ_SOURCES_PER_FLOW {
            ledger.record(flow_run_source_identity(&s3_object_run_info(
                BUCKET,
                &format!("raw/{index:06}.csv"),
            )));
        }
        assert_eq!(
            ledger.len(),
            MAX_READ_SOURCES_PER_FLOW,
            "case \"one entry past the bound\": the ledger holds no more than its bound, got {}",
            ledger.len()
        );
        let first = flow_run_source_identity(&s3_object_run_info(BUCKET, "raw/000000.csv"));
        assert!(
            !ledger.holds(&first),
            "case \"one entry past the bound\": the longest-held entry is the one dropped"
        );
        let last = flow_run_source_identity(&s3_object_run_info(
            BUCKET,
            &format!("raw/{MAX_READ_SOURCES_PER_FLOW:06}.csv"),
        ));
        assert!(
            ledger.holds(&last),
            "case \"one entry past the bound\": the entry just read is held"
        );

        // A flow that is gone has read nothing: its ledger goes with it, by the flow's own
        // removal and by its instance's.
        let mut store = store_with_a_flow();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        store.begin_flow_s3_runs(INSTANCE, FLOW, BUCKET, &offered_keys(3), now);
        assert_eq!(
            store.flow_read_count(INSTANCE, FLOW),
            3,
            "case \"a flow that read three objects\": each read object is remembered"
        );
        store.remove_flow(INSTANCE, FLOW);
        assert_eq!(
            store.flow_read_count(INSTANCE, FLOW),
            0,
            "case \"the flow removed\": the ledger does not outlive the flow"
        );

        let mut store = store_with_a_flow();
        store.begin_flow_s3_runs(INSTANCE, FLOW, BUCKET, &offered_keys(3), now);
        store.drop_instance_flows(INSTANCE);
        assert_eq!(
            store.flow_read_count(INSTANCE, FLOW),
            0,
            "case \"the instance removed\": the ledger does not outlive the instance"
        );
    }
}
