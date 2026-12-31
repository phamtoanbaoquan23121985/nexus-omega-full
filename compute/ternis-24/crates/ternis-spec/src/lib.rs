//! TERNIS-24 Specification v0.1
//!
//! Single Source of Truth for state mapping, encoding rules and IR.

pub mod errors;
pub mod ir;
pub mod state;

pub use errors::{Result, TernisError};
pub use ir::TernisGroup;
pub use state::*;
