// SPDX-License-Identifier: CC0-1.0

//! The CHANNEL RECORD slice of this service's state: one stored channel and the
//! questions asked of it on its own — which states count as stopped, deletable,
//! on air or delete-accepted, how many pipelines its class gives it, what it
//! egresses from, and the transitions the clock owes it.
//!
//! The record and those questions live together, and apart from the store that
//! holds them ([`super::ComAmazonawsMedialiveMedialiveState`]): everything here
//! is answered from ONE channel, so no reader of a channel has to know about
//! the rest of the account, and every operation that asks "may this channel be
//! started / stopped / deleted right now" asks it in one place.

use super::*;

/// One created channel, as `CreateChannel` stored it plus its lifecycle state.
///
/// The members mirror the model's `Channel` shape. Members the real service
/// computes from infrastructure it owns (a VPC network interface id, an
/// engine-version expiry) are NOT invented here: they stay absent, because this
/// emulator has no such infrastructure to report. The two members the service
/// SELECTS for every channel — its maintenance window and the public address
/// each pipeline egresses from — are stored, because a channel always has them.
#[derive(Debug, Clone)]
pub struct ChannelRecord {
    pub id: String,
    pub arn: String,
    pub state: String,
    pub channel_class: String,
    pub name: Option<String>,
    pub cdi_input_specification: Option<CdiInputSpecification>,
    pub destinations: Vec<OutputDestination>,
    pub encoder_settings: Option<EncoderSettings>,
    pub input_attachments: Vec<InputAttachment>,
    pub input_specification: Option<InputSpecification>,
    pub log_level: Option<String>,
    pub maintenance: Option<MaintenanceStatus>,
    pub role_arn: Option<String>,
    pub tags: HashMap<String, String>,
    pub channel_security_groups: Vec<String>,
    pub anywhere_settings: Option<AnywhereSettings>,
    pub linked_channel_settings: Option<LinkedChannelSettings>,
    pub inference_settings: Option<InferenceSettings>,
    /// `Channel$JpegXsInputSpecification` — "Specification of JPEG XS inputs for
    /// this channel", used instead of `InputSpecification` when the input codec
    /// is JPEG XS.
    pub jpeg_xs_input_specification: Option<JpegXsInputSpecification>,
    pub vpc: Option<VpcOutputSettings>,
    pub channel_engine_version: Option<String>,
    /// The public address each of this channel's pipelines egresses from, in
    /// pipeline order — `ChannelEgressEndpoint$SourceIp`, "Public IP of where a
    /// channel's output comes from".
    ///
    /// PRIVATE: the only way in is
    /// [`ComAmazonawsMedialiveMedialiveState::allocate_channel_egress_addresses`],
    /// which owns the pool and never reassigns a pipeline's address, and the
    /// only way out is [`ChannelRecord::egress_endpoints`].
    pub(super) egress_ips: Vec<String>,
    /// The MediaConnect Router handoff settings a request supplied but the
    /// `Channel` response shape reports no member for — stored rather than
    /// dropped, exactly as [`InputRecord::special_router_settings`] is for an
    /// input, so the member a caller wrote is the member the store holds.
    pub special_router_settings: Option<SpecialRouterSettings>,
    /// The pipelines that are restarting right now, as
    /// [`PipelineDetail`]`$PipelineId` numbers them (0 for `PIPELINE_0`), while
    /// the channel is `RECOVERING`. Empty in every other state: a pipeline is
    /// restarting only between the `RestartChannelPipelines` call that asked for
    /// it and the transition that brings it back up, which is what
    /// [`ChannelRecord::settle`] clears.
    pub(super) restarting_pipelines: Vec<i32>,
    /// This channel's schedule: the actions `BatchUpdateSchedule` has created in
    /// it and not yet deleted. It lives on the channel because that is what owns
    /// it — `DeleteChannel` takes the schedule with it, and no operation reaches
    /// a schedule without naming its channel.
    pub schedule: ChannelSchedule,
    /// This channel's alert log, which `ListAlerts` reports: it lives on the
    /// channel for the same reason the schedule does. Empty until something
    /// raises an alert on this channel ([`Self::raise_alert`]); see the
    /// [`channel_alerts`] module for why nothing in this emulator does so on its
    /// own. Read for reporting through [`Self::reportable_alerts`], which is
    /// where an alert's pipeline is resolved against this channel's class.
    pub alerts: ChannelAlerts,
    /// The thumbnail frames this channel's pipelines have captured, oldest
    /// first — the [`thumbnails`] slice's store. Nothing in this emulator
    /// captures one, so this is empty unless
    /// [`ComAmazonawsMedialiveMedialiveState::capture_channel_thumbnail`] put
    /// something in it. Private, and written ONLY through
    /// [`ChannelRecord::push_thumbnail_bounded`] just below, which is where the
    /// bound ([`MAX_CHANNEL_THUMBNAILS`]) is enforced; the capture writer owns
    /// the conditions under which a frame can have been captured at all.
    pub(super) thumbnails: Vec<ThumbnailRecord>,
    /// The transition the clock owes this channel, if any.
    pub(super) transition: Option<Transition>,
    /// The instant this channel entered the state it is in NOW: the instant of
    /// the call for a state a mutation put it in, and the instant the
    /// transition came DUE for one the clock settled it into — never the
    /// instant of the call that happened to materialise that transition.
    ///
    /// PRIVATE, read through [`Self::state_since`]: whether this channel's
    /// pipelines are up is what the multiplex slice observes an alert condition
    /// about a multiplex program from, and such a condition became true (or
    /// stopped being true) when this channel last changed state, so this is the
    /// instant the alert it raises carries.
    pub(super) state_since: SystemTime,
}

