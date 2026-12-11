//! Runs background work within per-resource limits
//! (docs/ESPECIFICACAO.md section 6).

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::CancelToken;

/// Kind of work, in the order the queue serves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    InitialAnalysis,
    Transcription,
    CutDetection,
    Effects,
    Preview,
    Render,
}

/// Resource a task competes for. Tasks of different classes run in parallel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceClass {
    GpuHeavy,
    Encode,
    CpuHeavy,
    Io,
}

/// How many tasks of each class may run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub gpu_heavy: usize,
    pub encode: usize,
    pub cpu_heavy: usize,
    pub io: usize,
}

impl Limits {
    /// The limits of the specification for a machine with `cores` logical cores.
    pub fn for_cores(cores: usize) -> Self {
        Self {
            gpu_heavy: 1,
            encode: 1,
            cpu_heavy: (cores / 2).max(1),
            io: 4,
        }
    }

    fn of(self, class: ResourceClass) -> usize {
        match class {
            ResourceClass::GpuHeavy => self.gpu_heavy,
            ResourceClass::Encode => self.encode,
            ResourceClass::CpuHeavy => self.cpu_heavy,
            ResourceClass::Io => self.io,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::for_cores(thread::available_parallelism().map_or(2, usize::from))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "message", rename_all = "snake_case")]
pub enum TaskState {
    Queued,
    Running,
    Succeeded,
    Failed(String),
    Cancelled,
}

impl TaskState {
    pub fn is_final(&self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }
}

/// State of one task at one moment. Sent on every change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskEvent {
    pub id: TaskId,
    pub label: String,
    pub state: TaskState,
    /// Fraction done, from 0 to 1, once the task has reported any.
    pub progress: Option<f32>,
    /// What the task is doing now, as reported by it.
    pub stage: String,
    /// Time since the task started running.
    pub elapsed_ms: u64,
    /// Estimated time left, from the progress so far.
    pub eta_ms: Option<u64>,
}

/// Why a task did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskError {
    Cancelled,
    Failed(String),
}

/// What a task is and how it is scheduled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSpec {
    /// Shown to the user.
    pub label: String,
    pub priority: Priority,
    pub class: ResourceClass,
    /// Started by a direct user action: served before background work.
    pub user_initiated: bool,
}

type Job = Box<dyn FnOnce(&TaskContext) -> Result<(), TaskError> + Send>;
type Listener = Box<dyn Fn(TaskEvent) + Send + Sync>;

struct Queued {
    id: TaskId,
    /// Background flag, priority, submission order: smaller runs first.
    key: (bool, Priority, u64),
    class: ResourceClass,
    job: Job,
}

struct Live {
    label: String,
    cancel: CancelToken,
    started: Option<Instant>,
    progress: Option<f32>,
    stage: String,
}

impl Live {
    fn event(&self, id: TaskId, state: TaskState) -> TaskEvent {
        let elapsed_ms = self
            .started
            .map_or(0, |started| started.elapsed().as_millis() as u64);
        let eta_ms = self
            .progress
            .filter(|&progress| progress > 0.0 && !state.is_final())
            .map(|progress| {
                (elapsed_ms as f64 * f64::from(1.0 - progress) / f64::from(progress)) as u64
            });
        TaskEvent {
            id,
            label: self.label.clone(),
            state,
            progress: self.progress,
            stage: self.stage.clone(),
            elapsed_ms,
            eta_ms,
        }
    }
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    queue: Vec<Queued>,
    running: [usize; 4],
    live: BTreeMap<TaskId, Live>,
}

struct Shared {
    inner: Mutex<Inner>,
    limits: Limits,
    listener: Listener,
}

