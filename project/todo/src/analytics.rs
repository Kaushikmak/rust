use crate::projects::Project;

/// Provides analytical methods for a project.
pub struct Analytics;

impl Analytics {
    /// Returns the total number of tasks in a project.
    pub fn total_tasks(project: &Project) -> usize {
        project.task_count()
    }

    /// Returns the number of completed tasks in a project.
    pub fn completed_tasks(project: &Project) -> usize {
        project.tasks.values().filter(|t| t.is_completed()).count()
    }

    /// Returns the number of pending (not completed) tasks in a project.
    pub fn pending_tasks(project: &Project) -> usize {
        project.tasks.values().filter(|t| !t.is_completed()).count()
    }

    /// Returns the percentage of completed tasks (0.0 to 100.0).
    pub fn completion_rate(project: &Project) -> f64 {
        let total = Self::total_tasks(project);
        if total == 0 {
            0.0
        } else {
            (Self::completed_tasks(project) as f64 / total as f64) * 100.0
        }
    }

    /// Prints a summary of project analytics.
    pub fn print_report(project: &Project) {
        println!("Analytics Report for Project: {}", project.name);
        println!("--------------------------------------");
        println!("Total Tasks:     {}", Self::total_tasks(project));
        println!("Completed Tasks: {}", Self::completed_tasks(project));
        println!("Pending Tasks:   {}", Self::pending_tasks(project));
        println!("Completion Rate: {:.2}%", Self::completion_rate(project));
    }
}
