use std::collections::HashMap;
use uuid::Uuid;

use crate::projects::Project;
use crate::repository::Repository;
use crate::errors::TodoError;

/// An in-memory implementation of the `Repository` trait.
pub struct InMemoryStorage {
    /// Maps a project ID to a Project.
    store: HashMap<Uuid, Project>,
}

impl InMemoryStorage {
    /// Creates a new, empty in-memory storage.
    pub fn new() -> Self {
        Self {
            store: HashMap::new(),
        }
    }
}

impl Repository for InMemoryStorage {
    fn save_project(&mut self, project: Project) -> Result<(), TodoError> {
        self.store.insert(project.id, project);
        Ok(())
    }

    fn get_project(&self, id: Uuid) -> Result<&Project, TodoError> {
        self.store.get(&id).ok_or(TodoError::ProjectNotFound)
    }

    fn get_project_mut(&mut self, id: Uuid) -> Result<&mut Project, TodoError> {
        self.store.get_mut(&id).ok_or(TodoError::ProjectNotFound)
    }

    fn delete_project(&mut self, id: Uuid) -> Result<(), TodoError> {
        if self.store.remove(&id).is_some() {
            Ok(())
        } else {
            Err(TodoError::ProjectNotFound)
        }
    }

    fn get_all_projects(&self) -> Result<Vec<&Project>, TodoError> {
        Ok(self.store.values().collect())
    }
}
