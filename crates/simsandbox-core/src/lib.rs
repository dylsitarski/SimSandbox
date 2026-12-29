//! # simsandbox-core
//!
//! The SimSandbox kernel. It knows how to connect, schedule and observe
//! models; it contains no physics. Every simulation is wrapped as a
//! [`Block`](block::Block) and connected through unit-checked ports.
//!
//! Layout:
//! - [`units`]: SI dimensions and unit conversion, checked at connect time.
//! - [`block`]: the Block contract (required trait + optional capabilities)
//!   and the speed/accuracy labels every method carries.
//! - [`graph`]: the model graph of Blocks and connections.
//! - [`fusion`]: groups of equation Blocks solved together as one system.
//! - [`events`]: guards on a Block's state crossed within a step, located
//!   and cut there (ADR 0117).
//! - [`loops`]: direct feedthrough ordered and algebraic loops solved
//!   (ADR 0040).
//! - [`sim`]: the co-simulation master and the kernel-owned state store.
//! - [`registry`]: block types by name, for loading models from files.
//! - [`reading`]: which files a model may read, and from which folder
//!   (ADR 0092).
//! - [`table`]: populations of rows owned by the kernel (ADR 0034).
//! - [`random`]: counter-based random numbers (ADR 0034).

pub mod block;
pub mod clock;
pub mod error;
pub mod events;
pub mod fusion;
pub mod graph;
pub mod labels;
pub mod loops;
pub mod parallel;
pub mod random;
pub mod reading;
pub mod registry;
pub mod sim;
pub mod table;
pub mod units;

pub use error::{Result, SimError};
