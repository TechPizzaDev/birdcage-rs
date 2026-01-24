use std::simd::{
    LaneCount, Mask, Simd, SupportedLaneCount,
    cmp::{SimdOrd, SimdPartialOrd},
    num::SimdUint,
    simd_swizzle, u8x32,
};

enum UuidLength {
    X32,
    X36,
}

#[inline(never)]
pub fn parse_uuid(input: &[u8]) -> Result<u128, usize> {
    let (len, bytes) = match (input.len(), input) {
        (32, s) => (UuidLength::X32, u8x32::from_slice(s)),

        // TODO: add url to code borrowed from uuid crate

        // Hyphenated UUIDs may be wrapped in various ways:
        //  1. `{UUID}` for braced UUIDs
        //  2. `urn:uuid:UUID` for URNs
        //  3. `UUID` for a regular hyphenated UUID
        (36, s) => {
            // The indexes we're interested in are:
            // uuid     : 936da01f-9abd-4d9d-80c7-02af85c822a8
            //            |   |   ||   ||   ||   ||   |   |
            // hyphens  : |   |   8|  13|  18|  23|   |   |
            // positions: 0   4    9   14   19   24  28  32

            // Move hyphens to front so they can be extracted and checked.
            // This conveniently arranges contiguous data for use later.
            let hyphens_data: Simd<u8, 16> = simd_swizzle!(
                Simd::<u8, 16>::from_slice(&s[8..]),
                [0, 5, 10, 15, 1, 2, 3, 4, 6, 7, 8, 9, 11, 12, 13, 14]
            );

            let hyphens = u32::from_le_bytes(hyphens_data.extract::<0, 4>().into());
            if hyphens != u32::from_le_bytes([b'-'; 4]) {
                return Err(non_hyphen_err(hyphens.to_le_bytes()));
            }

            let mut tmp = [0u8; 32];
            hyphens_data.copy_to_slice(&mut tmp[4..]); // write whole vector to tmp
            tmp[0..8].copy_from_slice(&s[0..8]); // overwrite hyphen part
            tmp[20..32].copy_from_slice(&s[24..36]); // copy remaining tail
            (UuidLength::X36, u8x32::from_array(tmp))
        }
        (len, _) => return Err(len),
    };

    match decode_hex_x32(bytes) {
        Ok(bytes) => Ok(u128::from_le_bytes(bytes)),
        Err(mask) => Err(mask_to_index(len, mask.first_set().unwrap())),
    }
}

const fn mask_to_index(len: UuidLength, first_set: usize) -> usize {
    if let UuidLength::X32 = len {
        return first_set;
    }

    if let UuidLength::X36 = len {
        let a = (first_set >= 8) as usize;
        let b = (first_set >= 13) as usize;
        let c = (first_set >= 18) as usize;
        let d = (first_set >= 23) as usize;
        first_set + a + b + c + d
    } else {
        unreachable!()
    }
}

const fn non_hyphen_err(s: [u8; 4]) -> usize {
    if s[0] != b'-' {
        8
    } else if s[1] != b'-' {
        13
    } else if s[2] != b'-' {
        18
    } else {
        23
    }
}

// TODO: add url to code borrowed from .NET hex parsing

#[inline(always)]
pub fn decode_hex_x32(data: u8x32) -> Result<[u8; 16], Mask<i8, 32>> {
    let nibbles = decode_nibbles(data);

    // Any high bit is a sign that input is not a valid hex data
    let mask = SimdUint::saturating_add(nibbles, Simd::splat(0x7F - 15)).simd_gt(Simd::splat(0x7F));
    if mask.any() {
        // Input is invalid hex data
        return Err(mask);
    }

    let output = crate::math::mul_reduce_add(nibbles);
    let (even, _) = output.deinterleave(output);
    Ok(even.extract::<0, 16>().to_array())
}

#[inline(always)]
pub fn decode_nibbles<const N: usize>(data: Simd<u8, N>) -> Simd<u8, N>
where
    LaneCount<N>: SupportedLaneCount,
{
    // Based on "Algorithm #3"
    // https://github.com/WojciechMula/toys/blob/9e5ba6530bb2ab2e3ba1223a5f683ef78b647182/simd-parse-hex/geoff_algorithm.cpp
    // by Geoff Langdale and Wojciech Mula
    // Move digits '0'..'9' into range 0xf6..0xff.
    let t1 = data + Simd::splat(0xFF - b'9');

    // And then correct the range to 0xf0..0xf9.
    // All other bytes become less than 0xf0.
    let t2 = SimdUint::saturating_sub(t1, Simd::splat(6));

    // Convert into uppercase 'a'..'f' => 'A'..'F' and
    // move hex letter 'A'..'F' into range 0..5.
    let t3 = (data & Simd::splat(0xDF)) - Simd::splat(b'A');

    // And correct the range into 10..15.
    // The non-hex letters bytes become greater than 0x0f.
    let t4 = SimdUint::saturating_add(t3, Simd::splat(10));

    // Convert '0'..'9' into nibbles 0..9. Non-digit bytes become
    // greater than 0x0f. Finally choose the result: either valid nibble (0..9/10..15)
    // or some byte greater than 0x0f.
    Simd::simd_min(t2 - Simd::splat(0xF0), t4)
}
