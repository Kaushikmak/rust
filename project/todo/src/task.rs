use chrono::{DateTime, Local};
use uuid::Uuid;

use crate::traits::{HasId, Printable, Searchable};

/// Represents the current status of a task.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskStatus {
    /// Task has been created but not started yet.
    NotStarted,
    /// Task is currently being worked on.
    InProgress,
    /// Task has been finished.
    Completed,
}

/// Represents the priority level of a task.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskPriority {
    Lowest,
    Low,
    Medium,
    High,
    Highest,
}

/// A single item of work to be done.
#[derive(Debug, Clone)]
pub struct Task {
    /// Unique identifier for the task.
    pub id: Uuid,
    /// Short, descriptive title.
    pub title: String,
    /// Detailed description or body of the task.
    pub body: String,
    /// Current status of the task.
    pub status: TaskStatus,
    /// Priority level assigned to the task.
    pub priority: TaskPriority,
    /// Timestamp when the task was created.
    pub created_at: DateTime<Local>,
    /// Timestamp when the task was last modified.
    pub last_modified_at: DateTime<Local>,
}

impl Task {
    /// Creates a new task with the given title, body, and priority.
    pub fn new(title: String, body: String, priority: TaskPriority) -> Self {
        let now: DateTime<Local> = Local::now();
        Self {
            id: Uuid::new_v4(),
            title,
            body,
            status: TaskStatus::NotStarted,
            priority,
            created_at: now,
            last_modified_at: now,
        }
    }

    /// Marks the task as in progress.
    pub fn start(&mut self) {
        self.status = TaskStatus::InProgress;
        self.modified();
    }

    /// Marks the task as completed.
    pub fn complete(&mut self) {
        self.status = TaskStatus::Completed;
        self.modified();
    }

    /// Reopens a completed task, setting its status back to NotStarted.
    pub fn reopen(&mut self) {
        self.status = TaskStatus::NotStarted;
        self.modified();
    }

    /// Renames the task's title.
    pub fn rename(&mut self, new_title: String) {
        self.title = new_title;
        self.modified();
    }

    /// Updates the detailed description of the task.
    pub fn update_body(&mut self, new_body: String) {
        self.body = new_body;
        self.modified();
    }

    /// Updates the task's priority level.
    pub fn set_priority(&mut self, priority: TaskPriority) {
        self.priority = priority;
        self.modified();
    }

    /// Checks if the task is completed.
    pub fn is_completed(&self) -> bool {
        self.status == TaskStatus::Completed
    }

    /// Checks if the task is in progress.
    pub fn is_in_progress(&self) -> bool {
        self.status == TaskStatus::InProgress
    }

    /// Returns a reference to the task's title.
    pub fn get_title(&self) -> &str {
        &self.title
    }

    /// Returns a reference to the task's body.
    pub fn get_body(&self) -> &str {
        &self.body
    }

    /// Returns a reference to the task's status.
    pub fn get_status(&self) -> &TaskStatus {
        &self.status
    }

    /// Returns a reference to the task's priority.
    pub fn get_priority(&self) -> &TaskPriority {
        &self.priority
    }

    /// Updates the last modified timestamp to the current local time.
    fn modified(&mut self) {
        self.last_modified_at = Local::now();
    }
}

impl HasId for Task {
    fn id(&self) -> Uuid {
        self.id
    }
}

impl Printable for Task {
    fn print(&self) {
        println!("[{:?}] {} - {} (Priority: {:?})", self.status, self.title, self.body, self.priority);
    }
}

impl Searchable for Task {
    fn matches(&self, query: &str) -> bool {
        let query_lower = query.to_lowercase();
        self.title.to_lowercase().contains(&query_lower) || self.body.to_lowercase().contains(&query_lower)
    }
}