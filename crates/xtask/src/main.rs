use clap::{Parser, Subcommand};

mod book;
mod ci;

/// Development tasks for RHDL
#[derive(Parser)]
#[command(bin_name = "cargo xtask")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Build, serve or clean the book in doc/book
    #[command(subcommand)]
    Book(book::Book),
    /// Check formatting, run clippy, and run the tests and doctests, as CI does
    Ci,
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().task {
        Task::Book(task) => task.run(),
        Task::Ci => ci::run(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn command_line_is_well_formed() {
        Cli::command().debug_assert();
    }
}
