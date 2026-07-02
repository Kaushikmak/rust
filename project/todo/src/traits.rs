use uuid::Uuid;

/// Trait for entities that can be uniquely identified.
pub trait HasId {
    /// Returns the unique identifier of the entity.
    fn id(&self) -> Uuid;
}

/// Trait for entities that can be printed to the standard output.
pub trait Printable {
    /// Prints the entity's details to the console.
    fn print(&self);
}

/// Trait for entities that can be searched using a query string.
pub trait Searchable {
    /// Returns true if the entity matches the given query.
    fn matches(&self, query: &str) -> bool;
}