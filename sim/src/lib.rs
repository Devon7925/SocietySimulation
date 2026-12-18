//! Society: an agent-based town on a generated world, in which every desire
//! is derived from a small set of base preferences, and the law is data the
//! townspeople respond to.
//!
//! See docs/DESIGN.md for the architecture. The contracts between modules
//! are the doc comments in each module's `mod.rs`: who owns which field, who
//! moves coin, who wakes people. The v1 code is under `sim/legacy/` (not
//! compiled) for reference while porting.
#![recursion_limit = "256"]
#![allow(clippy::too_many_arguments, clippy::needless_range_loop, clippy::type_complexity)]

pub mod codex;
pub mod expr;
pub mod rng;

pub mod types;
pub mod space;
pub mod firm;
pub mod statute;
pub mod polity;
pub mod scope;
pub mod decide;
pub mod npu;
pub mod agree;

pub mod worldgen;
pub mod economy;
pub mod housing;
pub mod public;
pub mod life;
pub mod law;
pub mod enforce;
pub mod gov;
pub mod demography;
pub mod research;

pub mod forecast;
pub mod stats;
pub mod budget;
pub mod health;
pub mod engine;
pub mod api;
pub mod testkit;
