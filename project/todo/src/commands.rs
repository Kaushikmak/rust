use crate::task::{Task, TaskPriority};
use crate::projects::Project;
use crate::repository::Repository;
use crate::errors::TodoError;

/// Defines a command that can be executed on a repository.
pub trait Command {
    /// Executes the command.
    fn execute(&self, repo: &mut dyn Repository) -> Result<(), TodoError>;
}

/// Command to create a new project.
pub struct CreateProjectCommand {
    pub name: String,
    pub description: String,
}

impl Command for CreateProjectCommand {
    fn execute(&self, repo: &mut dyn Repository) -> Result<(), TodoError> {
        let project = Project::new(self.name.clone(), self.description.clone());
        repo.save_project(project)
    }
}

/// Command to add a task to an existing project.
pub struct AddTaskCommand {
    pub project_id: uuid::Uuid,
    pub task_title: String,
    pub task_body: String,
    pub priority: TaskPriority,
}

impl Command for AddTaskCommand {
    fn execute(&self, repo: &mut dyn Repository) -> Result<(), TodoError> {
        let project = repo.get_project_mut(self.project_id)?;
        let task = Task::new(self.task_title.clone(), self.task_body.clone(), self.priority.clone());
        project.add_task(task);
        Ok(())
    }
}