impl ChannelRecord {
    /// Append `thumbnail` as the newest frame of this channel's capture log,
    /// dropping the OLDEST frames first so the log never holds more than
    /// [`MAX_CHANNEL_THUMBNAILS`] of them.
    ///
    /// The clamp lives here, beside the private store it bounds and BEFORE the
    /// push, because the log is caller-driven — one frame per capture — so an
    /// unbounded log would grow the emulator's heap without end, exactly as
    /// [`MAX_CLUSTER_ALERTS`] bounds the cluster slice's alert log. The field is
    /// private and this is its only writer, so no caller can push past the
    /// bound.
    pub(crate) fn push_thumbnail_bounded(&mut self, thumbnail: ThumbnailRecord) {
        while self.thumbnails.len() >= MAX_CHANNEL_THUMBNAILS {
            self.thumbnails.remove(0);
        }
        self.thumbnails.push(thumbnail);
    }

    /// The number of encoding pipelines this channel's class gives it: two for
    /// `STANDARD`, one for `SINGLE_PIPELINE` (the `ChannelClass` doc: "A standard
    /// channel has two encoding pipelines and a single pipeline channel only has
    /// one").
    pub fn pipeline_count(&self) -> i32 {
        self.pipelines().end
    }

    /// The pipelines this channel's class gives it, numbered as
    /// `PipelineDetail$PipelineId` numbers them (the `ChannelClass` doc: a
    /// `STANDARD` channel has two, a `SINGLE_PIPELINE` channel one).
    ///
    /// Every other reading of the class-to-pipeline rule — whether a request may
    /// name a pipeline, which of them are up, how a schedule action's pause
    /// target is resolved — derives from here, which derives from the one place
    /// that rule lives ([`class_pipelines`]).
    pub fn pipelines(&self) -> ::std::ops::Range<i32> {
        class_pipelines(&self.channel_class)
    }

    /// The pipelines of this channel that are up right now, numbered as
    /// `PipelineDetail$PipelineId` numbers them.
    ///
    /// All of the class's pipelines exactly while the channel is `RUNNING`; while
    /// it is `RECOVERING`, the ones that are not restarting, because a pipeline
    /// `RestartChannelPipelines` took down is not up until the restart completes;
    /// none at all in any other state, where the channel is not serving.
    pub fn healthy_pipelines(&self) -> Vec<i32> {
        let running = self.state == channel_state::RUNNING;
        let recovering = self.state == channel_state::RECOVERING;
        if !running && !recovering {
            return Vec::new();
        }
        self.pipelines()
            .filter(|pipeline| !self.restarting_pipelines.contains(pipeline))
            .collect()
    }

