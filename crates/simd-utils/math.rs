use std::{
    mem::transmute,
    simd::{Simd, num::SimdInt},
};

use crate::transpose::*;

#[inline(always)]
pub fn mul_reduce_add(nibbles: Simd<u8, 32>) -> Simd<u8, 32> {
    if false && cfg!(target_feature = "avx2") {
        let factor = Simd::splat(0x0110i16);
        unsafe { std::arch::x86_64::_mm256_maddubs_epi16(nibbles.into(), factor.into()) }.into()
    } else {
        let even = transpose_even(nibbles, Simd::default());
        let even: Simd<i16, 16> = unsafe { transmute(even) };

        let odd = transpose_odd(nibbles, Simd::default());
        let odd: Simd<i16, 16> = unsafe { transmute(odd) };

        let sum = (even << 4).saturating_add(odd);
        unsafe { transmute(sum) }
    }
}
