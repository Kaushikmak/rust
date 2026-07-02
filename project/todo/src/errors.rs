use std::fmt;

/// Represents errors that can occur within the Todo application.
#[derive(Debug)]
pub enum TodoError {
    /// Error when a task is not found.
    TaskNotFound,
    /// Error when a project is not found.
    ProjectNotFound,
    /// Error when trying to perform an invalid operation.
    InvalidOperation(String),
}

impl fmt::Display for TodoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TodoError::TaskNotFound => write!(f, "Task not found"),
            TodoError::ProjectNotFound => write!(f, "Project not found"),
            TodoError::InvalidOperation(msg) => write!(f, "Invalid operation: {}", msg),
        }
    }
}

impl std::error::Error for TodoError {}
