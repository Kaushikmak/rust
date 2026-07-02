use std::collections::HashMap;
use uuid::Uuid;

use crate::projects::Project;
use crate::traits::{HasId, Printable};

/// Represents a user in the Todo system.
#[derive(Debug)]
pub struct User {
    /// Unique identifier for the user.
    pub id: Uuid,
    /// Name of the user.
    pub name: String,
    /// The user's collection of projects.
    pub projects: HashMap<Uuid, Project>,
}

impl User {
    /// Creates a new user with the given name.
    pub fn new(name: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            projects: HashMap::new(),
        }
    }

    /// Adds a project to the user's collection.
    pub fn add_project(&mut self, project: Project) {
        self.projects.insert(project.id, project);
    }

    /// Removes a project by its ID and returns it, if found.
    pub fn remove_project(&mut self, project_id: Uuid) -> Option<Project> {
        self.projects.remove(&project_id)
    }

    /// Returns a reference to a project by its ID.
    pub fn get_project(&self, project_id: Uuid) -> Option<&Project> {
        self.projects.get(&project_id)
    }

    /// Returns a mutable reference to a project by its ID.
    pub fn get_project_mut(&mut self, project_id: Uuid) -> Option<&mut Project> {
        self.projects.get_mut(&project_id)
    }
}

impl HasId for User {
    fn id(&self) -> Uuid {
        self.id
    }
}

impl Printable for User {
    fn print(&self) {
        println!("User: {} ({} projects)", self.name, self.projects.len());
        for project in self.projects.values() {
            project.print();
        }
    }
}
