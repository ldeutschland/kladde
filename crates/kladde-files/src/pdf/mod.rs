mod edit;
mod object;
mod reader;
mod streams;
mod syntax;
mod writer;
mod xref;

pub use edit::{PageChange, appended};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;
