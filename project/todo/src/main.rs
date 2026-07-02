mod analytics;
mod commands;
mod errors;
mod projects;
mod repository;
mod storage;
mod task;
mod traits;
mod user;

use analytics::Analytics;
use commands::{AddTaskCommand, Command, CreateProjectCommand};
use repository::Repository;
use storage::InMemoryStorage;
use task::TaskPriority;
use traits::Printable;
use user::User;

fn main() {
    println!("--- Todo Project Demo ---");

    // 1. Create a User
    let mut user = User::new("Alice".to_string());
    println!("Created User: {}", user.name);

    // 2. Setup Storage
    let mut storage = InMemoryStorage::new();

    // 3. Create a Project via Command
    let create_proj_cmd = CreateProjectCommand {
        name: "Rust Learning".to_string(),
        description: "Master the Rust programming language".to_string(),
    };
    
    if let Err(e) = create_proj_cmd.execute(&mut storage) {
        println!("Failed to create project: {}", e);
        return;
    }

    // Get the project we just created to get its ID
    let projects = storage.get_all_projects().unwrap();
    let project_id = projects[0].id;
    println!("Created Project with ID: {}", project_id);

    // 4. Add Tasks to Project via Command
    let add_task1_cmd = AddTaskCommand {
        project_id,
        task_title: "Read Rust Book".to_string(),
        task_body: "Read chapters 1 through 5".to_string(),
        priority: TaskPriority::High,
    };
    add_task1_cmd.execute(&mut storage).unwrap();

    let add_task2_cmd = AddTaskCommand {
        project_id,
        task_title: "Build a Todo App".to_string(),
        task_body: "Implement the project described in the prompt".to_string(),
        priority: TaskPriority::Highest,
    };
    add_task2_cmd.execute(&mut storage).unwrap();

    // 5. Complete a task directly (just to demonstrate mutability)
    let project = storage.get_project_mut(project_id).unwrap();
    if let Some(task_id) = project.tasks.keys().next().copied() {
        let task = project.find_task_mut(task_id).unwrap();
        task.complete();
        println!("Marked task '{}' as complete.", task.get_title());
    }

    // 6. Print the project state
    println!("\n--- Project State ---");
    let project = storage.get_project(project_id).unwrap();
    project.print();

    // 7. Show Analytics
    println!("\n--- Analytics ---");
    Analytics::print_report(project);

    // 8. Associate Project with User (Mockup, usually users and repos are linked differently)
    user.add_project(storage.get_project(project_id).unwrap().clone());
    println!("\n--- Final User State ---");
    user.print();
}
