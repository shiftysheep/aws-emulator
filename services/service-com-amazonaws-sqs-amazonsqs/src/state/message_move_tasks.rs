// SPDX-License-Identifier: CC0-1.0

//! The message movement tasks `StartMessageMoveTask` records, and the moving they owe.
//!
//! One place for the task record, the bounds and the wordings its parameters are refused
//! with, and the per-turn advance every reader applies, so the start call, the listing and
//! the cancel all read one account of what a task is and how far it has got.

use super::*;

impl ComAmazonawsSqsAmazonsqsState {
    /// The message movement task that is still running for the queue called
    /// `source_queue_name` in `region` at `now`, if any: "Only one active message movement
    /// task is supported per queue at any given time" (`StartMessageMoveTask`) — and the
    /// queue a task is per is one region's queue, so two regions' same-named queues each
    /// have an allowance of their own.
    pub fn active_message_move_task(
        &self,
        region: &str,
        source_queue_name: &str,
        now: SystemTime,
    ) -> Option<&MessageMoveTask> {
        self.message_move_tasks.iter().find(|task| {
            task.region == region
                && task.source_queue_name == source_queue_name
                && task.status(now) == MESSAGE_MOVE_RUNNING
        })
    }

    /// The message movement task the handle a start call returned names, if `region` holds
    /// its record: a task moves one region's messages between that region's queues, so a
    /// handle minted in another region names no task here.
    pub fn message_move_task(&self, region: &str, task_handle: &str) -> Option<&MessageMoveTask> {
        self.message_move_tasks
            .iter()
            .find(|task| task.region == region && task.task_handle == task_handle)
    }

    /// Stop the message movement task called `task_handle` at `now`, and answer how many
    /// of its messages it had moved by then.
    ///
    /// "Cancelling a message movement task does not revert the messages that have already
    /// been moved. It can only stop the messages that have not been moved yet"
    /// (`CancelMessageMoveTask`): a task takes a message out of its source queue only when
    /// its own schedule has reached that message ([`Self::advance_message_move_tasks`]), so
    /// the messages it has not moved are still the source queue's own and stopping the task
    /// is simply recording that it moves nothing more. The cancellation instant is kept on
    /// the task record, which is what every later reader projects its status and its
    /// progress from.
    ///
    /// `None` when no task answers to the handle.
    pub fn cancel_message_move_task(
        &mut self,
        region: &str,
        task_handle: &str,
        now: SystemTime,
    ) -> Option<u64> {
        let task = self
            .message_move_tasks
            .iter_mut()
            .find(|task| task.region == region && task.task_handle == task_handle)?;
        task.cancelled_at = Some(now);
        Some(task.messages_moved())
    }

    /// Carry every message movement task still in progress as far as `now` has made it
    /// due, moving the messages each task's schedule has reached out of its source queue
    /// and into its destination queue, and completing a task whose source queue holds no
    /// more messages.
    ///
    /// `StartMessageMoveTask` "starts an ASYNCHRONOUS task": the movement is work the task
    /// owes over time rather than work its start call does, so what has been moved is a
    /// function of the task record and the clock. Every reader applies what was already
    /// due — the same way [`Queue::materialise_due`] applies a lapsed visibility timeout —
    /// so no reader can see a task that is further on than the messages are.
    ///
    /// What a task may take is what its source queue can hand out at `now`: a message in
    /// flight with a consumer is not the queue's to give away, and a delayed one has never
    /// been delivered at all, so each is left and taken by a later turn once the clock
    /// makes it available. That is also why a task is COMPLETED only once the source queue
    /// holds nothing more: a `COMPLETED` status is the client's only statement that the
    /// drain finished, so it is reported over a source queue that really is empty.
    ///
    /// Handing messages to the destination queue is bounded like every other path that adds
    /// messages to a queue ([`Queue::batch_rejection`]): what the destination cannot take
    /// stays in the source queue and the task keeps owing it, so no message a client was
    /// told had been accepted is lost.
    pub fn advance_message_move_tasks(&mut self, now: SystemTime) {
        let in_progress: Vec<String> = self
            .message_move_tasks
            .iter()
            .filter(|task| task.in_progress())
            .map(|task| task.task_handle.clone())
            .collect();
        for handle in in_progress {
            self.advance_message_move_task(&handle, now);
        }
    }

