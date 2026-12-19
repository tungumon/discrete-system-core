//! Isolated, deterministically seeded per-block RNG streams backed by ChaCha8.

use std::collections::BTreeMap;

use des_ir::BlockId;
use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;

/// Collection of isolated PRNG streams keyed by [`BlockId`].
#[derive(Clone, Debug)]
pub struct RngStreams {
    master_seed: u64,
    streams: BTreeMap<BlockId, ChaCha8Rng>,
}

impl RngStreams {
    /// Creates a deterministic stream bank derived from `master_seed`.
    pub fn new(master_seed: u64) -> Self {
        Self {
            master_seed,
            streams: BTreeMap::new(),
        }
    }

    /// Returns a mutable handle to the isolated RNG stream for `block`.
    pub fn stream_for(&mut self, block: BlockId) -> &mut ChaCha8Rng {
        let master = self.master_seed;
        self.streams
            .entry(block)
            .or_insert_with(|| ChaCha8Rng::seed_from_u64(mix_seed(master, block.0 as u64)))
    }

    /// Draws a deterministic uniform float in `[0.0, 1.0)` from `block`'s stream.
    pub fn next_f64(&mut self, block: BlockId) -> f64 {
        self.stream_for(block).gen::<f64>()
    }
}

fn mix_seed(master: u64, stream_id: u64) -> u64 {
    let mut z = master.wrapping_add(stream_id.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
