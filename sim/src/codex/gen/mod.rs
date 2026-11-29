//! The generator: a seed in, a world's codex out.
use super::*;

/// How large and how strange a world to make.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct GenOptions {
    /// Roughly how many goods (services included). 60 is a small world, 120 a rich one.
    pub goods: u16,
    /// 0..=1: how much of what is generated reaches past the mundane (see `Effect`).
    pub strangeness: f32,
}
impl Default for GenOptions {
    fn default() -> Self { GenOptions { goods: 100, strangeness: 0.5 } }
}

pub fn generate(seed: u64, _opt: GenOptions) -> Codex {
    Codex { seed, ..Codex::default() }
}
