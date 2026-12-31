//! TERNIS Intermediate Representation

/// Decoded group that every compute backend consumes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TernisGroup {
    /// First selected position (0..3)
    pub p1: u8,
    /// Second selected position (0..3), always p1 < p2
    pub p2: u8,
    /// Sign of the weight at p1 (+1 or -1)
    pub s1: i8,
    /// Sign of the weight at p2 (+1 or -1)
    pub s2: i8,
    /// Scale factor applied after integer accumulation
    pub scale: f32,
}

impl TernisGroup {
    pub fn from_state_id(id: u8, scale: f32) -> crate::Result<Self> {
        let (p1, p2, s1, s2) = crate::state::state_from_id(id)?;
        Ok(Self {
            p1,
            p2,
            s1,
            s2,
            scale,
        })
    }

    /// Compute contribution of this group given 4 activations
    #[inline]
    pub fn contribute_i64(&self, a0: i32, a1: i32, a2: i32, a3: i32) -> i64 {
        let acts = [a0, a1, a2, a3];
        let v1 = acts[self.p1 as usize] as i64 * self.s1 as i64;
        let v2 = acts[self.p2 as usize] as i64 * self.s2 as i64;
        v1 + v2
    }
}
