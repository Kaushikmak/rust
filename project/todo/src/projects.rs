use std::collections::HashMap;

use chrono::{DateTime, Local};
use uuid::Uuid;

use crate::task::Task;
use crate::traits::{HasId, Printable, Searchable};

/// A Project acts as a container for related Tasks.
#[derive(Debug, Clone)]
pub struct Project {
    /// Unique identifier for the project.
    pub id: Uuid,
    /// Name of the project.
    pub name: String,
    /// Detailed description of the project.
    pub description: String,
    /// Timestamp when the project was created.
    pub created_at: DateTime<Local>,
    /// Collection of tasks within the project.
    pub tasks: HashMap<Uuid, Task>,
}

impl Project {
    /// Creates a new empty project.
    pub fn new(name: String, description: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            description,
            created_at: Local::now(),
            tasks: HashMap::new(),
        }
    }

    /// Adds a task to the project.
    pub fn add_task(&mut self, task: Task) {
        self.tasks.insert(task.id, task);
    }

    /// Removes and returns a task from the project by its ID, if it exists.
    pub fn remove_task(&mut self, task_id: Uuid) -> Option<Task> {
        self.tasks.remove(&task_id)
    }

    /// Returns a reference to a task by its ID.
    pub fn find_task(&self, task_id: Uuid) -> Option<&Task> {
        self.tasks.get(&task_id)
    }

    /// Returns a mutable reference to a task by its ID.
    pub fn find_task_mut(&mut self, task_id: Uuid) -> Option<&mut Task> {
        self.tasks.get_mut(&task_id)
    }

    /// Returns the total number of tasks in the project.
    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }

    /// Checks if the project has no tasks.
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// Renames the project.
    pub fn rename(&mut self, new_name: String) {
        self.name = new_name;
    }

    /// Updates the project's description.
    pub fn update_description(&mut self, new_description: String) {
        self.description = new_description;
    }

    /// Prints a summary of the project.
    pub fn print_summary(&self) {
        println!("Project: {}", self.name);
        println!("Description: {}", self.description);
        println!("Tasks: {}", self.tasks.len());
    }
}

impl HasId for Project {
    fn id(&self) -> Uuid {
        self.id
    }
}

impl Printable for Project {
    fn print(&self) {
        println!("Project '{}': {} ({} tasks)", self.name, self.description, self.task_count());
        for task in self.tasks.values() {
            print!("  - ");
            task.print();
        }
    }
}

impl Searchable for Project {
    fn matches(&self, query: &str) -> bool {
        let query_lower = query.to_lowercase();
        if self.name.to_lowercase().contains(&query_lower) || self.description.to_lowercase().contains(&query_lower) {
            return true;
        }
        self.tasks.values().any(|t| t.matches(query))
    }
}