use uuid::Uuid;

use crate::projects::Project;
use crate::errors::TodoError;

/// Defines the operations for a generic project repository.
pub trait Repository {
    /// Saves a project to the repository.
    fn save_project(&mut self, project: Project) -> Result<(), TodoError>;
    
    /// Retrieves a project from the repository by its ID.
    fn get_project(&self, id: Uuid) -> Result<&Project, TodoError>;

    /// Retrieves a mutable reference to a project by its ID.
    fn get_project_mut(&mut self, id: Uuid) -> Result<&mut Project, TodoError>;
    
    /// Deletes a project from the repository.
    fn delete_project(&mut self, id: Uuid) -> Result<(), TodoError>;
    
    /// Retrieves all projects from the repository.
    fn get_all_projects(&self) -> Result<Vec<&Project>, TodoError>;
}