    /// [`Self::advance_message_move_tasks`] for the one task `task_handle` names.
    pub(super) fn advance_message_move_task(&mut self, task_handle: &str, now: SystemTime) {
        let Some(task) = self
            .message_move_tasks
            .iter()
            .find(|task| task.task_handle == task_handle)
        else {
            return;
        };
        // Nothing is owed before the task's first delivery slot: a consumer polling the
        // destination queue the moment the start call answered sees none of the messages
        // yet, and the task is still running.
        let Some(allowance) = task.deliverable_by(now) else {
            return;
        };
        let region = task.region.clone();
        let destination = task.destination.clone();
        let source_key = queue_key(&region, &task.source_queue_name);
        // A task whose SOURCE queue has gone since the start has nothing left to take, so it
        // is finished rather than left running for ever against a queue it cannot drain, and
        // so is one whose single destination queue has gone or is that same queue: there is
        // nowhere left for its messages to go. A task that returns each message to its own
        // original source queue names no single queue to lose, so it is judged per message
        // below.
        let lost = destination
            .queue_name()
            .map(|name| queue_key(&region, name))
            .is_some_and(|key| key == source_key || !self.queues.contains_key(&key));
        if lost || !self.queues.contains_key(&source_key) {
            self.complete_message_move_task(task_handle, now);
            return;
        }

        // The messages the source queue can hand out, oldest first, as far as this turn's
        // allowance reaches, each with the queue IT goes to: a task that was started with no
        // destination returns each message to the queue it was dead-lettered from, so the
        // destination is resolved per message. A message this task names no queue for, and
        // one whose queue has gone or is the source queue itself, is not a message this turn
        // can place and is left where it is.
        let store_bytes = self.retained_message_bytes();
        let placed: Vec<(String, usize, (String, String))> = self
            .queues
            .get(&source_key)
            .map(|source| {
                source
                    .messages
                    .iter()
                    .filter(|message| message.visibility(now) == Visibility::Visible)
                    .filter_map(|message| {
                        destination
                            .queue_key_for(&region, message)
                            .filter(|key| *key != source_key && self.queues.contains_key(key))
                            .map(|key| (message.message_id.clone(), message.retained_bytes(), key))
                    })
                    .take(usize::try_from(allowance).unwrap_or(usize::MAX))
                    .collect()
            })
            .unwrap_or_default();
        // What each destination queue may hold bounds what reaches it, counted per
        // destination: the bytes leave the source queue as they arrive, so the store-wide
        // budget is judged on what the move would leave behind.
        let mut moving: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut taking: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
        for (message_id, message_bytes, key) in placed {
            let Some(queue) = self.queues.get(&key) else {
                continue;
            };
            let (count, bytes) = taking.get(&key).copied().unwrap_or((0, 0));
            let (count, bytes) = (
                count.saturating_add(1),
                bytes.saturating_add(message_bytes),
            );
            if queue
                .batch_rejection(count, bytes, store_bytes.saturating_sub(bytes))
                .is_none()
            {
                taking.insert(key.clone(), (count, bytes));
                moving.insert(message_id, key);
            }
        }

        let mut taken: Vec<StoredMessage> = Vec::with_capacity(moving.len());
        if let Some(source) = self.queues.get_mut(&source_key) {
            let mut staying: VecDeque<StoredMessage> = VecDeque::new();
            for message in std::mem::take(&mut source.messages) {
                if moving.contains_key(&message.message_id) {
                    // The receipt handles the source queue minted for it go with the
                    // message leaving that queue: a handle is only ever valid for the queue
                    // that minted it.
                    source.handles.retain(|_, id| *id != message.message_id);
                    taken.push(message);
                } else {
                    staying.push_back(message);
                }
            }
            source.messages = staying;
        }
        let moved = u64::try_from(taken.len()).unwrap_or(u64::MAX);
        for message in taken {
            let Some(key) = moving.get(&message.message_id).cloned() else {
                continue;
            };
            let group = message.group().to_string();
            let Some(queue) = self.queues.get_mut(&key) else {
                continue;
            };
            // What the copy is deduplicated under, on a FIFO destination: the identity of the
            // message it was MADE from. A task DELIVERS a fresh message of the destination
            // queue — a `MessageId` of its own, none of the delivery history — so the copy
            // needs a token of its own, and the one it carries is the id of the message it
            // recovers: two redrives of one message inside that window name one send, where a
            // producer's own resend under a live token is still answered with the original
            // send's id. (A dead-letter move is the other case: it enqueues the SAME message,
            // identity and all, so the sender's own value travels with it —
            // [`ComAmazonawsSqsAmazonsqsState::dead_letter_due`].)
            let deduplication_id = queue
                .is_fifo()
                .then(|| message.message_id.clone())
                .or_else(|| message.message_deduplication_id.clone());
            queue.messages.push_back(StoredMessage {
                // A task DELIVERS the message to the destination queue, so what arrives
                // there is a new message of that queue rather than the one the dead-letter
                // queue held: it is handed over under an identity of its own, and carries
                // none of the delivery history that got it dead-lettered. A consumer
                // deduplicating on `MessageId` therefore takes the recovered copy, and the
                // `maxReceiveCount` budget it arrives with is the whole of the destination
                // queue's allowance rather than one already partly spent.
                message_id: new_identifier(),
                message_deduplication_id: deduplication_id,
                receive_count: 0,
                first_received_at: None,
                last_received_at: None,
                // The message is deliverable from the move: the destination queue has
                // it, and a consumer of that queue can take it.
                available_at: now,
                invisible_until: None,
                // It is available from the move, so a hold the source queue's own
                // delivery took is no part of when it became available here.
                visible_again_at: None,
                // The task RE-SENDS the message to the destination queue, so the instant
                // that queue was sent it is the move: `SentTimestamp` "returns the time
                // the message was sent to the queue" a receive reports it from, and the
                // queue reporting it took this copy in at the move. A consumer reading a
                // recovered message's age therefore reads how long ago it was recovered,
                // not how long it lay in the queue it was recovered from, and the copy's
                // fresh identity and its send instant agree.
                sent_at: now,
                // Retention in the destination runs from the move, which is when that
                // queue enqueued it, and so does the per-queue delivery count its own
                // `RedrivePolicy` bounds: the deliveries the source queue made were
                // not deliveries of this one.
                retention_from: now,
                // The destination queue took the message in at the move, so the age of
                // the oldest message it holds is counted from there.
                arrived_at: now,
                queue_receive_count: 0,
                // A task moves the message it is handed: what it already recorded
                // about an earlier redrive travels with it, so a message driven back
                // out of a dead-letter queue still names the queue it was
                // dead-lettered from.
                ..message
            });
            // The group the moved message is in is a group this queue now holds a message
            // in, which is what gives it a reading of its own.
            queue.note_message_group(&group, now);
        }
        // A task is finished once its source queue holds no message it could still place:
        // an empty queue, or one holding only messages this task names no destination for.
        let drained = self.queues.get(&source_key).is_some_and(|source| {
            !source.messages.iter().any(|message| {
                destination
                    .queue_key_for(&region, message)
                    .is_some_and(|key| key != source_key)
            })
        });
        if let Some(task) = self
            .message_move_tasks
            .iter_mut()
            .find(|task| task.task_handle == task_handle)
        {
            task.moved_count = task.moved_count.saturating_add(moved);
            if drained {
                task.completed_at = Some(now);
            }
        }
    }

