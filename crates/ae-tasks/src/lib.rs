//! Task manager: priority queue, resource classes, cancellation and progress.

mod cancel;
mod manager;

pub use cancel::CancelToken;
pub use manager::{
    Limits, Priority, ResourceClass, TaskContext, TaskError, TaskEvent, TaskId, TaskManager,
    TaskSpec, TaskState,
};
