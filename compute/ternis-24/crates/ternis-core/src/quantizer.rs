//! Simple quantizer: float weights → Exactly-2 Ternary groups
//! (Training-quality quantizer will come later)

use ternis_spec::{Result, TernisGroup};

/// Convert a slice of 4 float weights into one TernisGroup under Exactly-2 constraint.
/// Chooses the two largest-magnitude positions and quantizes their signs.
pub fn quantize_group4(weights: &[f32; 4], scale: f32) -> Result<TernisGroup> {
    let mut indices = [0usize, 1, 2, 3];
    indices.sort_by(|&a, &b| {
        weights[b]
            .abs()
            .partial_cmp(&weights[a].abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let i1 = indices[0].min(indices[1]) as u8;
    let i2 = indices[0].max(indices[1]) as u8;

    let s1 = if weights[i1 as usize] >= 0.0 {
        1i8
    } else {
        -1i8
    };
    let s2 = if weights[i2 as usize] >= 0.0 {
        1i8
    } else {
        -1i8
    };

    Ok(TernisGroup {
        p1: i1,
        p2: i2,
        s1,
        s2,
        scale,
    })
}

/// Quantize a flat weight vector (will be padded internally if needed)
pub fn quantize_to_ternis_groups(weights: &[f32], scale: f32) -> Result<Vec<TernisGroup>> {
    let n = weights.len();
    let physical = n.div_ceil(4) * 4;
    let mut padded = vec![0.0f32; physical];
    padded[..n].copy_from_slice(weights);

    let mut groups = Vec::with_capacity(physical / 4);
    for chunk in padded.as_chunks::<4>().0 {
        let arr = [chunk[0], chunk[1], chunk[2], chunk[3]];
        groups.push(quantize_group4(&arr, scale)?);
    }
    Ok(groups)
}
