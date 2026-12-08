//! What the Map reads from Morrowind's files, on top of the `tes3` library of Greatness7, which it
//! re-exports: the data folders and archives as the game sees them, the landscape of the Cells and
//! the surfaces of the models.

pub use upstream::{bsa, esp, nif};

pub mod assets;
pub mod land;
pub mod models;
#[cfg(any(test, feature = "write"))]
pub mod write;