impl Shared {
    /// A panic in a task is caught, so a poisoned lock still guards valid data.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Handle a running task uses to report progress and notice cancellation.
pub struct TaskContext {
    id: TaskId,
    cancel: CancelToken,
    shared: Arc<Shared>,
}

impl TaskContext {
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// Token to pass to cancellable operations such as an FFmpeg run.
    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Returns `Err(TaskError::Cancelled)` once the task has been cancelled.
    pub fn check_cancelled(&self) -> Result<(), TaskError> {
        if self.cancel.is_cancelled() {
            Err(TaskError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Reports the fraction done (clamped to 0..=1) and the current stage.
    pub fn progress(&self, fraction: f32, stage: &str) {
        let event = {
            let mut inner = self.shared.lock();
            let Some(live) = inner.live.get_mut(&self.id) else {
                return;
            };
            live.progress = Some(if fraction.is_nan() {
                0.0
            } else {
                fraction.clamp(0.0, 1.0)
            });
            if live.stage != stage {
                stage.clone_into(&mut live.stage);
            }
            live.event(self.id, TaskState::Running)
        };
        (self.shared.listener)(event);
    }
}

/// Queue of background tasks. Cloning gives another handle to the same queue.
#[derive(Clone)]
pub struct TaskManager {
    shared: Arc<Shared>,
}

impl TaskManager {
    /// `listener` receives every state change and progress report. It is
    /// called from task threads and from callers of this type, never while
    /// the queue is locked.
    pub fn new(limits: Limits, listener: impl Fn(TaskEvent) + Send + Sync + 'static) -> Self {
        let shared = Shared {
            inner: Mutex::default(),
            limits,
            listener: Box::new(listener),
        };
        Self {
            shared: Arc::new(shared),
        }
    }

    /// Queues a task and starts it as soon as its resource class has room.
    pub fn submit(
        &self,
        spec: TaskSpec,
        job: impl FnOnce(&TaskContext) -> Result<(), TaskError> + Send + 'static,
    ) -> TaskId {
        let (id, event) = {
            let mut inner = self.shared.lock();
            inner.next_id += 1;
            let id = TaskId(inner.next_id);
            let live = Live {
                label: spec.label,
                cancel: CancelToken::new(),
                started: None,
                progress: None,
                stage: String::new(),
            };
            let event = live.event(id, TaskState::Queued);
            inner.live.insert(id, live);
            inner.queue.push(Queued {
                id,
                key: (!spec.user_initiated, spec.priority, id.0),
                class: spec.class,
                job: Box::new(job),
            });
            (id, event)
        };
        (self.shared.listener)(event);
        dispatch(&self.shared);
        id
    }

    /// Cancels a queued or running task. Returns `false` when the task is
    /// unknown or already finished. A running task stops cooperatively: the
    /// `Cancelled` event arrives when it has actually stopped.
    pub fn cancel(&self, id: TaskId) -> bool {
        let event = {
            let mut inner = self.shared.lock();
            let Some(position) = inner.queue.iter().position(|queued| queued.id == id) else {
                // Not queued: running, or gone.
                return match inner.live.get(&id) {
                    Some(live) => {
                        live.cancel.cancel();
                        true
                    }
                    None => false,
                };
            };
            inner.queue.remove(position);
            inner
                .live
                .remove(&id)
                .map(|live| live.event(id, TaskState::Cancelled))
        };
        if let Some(event) = event {
            (self.shared.listener)(event);
        }
        true
    }

    /// Cancels everything: used when a project is closed.
    pub fn cancel_all(&self) {
        let ids: Vec<TaskId> = self.shared.lock().live.keys().copied().collect();
        for id in ids {
            self.cancel(id);
        }
    }

    /// Queued and running tasks, oldest first.
    pub fn snapshot(&self) -> Vec<TaskEvent> {
        let inner = self.shared.lock();
        inner
            .live
            .iter()
            .map(|(&id, live)| {
                let state = if live.started.is_some() {
                    TaskState::Running
                } else {
                    TaskState::Queued
                };
                live.event(id, state)
            })
            .collect()
    }
}

/// Starts every queued task whose resource class has a free slot, best key first.
fn dispatch(shared: &Arc<Shared>) {
    let mut starting = Vec::new();
    {
        let mut inner = shared.lock();
        inner.queue.sort_by_key(|queued| queued.key);
        let mut index = 0;
        while index < inner.queue.len() {
            let class = inner.queue[index].class;
            if inner.running[class as usize] >= shared.limits.of(class) {
                index += 1;
                continue;
            }
            let queued = inner.queue.remove(index);
            inner.running[class as usize] += 1;
            if let Some(live) = inner.live.get_mut(&queued.id) {
                live.started = Some(Instant::now());
                let event = live.event(queued.id, TaskState::Running);
                starting.push((queued, live.cancel.clone(), event));
            }
        }
    }
    for (queued, cancel, event) in starting {
        (shared.listener)(event);
        let (id, class) = (queued.id, queued.class);
        let worker = Arc::clone(shared);
        let spawned = thread::Builder::new()
            .name(format!("task-{}", id.0))
            .spawn(move || {
                let context = TaskContext {
                    id,
                    cancel,
                    shared: Arc::clone(&worker),
                };
                // Every log line written while the task runs carries its id:
                // the log of one task is the lines with `task{id=N}`.
                let span = tracing::info_span!("task", id = id.0);
                // A panicking task must still free its slot.
                let outcome =
                    span.in_scope(|| catch_unwind(AssertUnwindSafe(|| (queued.job)(&context))));
                let state = match outcome {
                    Ok(Ok(())) => TaskState::Succeeded,
                    Ok(Err(TaskError::Cancelled)) => TaskState::Cancelled,
                    // An error caused by the cancellation itself is a cancellation.
                    Ok(Err(TaskError::Failed(_))) if context.cancel.is_cancelled() => {
                        TaskState::Cancelled
                    }
                    Ok(Err(TaskError::Failed(message))) => TaskState::Failed(message),
                    Err(payload) => {
                        let message = panic_message(payload.as_ref());
                        tracing::error!(task = id.0, %message, "the task panicked");
                        TaskState::Failed(format!("the task stopped unexpectedly: {message}"))
                    }
                };
                finish(&worker, id, class, state);
            });
        if let Err(error) = spawned {
            finish(
                shared,
                id,
                class,
                TaskState::Failed(format!("could not start a thread: {error}")),
            );
        }
    }
}

fn finish(shared: &Arc<Shared>, id: TaskId, class: ResourceClass, state: TaskState) {
    let event = {
        let mut inner = shared.lock();
        inner.running[class as usize] -= 1;
        inner.live.remove(&id).map(|live| live.event(id, state))
    };
    if let Some(event) = event {
        (shared.listener)(event);
    }
    dispatch(shared);
}

/// The text a panic was raised with, when it has one.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_owned())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    fn spec(label: &str, priority: Priority, class: ResourceClass, user: bool) -> TaskSpec {
        TaskSpec {
            label: label.to_owned(),
            priority,
            class,
            user_initiated: user,
        }
    }

    fn encode(label: &str) -> TaskSpec {
        spec(label, Priority::Render, ResourceClass::Encode, false)
    }

    /// A manager whose events arrive on a channel.
    fn manager(limits: Limits) -> (TaskManager, mpsc::Receiver<TaskEvent>) {
        let (sender, receiver) = mpsc::channel();
        let sender = Mutex::new(sender);
        let manager = TaskManager::new(limits, move |event| {
            let _ = sender.lock().unwrap().send(event);
        });
        (manager, receiver)
    }

    /// Waits for the final event of `id`.
    fn final_state(events: &mpsc::Receiver<TaskEvent>, id: TaskId) -> TaskState {
        loop {
            let event = events.recv_timeout(WAIT).expect("no final event in time");
            if event.id == id && event.state.is_final() {
                return event.state;
            }
        }
    }

    #[test]
    fn reports_the_whole_life_of_a_task() {
        let (manager, events) = manager(Limits::for_cores(4));
        let id = manager.submit(encode("Gerar proxy"), |context| {
            context.progress(0.5, "codificando");
            context.progress(7.0, "finalizando");
            Ok(())
        });
        let seen: Vec<TaskEvent> = std::iter::from_fn(|| events.recv_timeout(WAIT).ok())
            .take(5)
            .collect();
        let states: Vec<&TaskState> = seen.iter().map(|event| &event.state).collect();
        assert_eq!(
            states,
            [
                &TaskState::Queued,
                &TaskState::Running,
                &TaskState::Running,
                &TaskState::Running,
                &TaskState::Succeeded
            ]
        );
        assert!(seen
            .iter()
            .all(|event| event.id == id && event.label == "Gerar proxy"));
        assert_eq!(
            (seen[2].progress, seen[2].stage.as_str()),
            (Some(0.5), "codificando")
        );
        assert!(seen[2].eta_ms.is_some());
        // Out-of-range progress is clamped.
        assert_eq!(seen[3].progress, Some(1.0));
        assert_eq!(seen[4].eta_ms, None);
        assert!(manager.snapshot().is_empty());
    }

    #[test]
    fn never_exceeds_the_limit_of_a_class() {
        let limits = Limits {
            gpu_heavy: 1,
            encode: 2,
            cpu_heavy: 1,
            io: 1,
        };
        let (manager, events) = manager(limits);
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let ids: Vec<TaskId> = (0..8)
            .map(|index| {
                let (running, peak) = (Arc::clone(&running), Arc::clone(&peak));
                manager.submit(encode(&format!("t{index}")), move |_| {
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(30));
                    running.fetch_sub(1, Ordering::SeqCst);
                    Ok(())
                })
            })
            .collect();
        let mut done = 0;
        while done < ids.len() {
            done += usize::from(events.recv_timeout(WAIT).unwrap().state.is_final());
        }
        assert_eq!(peak.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn different_classes_run_in_parallel() {
        let (manager, events) = manager(Limits {
            gpu_heavy: 1,
            encode: 1,
            cpu_heavy: 1,
            io: 1,
        });
        let (release, gate) = mpsc::channel::<()>();
        let blocked = manager.submit(encode("bloqueada"), move |_| {
            gate.recv()
                .map_err(|_| TaskError::Failed("gate closed".into()))
        });
        // Finishes while the encode slot is still taken.
        let io = manager.submit(
            spec("io", Priority::Render, ResourceClass::Io, false),
            |_| Ok(()),
        );
        assert_eq!(final_state(&events, io), TaskState::Succeeded);
        release.send(()).unwrap();
        assert_eq!(final_state(&events, blocked), TaskState::Succeeded);
    }

    #[test]
    fn serves_user_actions_first_then_by_priority() {
        let (manager, events) = manager(Limits {
            gpu_heavy: 1,
            encode: 1,
            cpu_heavy: 1,
            io: 1,
        });
        let (release, gate) = mpsc::channel::<()>();
        let order = Arc::new(Mutex::new(Vec::new()));
        let first = manager.submit(encode("primeira"), move |_| {
            gate.recv()
                .map_err(|_| TaskError::Failed("gate closed".into()))
        });
        let submit = |label: &'static str, priority, user| {
            let order = Arc::clone(&order);
            manager.submit(
                spec(label, priority, ResourceClass::Encode, user),
                move |_| {
                    order.lock().unwrap().push(label);
                    Ok(())
                },
            )
        };
        submit("render", Priority::Render, false);
        submit("render-2", Priority::Render, false);
        submit("analise", Priority::InitialAnalysis, false);
        let last = submit("render-usuario", Priority::Render, true);
        assert_eq!(manager.snapshot().len(), 5);

        release.send(()).unwrap();
        let mut finished = 0;
        while finished < 5 {
            finished += usize::from(events.recv_timeout(WAIT).unwrap().state.is_final());
        }
        assert_eq!(
            *order.lock().unwrap(),
            ["render-usuario", "analise", "render", "render-2"]
        );
        assert!(first < last);
    }

    #[test]
    fn cancels_queued_and_running_tasks() {
        let (manager, events) = manager(Limits {
            gpu_heavy: 1,
            encode: 1,
            cpu_heavy: 1,
            io: 1,
        });
        let (started, has_started) = mpsc::channel();
        let running = manager.submit(encode("rodando"), move |context| {
            let _ = started.send(());
            loop {
                context.check_cancelled()?;
                thread::sleep(Duration::from_millis(5));
            }
        });
        let ran = Arc::new(AtomicUsize::new(0));
        let ran_in_job = Arc::clone(&ran);
        let queued = manager.submit(encode("na fila"), move |_| {
            ran_in_job.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        has_started.recv_timeout(WAIT).unwrap();

        assert!(manager.cancel(queued));
        assert_eq!(final_state(&events, queued), TaskState::Cancelled);
        assert!(manager.cancel(running));
        assert_eq!(final_state(&events, running), TaskState::Cancelled);
        assert_eq!(ran.load(Ordering::SeqCst), 0);
        assert!(!manager.cancel(running));
        assert!(!manager.cancel(TaskId(999)));
    }

    #[test]
    fn an_error_after_cancelling_counts_as_cancelled() {
        let (manager, events) = manager(Limits::for_cores(2));
        let (started, has_started) = mpsc::channel();
        let id = manager.submit(encode("ffmpeg"), move |context| {
            let _ = started.send(());
            while !context.cancel_token().is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            Err(TaskError::Failed("ffmpeg exited with code 1".into()))
        });
        has_started.recv_timeout(WAIT).unwrap();
        manager.cancel_all();
        assert_eq!(final_state(&events, id), TaskState::Cancelled);
    }

    #[test]
    fn failures_and_panics_free_the_slot() {
        let (manager, events) = manager(Limits {
            gpu_heavy: 1,
            encode: 1,
            cpu_heavy: 1,
            io: 1,
        });
        let failed = manager.submit(encode("falha"), |_| {
            Err(TaskError::Failed("disco cheio".into()))
        });
        assert_eq!(
            final_state(&events, failed),
            TaskState::Failed("disco cheio".into())
        );

        let panicked = manager.submit(encode("pânico"), |_| panic!("bug in a task"));
        assert_eq!(
            final_state(&events, panicked),
            TaskState::Failed("the task stopped unexpectedly: bug in a task".into())
        );

        let after = manager.submit(encode("depois"), |_| Ok(()));
        assert_eq!(final_state(&events, after), TaskState::Succeeded);
    }

    #[test]
    fn limits_follow_the_specification() {
        assert_eq!(
            Limits::for_cores(8),
            Limits {
                gpu_heavy: 1,
                encode: 1,
                cpu_heavy: 4,
                io: 4
            }
        );
        assert_eq!(Limits::for_cores(1).cpu_heavy, 1);
    }
}
