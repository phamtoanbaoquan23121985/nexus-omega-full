# TERNIS-24 Numerical Contract v0.1

**Status**: Locked for Gate B

## 1. Baseline Scale Model (v0.1)

**Per-output-channel Scale** is the only scale model supported in v0.1.

\[
Y_{m,n} = \alpha_n \sum_{k=0}^{K-1} A_{m,k}\, T_{k,n}
\]

Where:
- \( A \in \mathbb{Z}^{M \times K} \)  (activations, typically int8/int16)
- \( T \in \{-1,0,+1\}^{K \times N} \)  with Exactly-2 non-zeros per group of 4 along K
- \( \alpha_n \) is a floating-point scale for output channel \( n \)

### Consequences

- Integer accumulation can be performed fully before multiplying by \(\alpha_n\).
- A single scale multiply per output element is sufficient.
- Per-group scale is **out of scope** for v0.1 and requires a separate contract.

## 2. Accumulator Rules

| Stage                    | Type   | Rule                                      |
|--------------------------|--------|-------------------------------------------|
| Reference verification   | `i64`  | Must not overflow for legal inputs        |
| Production scalar kernel | `i32`  | May saturate or check according to policy |
| Final output             | `f32`  | `(acc as f32) * alpha_n`                  |

## 3. Exact Equality Requirement (Gate B)

For any legal input:

\[
Y_{\text{packed}} = Y_{\text{dense}}
\]

- Comparison is performed on the **integer accumulator** before scaling, or on the final `f32` after identical scaling.
- **No tolerance / epsilon** is allowed for the integer path.
- This is the Oracle that all future SIMD/GPU kernels must match.

## 4. Tail / Padding Contract

- Logical dimension `K_logical` may not be a multiple of 4.
- Physical dimension `K_physical = ceil(K_logical / 4) * 4`.
- Activations beyond `K_logical` are defined as 0.
- Weight groups still obey Exactly-2 even on the padded region.
- Contribution of any non-zero weight that multiplies a zero activation is zero → correct by construction.

## 5. Overflow Policy (Reference)

The Independent Dense Reference and Packed Scalar Kernel both accumulate in `i64`.
If an intermediate value cannot be represented in `i64`, the test must fail (this indicates an unrealistically large test case, not a kernel bug).

## 6. Future Extension (not in v0.1)

Per-group scale:

\[
Y_{m,n} = \sum_g \alpha_{g,n} \sum_{k \in g} A_{m,k} T_{k,n}
\]

requires a different accumulation order and is deferred.