    /// Record an alert the service has observed on this channel, and answer the
    /// `Id` it was given — or `None` when the observation names a pipeline this
    /// channel has not got.
    ///
    /// The one way an alert enters a channel's log, so the `PipelineId` rule
    /// holds for every alert in it: `ChannelAlert$PipelineId` is "The ID of the
    /// pipeline this alert is associated with", and a pipeline this channel's
    /// class does not give it ([`Self::has_pipeline`]) is not one an alert can be
    /// associated with — so there is no such alert to record, and the `None` says
    /// so rather than quietly recording one with the pipeline dropped.
    pub fn raise_alert(
        &mut self,
        alert_type: &str,
        message: Option<&str>,
        pipeline: Option<i32>,
        now: SystemTime,
    ) -> Option<String> {
        if pipeline.is_some_and(|pipeline| !self.has_pipeline(pipeline)) {
            return None;
        }
        Some(
            self.alerts
                .raise(&self.id, alert_type, message, pipeline, now),
        )
    }

    /// Whether `pipeline` is one of the pipelines this channel's class gives it
    /// ([`Self::pipelines`]), so a request may name it.
    pub fn has_pipeline(&self, pipeline: i32) -> bool {
        self.pipelines().contains(&pipeline)
    }

    /// The alerts of this channel's log that a `StateFilter` admits and this
    /// channel has the pipeline for, in the order the service set them — what
    /// `ListAlerts` reports.
    ///
    /// `ChannelAlert$PipelineId` is "The ID of the pipeline this alert is
    /// associated with", and the pipelines a channel has are the ones its class
    /// gives it ([`Self::pipelines`]), so the rule [`Self::raise_alert`] applies
    /// when an alert is recorded is applied again at every READING of the log:
    /// the class a later write stores is what decides which pipelines the
    /// channel has, and an alert associated with one it has not got describes
    /// nothing the channel is running. Whatever state the alert is in, since the
    /// pipeline it names is what the association is.
    ///
    /// The record itself is KEPT, exactly as the address a dropped pipeline
    /// egressed from is ([`Self::egress_endpoints`]) and as the frames it
    /// captured are ([`Self::latest_thumbnail`]), so a channel put back into the
    /// class that gives it that pipeline reports its alerts again.
    pub fn reportable_alerts(&self, filter: Option<&str>) -> Vec<&ChannelAlertRecord> {
        self.alerts
            .in_set_order(filter)
            .into_iter()
            .filter(|alert| {
                alert
                    .pipeline_id
                    .is_none_or(|pipeline| self.has_pipeline(pipeline))
            })
            .collect()
    }

    /// How many of this channel's pipelines are healthy — the
    /// `PipelinesRunningCount` member's own definition ("The number of currently
    /// healthy pipelines"), i.e. how many [`Self::healthy_pipelines`] names.
    pub fn pipelines_running_count(&self) -> i32 {
        i32::try_from(self.healthy_pipelines().len()).unwrap_or(i32::MAX)
    }

    /// `PipelineDetail` is documented as "Runtime details of a pipeline when a
    /// channel is running", so there is one entry per healthy pipeline and none
    /// at all when the channel is not running. Only `PipelineId` is reported: the
    /// other members describe media actually being ingested, which this emulator
    /// does not run and therefore does not claim.
    pub fn pipeline_details(&self) -> Vec<PipelineDetail> {
        self.healthy_pipelines()
            .into_iter()
            .map(|pipeline| PipelineDetail {
                pipeline_id: Some(pipeline.to_string()),
                ..PipelineDetail::default()
            })
            .collect()
    }

    /// The endpoints this channel's outgoing connections initiate from —
    /// `EgressEndpoints`, "The endpoints where outgoing connections initiate
    /// from", one `ChannelEgressEndpoint` per pipeline carrying the public
    /// address allocated to that pipeline.
    ///
    /// One entry per pipeline the channel's class gives it
    /// ([`Self::pipeline_count`]), in pipeline order, so a `STANDARD` channel
    /// reports two and a `SINGLE_PIPELINE` channel one — in every state,
    /// because the address a channel egresses from is provisioned with the
    /// channel and not with a run. A class change that drops a pipeline stops
    /// reporting its address but keeps it recorded, so changing back puts the
    /// same address back on the same pipeline.
    pub fn egress_endpoints(&self) -> Vec<ChannelEgressEndpoint> {
        let pipelines = usize::try_from(self.pipeline_count()).unwrap_or(0);
        self.egress_ips
            .iter()
            .take(pipelines)
            .map(|source_ip| ChannelEgressEndpoint {
                source_ip: Some(source_ip.clone()),
            })
            .collect()
    }

    /// Whether this channel may be started, stopped or deleted right now.
    pub fn is_idle(&self) -> bool {
        self.state == channel_state::IDLE
    }

