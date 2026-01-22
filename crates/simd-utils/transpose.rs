use std::simd::{LaneCount, Simd, SimdElement, SupportedLaneCount, Swizzle};

const fn transpose<const N: usize>(second: bool) -> [usize; N] {
    let mut idx = [0; N];
    let mut i = 0;
    let offset = second as usize;
    while i < N {
        idx[i + 0] = offset + i;
        idx[i + 1] = offset + i + N;
        i += 2;
    }
    idx
}

#[inline(always)]
pub fn transpose_odd<T, const N: usize>(first: Simd<T, N>, second: Simd<T, N>) -> Simd<T, N>
where
    LaneCount<N>: SupportedLaneCount,
    T: SimdElement,
{
    struct Odd;
    impl<const N: usize> Swizzle<N> for Odd {
        const INDEX: [usize; N] = transpose::<N>(true);
    }
    Odd::concat_swizzle(first, second)
}

#[inline(always)]
pub fn transpose_even<T, const N: usize>(first: Simd<T, N>, second: Simd<T, N>) -> Simd<T, N>
where
    LaneCount<N>: SupportedLaneCount,
    T: SimdElement,
{
    struct Even;
    impl<const N: usize> Swizzle<N> for Even {
        const INDEX: [usize; N] = transpose::<N>(false);
    }
    Even::concat_swizzle(first, second)
}
