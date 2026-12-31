//! Gate C Benchmark Suite comparing:
//! 1. Storage footprint & compression ratio (Compact 1.25 bpw, Native 2.00 bpw, Ternary 2-bit dense 2.00 bpw, INT8 dense 8.00 bpw)
//! 2. Decode overhead (bit-serial Compact vs 40-bit chunked Compact vs Native vs Ternary 2-bit)
//! 3. Compute kernel latency (`portable` vs selected SIMD `avx2`/`neon` vs INT8 dense)
//! 4. End-to-end (decode + compute)

use std::hint::black_box;
use std::time::Instant;
use ternis_codec::{
    compact_to_native, decode_compact, decode_compact_fast, decode_native, encode_compact,
    encode_native,
};
use ternis_kernels::{
    dot_compact_fused_i64, portable::PortableKernel, select_kernel, TernisKernel,
};

fn lcg_next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state
}

fn bench_ns<F: FnMut()>(iters: usize, mut f: F) -> f64 {
    let start = Instant::now();
    for _ in 0..iters {
        f();
    }
    start.elapsed().as_nanos() as f64 / iters as f64
}

/// Pack ternary {-1, 0, +1} weights into 2 bits per weight (4 weights / byte).
/// Encoding: 0 -> 0b00, +1 -> 0b01, -1 -> 0b10.
fn pack_ternary_2bit(weights: &[i8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(weights.len().div_ceil(4));
    for chunk in weights.chunks(4) {
        let mut byte = 0u8;
        for (i, &w) in chunk.iter().enumerate() {
            let code = match w {
                1 => 0b01u8,
                -1 => 0b10u8,
                _ => 0b00u8,
            };
            byte |= code << (6 - i * 2);
        }
        out.push(byte);
    }
    out
}

fn dot_ternary_2bit_i64(packed: &[u8], activations: &[i32]) -> i64 {
    let mut acc = 0i64;
    for (bi, &byte) in packed.iter().enumerate() {
        let base = bi * 4;
        for i in 0..4 {
            let code = (byte >> (6 - i * 2)) & 0b11;
            let a = activations[base + i] as i64;
            match code {
                0b01 => acc += a,
                0b10 => acc -= a,
                _ => {}
            }
        }
    }
    acc
}

fn dot_int8_dense_i64(weights: &[i8], activations: &[i32]) -> i64 {
    let mut acc = 0i64;
    for (&w, &a) in weights.iter().zip(activations.iter()) {
        acc += (w as i64) * (a as i64);
    }
    acc
}

fn main() {
    let num_groups = 65_536usize;
    let num_weights = num_groups * 4;
    let iters = 200usize;
    let mut seed = 0xCAFE_BABE_1234_5678u64;

    let ids: Vec<u8> = (0..num_groups)
        .map(|_| (lcg_next(&mut seed) % 24) as u8)
        .collect();
    let compact = encode_compact(&ids).unwrap();
    let groups = decode_compact(&compact, num_groups, 1.0).unwrap();
    let native = encode_native(&groups).unwrap();
    let activations: Vec<i32> = (0..num_weights)
        .map(|_| ((lcg_next(&mut seed) >> 48) as i32) - 32768)
        .collect();

    // Expand to dense ternary / INT8 weights for fair exact-equality baselines.
    let mut dense_w = vec![0i8; num_weights];
    for (gi, g) in groups.iter().enumerate() {
        let base = gi * 4;
        dense_w[base + g.p1 as usize] = g.s1;
        dense_w[base + g.p2 as usize] = g.s2;
    }
    let ternary_2bit = pack_ternary_2bit(&dense_w);

    println!("=== TERNIS-24 Gate C Benchmark ({num_groups} groups = {num_weights} weights, {iters} iters) ===");
    println!("\n--- Storage Footprint ---");
    for (name, bytes) in [
        ("Compact (5-bit/grp)", compact.len()),
        ("Native (8-bit/grp)", native.len()),
        ("Ternary 2-bit dense", ternary_2bit.len()),
        ("INT8 dense", dense_w.len()),
    ] {
        let bpw = (bytes * 8) as f64 / num_weights as f64;
        let ratio = dense_w.len() as f64 / bytes as f64;
        println!(
            "{name:<22} {:>7} bytes  ({bpw:.2} bpw, {ratio:.2}x vs INT8)",
            bytes
        );
    }

    let t_compact_serial = bench_ns(iters, || {
        black_box(decode_compact(black_box(&compact), num_groups, 1.0).unwrap());
    });
    let t_compact_fast = bench_ns(iters, || {
        black_box(decode_compact_fast(black_box(&compact), num_groups, 1.0).unwrap());
    });
    let t_native = bench_ns(iters, || {
        black_box(decode_native(black_box(&native), 1.0).unwrap());
    });
    let t_transcode = bench_ns(iters, || {
        black_box(compact_to_native(black_box(&compact), num_groups).unwrap());
    });

    println!("\n--- Codec Decode / Transcode ---");
    println!(
        "decode_compact (bit-serial): {:>9.1} us  ({:.2} M groups/s)",
        t_compact_serial / 1e3,
        num_groups as f64 / (t_compact_serial / 1e3)
    );
    println!(
        "decode_compact_fast (40b):   {:>9.1} us  ({:.2} M groups/s)  [{:.2}x vs serial]",
        t_compact_fast / 1e3,
        num_groups as f64 / (t_compact_fast / 1e3),
        t_compact_serial / t_compact_fast
    );
    println!(
        "decode_native (8b):          {:>9.1} us  ({:.2} M groups/s)  [{:.2}x vs serial]",
        t_native / 1e3,
        num_groups as f64 / (t_native / 1e3),
        t_compact_serial / t_native
    );
    println!(
        "compact_to_native (LUT):     {:>9.1} us  ({:.2} M groups/s)",
        t_transcode / 1e3,
        num_groups as f64 / (t_transcode / 1e3)
    );

    let portable = PortableKernel;
    let simd = select_kernel();

    let t_portable = bench_ns(iters * 10, || {
        black_box(portable.dot_i64(black_box(&groups), black_box(&activations)));
    });
    let t_simd = bench_ns(iters * 10, || {
        black_box(simd.dot_i64(black_box(&groups), black_box(&activations)));
    });
    let t_ternary_2bit = bench_ns(iters * 10, || {
        black_box(dot_ternary_2bit_i64(
            black_box(&ternary_2bit),
            black_box(&activations),
        ));
    });
    let t_int8 = bench_ns(iters * 10, || {
        black_box(dot_int8_dense_i64(
            black_box(&dense_w),
            black_box(&activations),
        ));
    });

    println!("\n--- Compute Kernel dot_i64 ---");
    println!(
        "portable (IR):               {:>9.1} us  ({:.2} M groups/s)",
        t_portable / 1e3,
        num_groups as f64 / (t_portable / 1e3)
    );
    println!(
        "{:<28} {:>9.1} us  ({:.2} M groups/s)  [{:.2}x vs portable]",
        format!("{} (IR):", simd.kernel_name()),
        t_simd / 1e3,
        num_groups as f64 / (t_simd / 1e3),
        t_portable / t_simd
    );
    println!(
        "ternary 2-bit dense:         {:>9.1} us  ({:.2} M groups/s)",
        t_ternary_2bit / 1e3,
        num_groups as f64 / (t_ternary_2bit / 1e3)
    );
    println!(
        "INT8 dense:                  {:>9.1} us  ({:.2} M groups/s)",
        t_int8 / 1e3,
        num_groups as f64 / (t_int8 / 1e3)
    );

    let t_fused = bench_ns(iters * 10, || {
        black_box(
            dot_compact_fused_i64(black_box(&compact), num_groups, black_box(&activations))
                .unwrap(),
        );
    });

    println!("\n--- End-to-End (Decode + Compute) ---");
    println!(
        "Compact fused (0-alloc):     {:>9.1} us  ({:.2} M groups/s)  [{:.2}x vs unfused]",
        t_fused / 1e3,
        num_groups as f64 / (t_fused / 1e3),
        (t_compact_fast + t_simd) / t_fused
    );
    println!(
        "Compact fast + {:<12}: {:>9.1} us",
        simd.kernel_name(),
        (t_compact_fast + t_simd) / 1e3
    );
    println!(
        "Native + {:<18}: {:>9.1} us",
        simd.kernel_name(),
        (t_native + t_simd) / 1e3
    );
    println!(
        "Ternary 2-bit dense:         {:>9.1} us",
        t_ternary_2bit / 1e3
    );
    println!("INT8 dense:                  {:>9.1} us", t_int8 / 1e3);

    // Exact equality checks across all implementations.
    let ref_acc = dot_int8_dense_i64(&dense_w, &activations);
    assert_eq!(ref_acc, dot_ternary_2bit_i64(&ternary_2bit, &activations));
    assert_eq!(ref_acc, portable.dot_i64(&groups, &activations));
    assert_eq!(ref_acc, simd.dot_i64(&groups, &activations));
    assert_eq!(
        ref_acc,
        dot_compact_fused_i64(&compact, num_groups, &activations).unwrap()
    );
    println!(
        "\nExact equality verified: INT8 == Ternary2b == portable == {} == fused (acc={ref_acc})",
        simd.kernel_name()
    );
}