    /// Whether this channel has stopped: it is `IDLE`, or it failed and never
    /// started, so it is ingesting through no input. The notion `DeleteChannel`
    /// and `UpdateInput`'s conflict check share, so the two cannot disagree
    /// about which states count as settled.
    pub fn has_stopped(&self) -> bool {
        self.is_idle()
            || self.state == channel_state::CREATE_FAILED
            || self.state == channel_state::UPDATE_FAILED
    }

    /// Whether this channel's pipelines are UP on the hardware it is placed on:
    /// a start has been accepted for it and a stop has not finished, so it is
    /// coming up (`STARTING`), up (`RUNNING`), bringing a pipeline back up
    /// (`RECOVERING`) or coming down (`STOPPING`).
    ///
    /// The notion "this channel is running work" — what makes the MediaLive
    /// Anywhere resource it runs on busy rather than idle
    /// ([`ComAmazonawsMedialiveMedialiveState::channels_running_on_node`]). A
    /// channel that is being created, having its configuration applied, waiting
    /// `IDLE` or on its way out of the account runs nothing: `PipelineDetail`
    /// is "Runtime details of a pipeline when a channel is running", and those
    /// are exactly the states [`Self::healthy_pipelines`] reports none for.
    pub fn is_on_air(&self) -> bool {
        matches!(
            self.state.as_str(),
            channel_state::STARTING
                | channel_state::RUNNING
                | channel_state::RECOVERING
                | channel_state::STOPPING
        )
    }

    /// Whether this channel is in a state `DeleteChannel` accepts: a channel is
    /// deletable once it has stopped (`IDLE`) or has failed, never while it is
    /// creating, starting, running, stopping, already deleting or deleted.
    pub fn is_deletable(&self) -> bool {
        self.has_stopped()
    }

    /// Whether this channel has reached the terminal `DELETED` state, which it
    /// then keeps: the record stays in the account, so a reader goes on
    /// reporting the channel in that state instead of losing it.
    pub fn is_deleted(&self) -> bool {
        self.state == channel_state::DELETED
    }

    /// Whether a delete has already been accepted for this channel — it is in
    /// the transient `DELETING` state the clock owes the terminal one, or in
    /// that terminal `DELETED` state itself.
    ///
    /// The notion a MUTATION of the channel resolves against: an id whose
    /// delete the service has accepted names no channel a caller may still
    /// change, exactly as [`InputRecord::is_delete_accepted`] does for an
    /// input.
    pub fn is_delete_accepted(&self) -> bool {
        self.is_deleted() || self.state == channel_state::DELETING
    }

    /// The instant this channel entered the state it is in now — the one thing
    /// anything derived from a channel's state can be dated by.
    pub fn state_since(&self) -> SystemTime {
        self.state_since
    }

    /// Put the channel into `state` as of `now` and owe `to` once
    /// [`TRANSIENT_STATE_SPAN`] has passed.
    pub(super) fn begin_transition(&mut self, state: &str, to: Settled, now: SystemTime) {
        self.state = state.to_string();
        self.state_since = now;
        self.transition = Some(Transition {
            due: now + TRANSIENT_STATE_SPAN,
            to,
        });
    }

    /// Materialise the transition the clock has already made due, and answer
    /// which one it was — `None` when nothing was owed yet, so a caller can act
    /// on the step that happened on THIS call rather than re-scanning settled
    /// records.
    pub(super) fn settle(&mut self, now: SystemTime) -> Option<Settled> {
        // The schedule's own clock-owed cleanup: an action whose start time is
        // more than an hour past is no longer in the schedule. Owed whatever the
        // channel's own transition is doing, so it runs first.
        self.schedule.settle(now);
        let transition = self.transition?;
        if now < transition.due {
            return None;
        }
        // A restart that is over leaves no pipeline down, and a channel that has
        // settled — idle, running or deleted — is restarting none.
        self.restarting_pipelines.clear();
        self.state = match transition.to {
            Settled::Idle => channel_state::IDLE,
            Settled::Running => channel_state::RUNNING,
            Settled::Deleted => channel_state::DELETED,
        }
        .to_string();
        // The state was owed at `transition.due` whether or not anybody called,
        // so that — and not this call's clock — is when the channel entered it.
        self.state_since = transition.due;
        self.transition = None;
        Some(transition.to)
    }
}
