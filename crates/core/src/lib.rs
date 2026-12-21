//! Structure and trajectory parsing shared by the server and the browser.
pub mod outputs;
pub mod elements;
pub mod structure;
pub use structure::{parse, Frame};
