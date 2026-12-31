# TERNIS-24 Packing Specification v0.1

**Status**: Locked (Architecture Freeze)  
**Date**: 2026-12-31  
**Scope**: Binary encoding, Intermediate Representation, Tail handling, Scale metadata

## 1. Design Goals

- Exactly **1.25 bits per weight** in Compact mode
- Exactly **2 bits per weight** in Native mode
- Bit-exact encode/decode
- Portable across CPU / GPU / NPU / DSP without vendor sparse hardware
- Fail-closed on invalid encodings

## 2. Core Mathematical Definition

Each group of 4 consecutive weights is constrained to **exactly 2 non-zero values**.

Possible position pairs (lexicographic order, p1 < p2):

| Index | Positions |
|-------|-----------|
| 0     | 0, 1      |
| 1     | 0, 2      |
| 2     | 0, 3      |
| 3     | 1, 2      |
| 4     | 1, 3      |
| 5     | 2, 3      |

Each selected weight has a sign ∈ {+1, −1}.

Total valid states = 6 × 4 = **24**.

State ID ∈ {0 … 23} = `pos_index × 4 + sign_code`

Sign code mapping:

| Code | t1 | t2 |
|------|----|----|
| 0    | +1 | +1 |
| 1    | +1 | −1 |
| 2    | −1 | +1 |
| 3    | −1 | −1 |

## 3. Compact Encoding (5 bits / group)

### 3.1 Bitstream Rules (Locked)

- Each state is encoded as a **5-bit unsigned integer** (State ID 0–23)
- Bits are written **MSB first**
- The bitstream is **continuous** (no padding between consecutive states)
- The first state begins at **bit 7 of the first byte**
- Subsequent states are written immediately after the previous one
- The decoder **must** support reading across byte boundaries
- Any unused bits in the final byte **must be zero**

### 3.2 Example

State IDs: `0, 1, 2, 3`  
Binary: `00000 00001 00010 00011`

Resulting bitstream (first two full bytes + partial):

```
Byte 0: 0000 0000   (states 0 and start of 1)
Byte 1: 1000 1000   (rest of 1, state 2, start of 3)
Byte 2: 011x xxxx   (rest of 3 + zero padding)
```

## 4. Native Encoding (8 bits / group)

### 4.1 Bit Layout (Locked)

```
Bit:  7 6 5 | 4 3 | 2 | 1 | 0
      POS   | RSV | S1| S2| RSV
```

- **POS** (bits 7–5): position index 0–5
- **RSV** (bits 4–3 and bit 0): **must be 0**
- **S1** (bit 2): sign of first selected weight (0 = +1, 1 = −1)
- **S2** (bit 1): sign of second selected weight (0 = +1, 1 = −1)

### 4.2 Invalid Encodings

- POS ∈ {6, 7} → Invalid
- Any RSV bit ≠ 0 → Invalid

Decoder must reject these cases (fail-closed).

## 5. Intermediate Representation (TERNIS IR)

```rust
pub struct TernisGroup {
    pub p1: u8,    // 0..3
    pub p2: u8,    // 0..3  (p1 < p2)
    pub s1: i8,    // +1 or -1
    pub s2: i8,    // +1 or -1
    pub scale: f32 // group or channel scale
}
```

All compute backends operate only on this IR after decoding.

## 6. Tail Handling (Locked)

When the logical number of weights is not a multiple of 4:

1. Activations are **zero-padded** to the next multiple of 4.
2. Weight groups are still encoded under the Exactly-2 constraint.
3. Non-zero weights that land on padded positions have **no effect** because the corresponding activation is zero.
4. The runtime must distinguish:
   - `logical_dim`  — original dimension
   - `physical_dim` — padded dimension (multiple of 4)

This preserves a uniform encoding without special tail codes.

## 7. Scale Metadata

- Ternary values are only {−1, +1} for the two selected positions.
- A floating-point **scale** must be applied after the integer accumulation.
- Recommended granularities (to be chosen per model):
  - Per-group
  - Per-output-channel
  - Per-tensor (fallback)

Scale is **not** stored inside the 5-bit or 8-bit weight encoding.  
It is stored in a separate scale buffer whose layout is defined by the model metadata.

## 8. Numerical Contract (Summary)

- Accumulation during reference verification uses **i64** to detect overflow.
- Production kernels may use **i32** accumulators under a defined saturation or checked policy.
- Final result = `(i32_or_i64_acc as f32) * scale`

## 9. Compliance Requirements

An implementation claiming TERNIS-24 v0.1 compliance must:

1. Produce bit-exact Compact and Native encodings for all 24 states.
2. Reject every invalid Native encoding.
3. Correctly decode Compact streams that cross byte boundaries.
4. Implement the Scalar Reference Kernel that matches an independent dense ternary reference.
5. Handle tail padding as specified.

---

**Document Status**: Locked for v0.1  
Any change to bit layout, state ordering, or tail rules requires a new version number.