    /// Record that the task `task_handle` names finished at `now`, whatever it still had
    /// to move: a task that cannot reach its source or its destination queue any more.
    pub(super) fn complete_message_move_task(&mut self, task_handle: &str, now: SystemTime) {
        if let Some(task) = self
            .message_move_tasks
            .iter_mut()
            .find(|task| task.task_handle == task_handle)
        {
            task.completed_at = Some(now);
        }
    }

    /// Record a started message movement task, keeping at most
    /// [`MAX_MESSAGE_MOVE_TASKS_PER_QUEUE`] records per source queue and
    /// [`MAX_MESSAGE_MOVE_TASKS`] in all.
    ///
    /// Beyond either bound the OLDEST record is dropped, not refused:
    /// `ListMessageMoveTasks` reports "the most recent message movement tasks (up to 10)
    /// under a specific source queue", so nothing a caller can still list is lost, and a
    /// caller looping on `StartMessageMoveTask` cannot grow this store without end.
    ///
    /// The per-queue bound is counted on the task's region and
    /// [`MessageMoveTask::source_queue_name`] — the queue the start call RESOLVED, never a
    /// string the request supplied — so every request naming one queue shares one
    /// allowance. The store-wide bound is the backstop for the names of queues that no
    /// longer exist, and for the regions a caller can invent by signing for them, neither
    /// of which a per-queue count can limit.
    pub fn record_message_move_task(&mut self, task: MessageMoveTask) {
        let source = queue_key(&task.region, &task.source_queue_name);
        self.message_move_tasks.push(task);
        while self
            .message_move_tasks
            .iter()
            .filter(|recorded| recorded.is_of(&source))
            .count()
            > MAX_MESSAGE_MOVE_TASKS_PER_QUEUE
        {
            let Some(oldest) = self
                .message_move_tasks
                .iter()
                .position(|recorded| recorded.is_of(&source))
            else {
                break;
            };
            self.message_move_tasks.remove(oldest);
        }
        while self.message_move_tasks.len() > MAX_MESSAGE_MOVE_TASKS {
            self.message_move_tasks.remove(0);
        }
    }

