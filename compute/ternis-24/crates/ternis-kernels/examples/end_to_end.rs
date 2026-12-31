//! End-to-end TERNIS-24 example:
//! Real ternary 2:4 weight matrix (N output channels, K inputs with tail)
//! -> encode_compact (1.25 bpw)
//! -> decode_compact_fast
//! -> select_kernel().dot_i64 + per-output-channel scale α_n
//! -> verified exact equality against an Independent Dense Ternary Reference.

use ternis_codec::{decode_compact_fast, encode_compact};
use ternis_kernels::select_kernel;
use ternis_spec::state;

fn main() {
    let k = 14usize; // non-multiple of 4 -> 4 groups/channel, 2 tail zeros on activations
    let num_groups = k.div_ceil(4);
    let padded_k = num_groups * 4;
    let n_out = 4usize;

    // Ternary 2:4 state IDs per output channel
    let weight_state_ids: [[u8; 4]; 4] = [
        [0, 5, 10, 15],
        [3, 7, 11, 19],
        [1, 6, 14, 22],
        [4, 9, 17, 23],
    ];
    let scales = [0.25f32, -0.5, 1.25, 0.125];
    let activations: Vec<i32> = (0..k as i32).map(|i| (i * 3) - 18).collect();

    // Zero-pad activations to padded_k (Numerical Contract §1.4)
    let mut padded_acts = vec![0i32; padded_k];
    padded_acts[..k].copy_from_slice(&activations);

    let kernel = select_kernel();
    println!(
        "=== TERNIS-24 End-to-End (K={k}, N={n_out}, padded_K={padded_k}, kernel={}) ===",
        kernel.kernel_name()
    );

    for ch in 0..n_out {
        // 1. Encode to Compact 5-bit bitstream
        let compact = encode_compact(&weight_state_ids[ch]).expect("encode_compact failed");
        // 2. Decode with fast 40-bit chunked decoder
        let groups = decode_compact_fast(&compact, num_groups, scales[ch])
            .expect("decode_compact_fast failed");
        // 3. Compute exact i64 dot product via selected backend
        let acc_i64 = kernel.dot_i64(&groups, &padded_acts);
        let y_f32 = (acc_i64 as f32) * scales[ch];

        // 4. Independent Dense Ternary Reference
        let mut dense_acc = 0i64;
        for (gi, &id) in weight_state_ids[ch].iter().enumerate() {
            let (p1, p2, s1, s2) = state::state_from_id(id).unwrap();
            let mut block = [0i8; 4];
            block[p1 as usize] = s1;
            block[p2 as usize] = s2;
            for (j, &w) in block.iter().enumerate() {
                let idx = gi * 4 + j;
                if idx < k {
                    dense_acc += activations[idx] as i64 * w as i64;
                }
            }
        }
        let ref_f32 = (dense_acc as f32) * scales[ch];

        assert_eq!(acc_i64, dense_acc, "channel {ch} i64 mismatch");
        assert_eq!(
            y_f32.to_bits(),
            ref_f32.to_bits(),
            "channel {ch} f32 mismatch"
        );
        println!(
            "  ch[{ch}]: compact={} bytes -> acc_i64={acc_i64:>5} (ref={dense_acc:>5}) -> y={y_f32:>8.4} [EXACT OK]",
            compact.len()
        );
    }

    println!("All {n_out} channels matched the Independent Dense Ternary Reference bit-exactly.");
}