    /// The message movement tasks to report for the queue called `source_queue_name` in
    /// `region`: "the most recent message movement tasks (up to 10) under a specific source
    /// queue" (`ListMessageMoveTasks`), most recent FIRST and at most `max_results` of
    /// them.
    ///
    /// Every member is PROJECTED from the task record and `now`, the way
    /// [`Queue::reported_attributes`] projects a queue's reported attributes: the status
    /// and the moved count are functions of the record and the clock, and the to-move count
    /// is the size the task was started over, so two readers cannot disagree about a task and
    /// nothing stores a progress value it would have to keep up to date.
    ///
    /// The two ARNs are the ones the start request named for this task (see
    /// [`MessageMoveTask`]), and everything else is projected: a member the entry populates
    /// only in a stated condition is populated in THAT condition and absent otherwise, so a
    /// reader can tell the condition from the reply:
    /// `TaskHandle` "is only populated for tasks that are in RUNNING status",
    /// `DestinationArn` is "the ARN of the destination queue IF IT HAS BEEN SPECIFIED in
    /// the StartMessageMoveTask request" and is NULL when the request specified none,
    /// `MaxNumberOfMessagesPerSecond` likewise carries only a rate the request fixed, and
    /// `FailureReason` is "only included if the task status is FAILED" — which no task this
    /// store records reaches, because a task here keeps moving what its source queue can
    /// give until there is nothing left, so a status it never reaches owes no reason.
    pub fn reported_message_move_tasks(
        &self,
        region: &str,
        source_queue_name: &str,
        now: SystemTime,
        max_results: usize,
    ) -> Vec<ListMessageMoveTasksResultEntry> {
        // `message_move_tasks` is append-ordered, so reversing it is start-time order,
        // newest first.
        self.message_move_tasks
            .iter()
            .rev()
            .filter(|task| task.region == region && task.source_queue_name == source_queue_name)
            .take(max_results)
            .map(|task| {
                let status = task.status(now);
                ListMessageMoveTasksResultEntry {
                    task_handle: (status == MESSAGE_MOVE_RUNNING)
                        .then(|| task.task_handle.clone()),
                    status: Some(status.to_string()),
                    source_arn: Some(task.source_arn.clone()),
                    destination_arn: task.specified_destination_arn.clone(),
                    max_number_of_messages_per_second: task.max_number_of_messages_per_second,
                    approximate_number_of_messages_moved: count_as_i64(task.messages_moved()),
                    approximate_number_of_messages_to_move: Some(count_as_i64(
                        task.messages_to_move(),
                    )),
                    failure_reason: None,
                    started_timestamp: epoch_millis_number(task.started_at),
                }
            })
            .collect()
    }
}

/// A message count as the `long` a response carries it in. Every count here is bounded by
/// the messages one queue may hold, so the saturation is unreachable.
pub(super) fn count_as_i64(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

// ---------------------------------------------------------------------------
// Message movement tasks
// ---------------------------------------------------------------------------

/// The largest message movement rate `StartMessageMoveTask` accepts: "The maximum value
/// for messages per second is 500"
/// (`StartMessageMoveTaskRequest$MaxNumberOfMessagesPerSecond`).
pub const MAX_MESSAGES_PER_SECOND: i32 = 500;

/// The smallest message movement rate it accepts: a rate below one would move no message
/// at all, so one is the lowest rate a task can be started at.
pub const MIN_MESSAGES_PER_SECOND: i32 = 1;

/// The parameter that rate is supplied for, as the request carries it.
pub const MESSAGES_PER_SECOND_PARAMETER: &str = "MaxNumberOfMessagesPerSecond";

/// How a refusal states that the rate a message movement task was asked to move messages
/// at is outside the range the parameter takes.
///
/// It states the RANGE and not the value supplied: the bounds are what the caller has to
/// fix the request against, and both ends of the range are refused with the one sentence.
pub fn message_move_rate_out_of_range_message() -> String {
    invalid_parameter_message_without_value(
        MESSAGES_PER_SECOND_PARAMETER,
        &format!(
            "You must enter a number that's between {MIN_MESSAGES_PER_SECOND} and \
             {MAX_MESSAGES_PER_SECOND}."
        ),
    )
}

/// How long after the start call a message movement task may move its first message.
///
/// `StartMessageMoveTask` "starts an asynchronous task": it answers with a task handle
/// before the task has moved anything, so this emulator owes the first move a short span
/// after the call rather than at it — a consumer polling the destination queue straight
/// away still sees the task running and none of its messages yet.
pub const MESSAGE_MOVE_TASK_START_DELAY: Duration = Duration::from_millis(500);

/// How many message movement task records one source queue keeps, and the most
/// `ListMessageMoveTasks` reports for it: "Gets the most recent message movement tasks
/// (up to 10) under a specific source queue" / "The upper limit is 10"
/// (`ListMessageMoveTasksRequest$MaxResults`).
pub const MAX_MESSAGE_MOVE_TASKS_PER_QUEUE: usize = 10;

/// How many message movement tasks `ListMessageMoveTasks` reports when the request names
/// no `MaxResults`: "The default is 1, which provides the most recent message movement
/// task" (`ListMessageMoveTasksRequest$MaxResults`).
pub const DEFAULT_MESSAGE_MOVE_TASK_RESULTS: usize = 1;

/// How many message movement task records the whole store holds. The per-queue bound
/// alone would still scale with the number of queue NAMES that have ever existed, which
/// a caller creating and deleting queues can grow; this bounds them all together.
pub const MAX_MESSAGE_MOVE_TASKS: usize = MAX_QUEUES * MAX_MESSAGE_MOVE_TASKS_PER_QUEUE;

/// Nanoseconds in one second, so a rate in messages per second becomes a span per
/// message without a floating-point division.
pub(super) const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// A message movement task's status while it still has messages to deliver. The status
/// set is the member's own: "Possible values are: RUNNING, COMPLETED, CANCELLING,
/// CANCELLED, and FAILED" (`ListMessageMoveTasksResultEntry$Status`).
pub const MESSAGE_MOVE_RUNNING: &str = "RUNNING";

/// A message movement task's status once every message it took has been delivered.
pub const MESSAGE_MOVE_COMPLETED: &str = "COMPLETED";

/// A message movement task's status while its cancellation is being applied.
pub const MESSAGE_MOVE_CANCELLING: &str = "CANCELLING";

/// A message movement task's status once its cancellation has been applied.
pub const MESSAGE_MOVE_CANCELLED: &str = "CANCELLED";

/// How long a cancelled task reports [`MESSAGE_MOVE_CANCELLING`] before it reports
/// [`MESSAGE_MOVE_CANCELLED`].
///
/// `CancelMessageMoveTask` answers while the task is still winding down — the status set
/// has a distinct `CANCELLING` state before `CANCELLED`
/// (`ListMessageMoveTasksResultEntry$Status`) — so a caller listing the task straight
/// after the cancel call sees it cancelling and only later sees it cancelled. The span
/// itself is this emulator's choice, not a documented duration.
pub const MESSAGE_MOVE_CANCELLATION_SPAN: Duration = Duration::from_millis(500);

/// The `TaskHandle` a started message movement task is reported under: "An identifier
/// associated with a message movement task", as the one opaque encoded token the service
/// hands out ([`encoded_opaque_token`]), carrying the task's own identity — the token this
/// service minted for it and the source queue it moves messages out of.
///
/// `CancelMessageMoveTask` takes that handle back verbatim, so the value a caller holds is
/// what resolves the task; nothing is read out of its text.
pub fn message_move_task_handle(task_id: &str, source_arn: &str) -> String {
    encoded_opaque_token(
        &::serde_json::json!({
            TASK_HANDLE_TASK_ID: task_id,
            TASK_HANDLE_SOURCE_ARN: source_arn,
        })
        .to_string(),
    )
}

/// The fields the document inside a task handle carries: the task's own identity and the
/// source queue it moves messages out of. Named once, so what mints a handle
/// ([`message_move_task_handle`]) and what reads one
/// ([`message_move_task_handle_source_arn`]) cannot spell them differently.
pub(super) const TASK_HANDLE_TASK_ID: &str = "taskId";
pub(super) const TASK_HANDLE_SOURCE_ARN: &str = "sourceArn";

/// The `sourceArn` the document inside `task_handle` carries, when the value is one this
/// service can read as naming a task at all — the encoding it mints handles in
/// ([`message_move_task_handle`]), carrying a `taskId` of the form it mints identifiers in
/// and a `sourceArn` — and `None` when it is no handle of this service's.
///
/// This is the line between a value that NAMES a task and one that is no handle at all,
/// which is what decides which refusal a reader of a handle answers: a value this service
/// cannot read as naming a task is a value the parameter does not accept, while one it can
/// read names a task — and a named task no record answers to is a task that does not exist.
/// Whose queue the ARN names and which region it lives in are not part of the question: a
/// handle is read in the region the call addressed, and one naming another region's or
/// another account's queue names a task that this region's store does not hold. Whether a
/// task is RECORDED under the handle is a separate question, asked of the store
/// ([`ComAmazonawsSqsAmazonsqsState::message_move_task`]).
///
/// The ARN comes back WHATEVER its form, because what a reader of a handle has to tell the
/// caller is which part of the opaque value is unusable: a handle that names a task whose
/// source queue is not written as a queue ARN ([`is_queue_arn`], the one reading of what a
/// queue ARN is) carries a fault in that embedded SourceArn, not in the handle's own
/// encoding — a third case beside the two above.
pub fn message_move_task_handle_source_arn(task_handle: &str) -> Option<String> {
    let decoded = decoded_opaque_token(task_handle)?;
    let named = ::serde_json::from_str::<::serde_json::Value>(&decoded).ok()?;
    let task_id = named
        .get(TASK_HANDLE_TASK_ID)
        .and_then(::serde_json::Value::as_str)?;
    if !is_minted_identifier(task_id) {
        return None;
    }
    named
        .get(TASK_HANDLE_SOURCE_ARN)
        .and_then(::serde_json::Value::as_str)
        .map(str::to_string)
}

/// Where a message movement task delivers the messages it takes out of its source queue.
///
/// `DestinationArn` is "the ARN of the queue that receives the moved messages ... If this
/// field is left blank, the messages will be redriven back to their respective original
/// source queues" — so the blank form names no single queue at all: each message goes back to
/// the queue it was dead-lettered FROM, which is recorded on the message
/// ([`StoredMessage::dead_letter_source_arn`]). A dead-letter queue shared by several source
/// queues is the ordinary case of that, and it is served by resolving the destination per
/// message rather than per task.
#[derive(Debug, Clone)]
pub enum MoveDestination {
    /// One queue, by name: the queue the start call named, or the single source queue the
    /// blank form resolves to, which is where every message of that queue came from.
    Queue(String),
    /// Each message back to the queue it records as the one it was dead-lettered from. A
    /// message that records none — one sent straight to the dead-letter queue — has no
    /// original source to go back to, so this task leaves it where it is.
    EachMessageSource,
}

impl MoveDestination {
    /// The one queue every message goes to, when this destination names one.
    pub fn queue_name(&self) -> Option<&str> {
        match self {
            Self::Queue(name) => Some(name),
            Self::EachMessageSource => None,
        }
    }

    /// The `(region, name)` key of the queue `message` goes to under this destination, or
    /// `None` when it names no queue for that message.
    pub(super) fn queue_key_for(
        &self,
        region: &str,
        message: &StoredMessage,
    ) -> Option<(String, String)> {
        match self {
            Self::Queue(name) => Some(queue_key(region, name)),
            Self::EachMessageSource => message
                .dead_letter_source_arn
                .as_deref()
                .and_then(queue_key_from_arn),
        }
    }
}

/// One message movement task `StartMessageMoveTask` started.
///
/// The record holds what the start call RESOLVED — the queues it found, the rate and the
/// depth it sized the move over: each queue is held as the `QueueName` its ARN resolved to,
/// which is the identity every reader and every bound keys on.
///
/// It also holds the ARNs that call was GIVEN, because they are part of the task a reader
/// reports rather than a second spelling of its queues: `SourceArn` is "the ARN of the queue
/// that contained the messages to be moved" and `DestinationArn` "the ARN of the destination
/// queue if it has been specified in the StartMessageMoveTask request"
/// (`ListMessageMoveTasksResultEntry`), so what a task reports for them is what the request
/// that started it named — a queue has more than one ARN that names it, and the one the task
/// was started with is the one its reader answers with.
///
/// A task's PROGRESS is the moving itself: the messages it has taken out of its source
/// queue, counted in [`moved_count`](Self::moved_count) as
/// [`ComAmazonawsSqsAmazonsqsState::advance_message_move_tasks`] takes them, and the
/// instant it ran out of messages to take, in [`completed_at`](Self::completed_at). So a
/// status is never a function of a timer alone: `COMPLETED` is reported over a drain that
/// really happened, and every reader of the record agrees about it.
#[derive(Debug, Clone)]
pub struct MessageMoveTask {
    /// The opaque handle the start call returned, which `CancelMessageMoveTask` names.
    pub task_handle: String,
    /// The region the start call addressed, which is the region both its queues live in: a
    /// task moves messages between two queues of one region, so every reader resolves a
    /// task in the region it was started in and nowhere else.
    pub region: String,
    /// The name of the dead-letter queue the messages are taken from.
    pub source_queue_name: String,
    /// The `SourceArn` the start request supplied for that queue, as it supplied it: the
    /// value `ListMessageMoveTasksResultEntry$SourceArn` reports for this task.
    pub source_arn: String,
    /// Where the messages are being delivered: one queue, or each message's own original
    /// source queue ([`MoveDestination`]).
    pub destination: MoveDestination,
    /// The `DestinationArn` the start call SPECIFIED, as it supplied it, or `None` for a
    /// call that left the field blank for the messages to be "redriven back to their
    /// respective original source queues": a reader reports `DestinationArn` only for a task
    /// whose request named one.
    pub specified_destination_arn: Option<String>,
    /// The message movement rate the caller fixed, or `None` when it left the rate to
    /// the service ("the system will optimize the rate based on the queue message
    /// backlog size").
    pub max_number_of_messages_per_second: Option<i32>,
    /// When the start call accepted the task.
    pub started_at: SystemTime,
    /// How many messages the source queue held when this task was started, which is what
    /// `ApproximateNumberOfMessagesToMove` reports: "this number is obtained at the time of
    /// starting the message movement task", so it stays as it was sized.
    pub sized_count: u64,
    /// How many messages this task has moved to the destination queue so far, which is what
    /// `ApproximateNumberOfMessagesMoved` reports: "the approximate number of messages
    /// already moved to the destination queue".
    pub moved_count: u64,
    /// When this task ran out of messages to move, if it has: from that instant it reports
    /// `COMPLETED`, and a completed task moves nothing more.
    pub completed_at: Option<SystemTime>,
    /// When `CancelMessageMoveTask` stopped the task, if it was cancelled: from that
    /// instant the task moves nothing more, so its progress stops there too.
    pub cancelled_at: Option<SystemTime>,
}

impl MessageMoveTask {
    /// The queue every message of this task goes to, when they all go to one: the queue the
    /// start call named, or the single source queue a blank destination resolved to. `None`
    /// for a task that returns each message to its own original source queue, which is a
    /// queue per message rather than one for the task.
    pub fn destination_queue_name(&self) -> Option<&str> {
        self.destination.queue_name()
    }

    /// Whether this task's source queue is the one `key` identifies — the `(region, name)`
    /// pair the store holds a queue under — which is what the per-queue bound counts on.
    pub(super) fn is_of(&self, key: &(String, String)) -> bool {
        self.region == key.0 && self.source_queue_name == key.1
    }

    /// Whether this task still has moving to do: one neither cancelled nor finished.
    pub(super) fn in_progress(&self) -> bool {
        self.cancelled_at.is_none() && self.completed_at.is_none()
    }

    /// When this task's `index`-th message may be moved: the start delay, then one message
    /// per rate slot. With no rate fixed, every message may be moved at the end of the
    /// start delay ("the system will optimize the rate").
    pub fn delivery_instant(&self, index: u64) -> SystemTime {
        let first = self
            .started_at
            .checked_add(MESSAGE_MOVE_TASK_START_DELAY)
            .unwrap_or(self.started_at);
        let Some(rate) = self.rate() else {
            return first;
        };
        let nanos =
            u64::try_from(u128::from(index) * NANOS_PER_SECOND / u128::from(rate))
                .unwrap_or(u64::MAX);
        first
            .checked_add(Duration::from_nanos(nanos))
            .unwrap_or(first)
    }

    /// How many messages BEYOND the ones it has already moved this task may move at `now`,
    /// `None` while its first delivery slot is still ahead and `Some(u64::MAX)` for a task
    /// whose rate the service optimizes, which is bounded only by what its source queue can
    /// hand out.
    ///
    /// A fixed rate is "the number of messages to be moved per second", so the slot of the
    /// `index`-th message is `index / rate` after the first: the number of slots `now` has
    /// reached, less what the task has moved, is what this turn may take.
    pub(super) fn deliverable_by(&self, now: SystemTime) -> Option<u64> {
        let first = self.delivery_instant(0);
        let elapsed = now.duration_since(first).ok()?;
        let Some(rate) = self.rate() else {
            return Some(u64::MAX);
        };
        let slots = u64::try_from(elapsed.as_nanos() * u128::from(rate) / NANOS_PER_SECOND)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        Some(slots.saturating_sub(self.moved_count))
    }

    /// The fixed message movement rate of this task, or `None` when the request left the
    /// rate to the service. A rate of zero or less would move nothing, so it is no rate.
    pub(super) fn rate(&self) -> Option<u64> {
        self.max_number_of_messages_per_second
            .and_then(|rate| u64::try_from(rate).ok())
            .filter(|rate| *rate > 0)
    }

    /// How many messages this task has moved to the destination queue.
    pub fn messages_moved(&self) -> u64 {
        self.moved_count
    }

    /// How many messages this task is moving, which is "obtained at the time of starting
    /// the message movement task" (the `ApproximateNumberOfMessagesToMove` member's own
    /// documentation): the depth the source queue had when the task was started, so it
    /// does not fall as the task moves them and a finished task still reports the size it
    /// was started over.
    pub fn messages_to_move(&self) -> u64 {
        self.sized_count
    }

    /// This task's status at `now`: it runs until it has moved everything its source queue
    /// had to give, and is completed from that instant on. A cancelled task is cancelling
    /// for [`MESSAGE_MOVE_CANCELLATION_SPAN`] after the cancel call and cancelled from then
    /// on, whatever it had still to move.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if let Some(cancelled_at) = self.cancelled_at {
            let settled = cancelled_at
                .checked_add(MESSAGE_MOVE_CANCELLATION_SPAN)
                .unwrap_or(cancelled_at);
            return if now >= settled {
                MESSAGE_MOVE_CANCELLED
            } else {
                MESSAGE_MOVE_CANCELLING
            };
        }
        if self
            .completed_at
            .is_some_and(|completed_at| now >= completed_at)
        {
            MESSAGE_MOVE_COMPLETED
        } else {
            MESSAGE_MOVE_RUNNING
        }
    }
}
