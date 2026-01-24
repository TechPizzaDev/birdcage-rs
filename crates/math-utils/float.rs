// Based on .NET source:
//   https://github.com/dotnet/runtime/blob/8fafcb3251a3d2ccde36612a2eab47e9ae8ebe2b/src/libraries/System.Private.CoreLib/src/System/Math.cs#L1662-L1719

const I32_MAX_VALUE_OFFSET: f64 = (i32::MAX as f64) + 1.0;
const U32_MAX_VALUE_OFFSET: f64 = (u32::MAX as f64) + 1.0;

const TWO63: f64 = I32_MAX_VALUE_OFFSET * U32_MAX_VALUE_OFFSET;
const TWO64: f64 = U32_MAX_VALUE_OFFSET * U32_MAX_VALUE_OFFSET;

#[derive(Debug, Clone, PartialEq)]
pub enum FloatToIntError {
    Underflow,
    Overflow,
    NaN,
}

pub trait FloatToInt<Int>: Sized {
    const LOW: Self;
    const HIGH: Self;

    unsafe fn to_int_unchecked(self) -> Int;

    fn to_int_checked(self) -> Result<Int, FloatToIntError>
    where
        Self: PartialOrd,
    {
        // Note that this expression also works properly for val = NaN case
        match (self > Self::LOW, self < Self::HIGH) {
            (true, true) => Ok(unsafe { self.to_int_unchecked() }),
            (false, true) => Err(FloatToIntError::Underflow),
            (true, false) => Err(FloatToIntError::Overflow),
            (false, false) => Err(FloatToIntError::NaN),
        }
    }
}

impl FloatToInt<i32> for f64 {
    const LOW: Self = -I32_MAX_VALUE_OFFSET - (1 as f64);
    const HIGH: Self = I32_MAX_VALUE_OFFSET;

    unsafe fn to_int_unchecked(self) -> i32 {
        unsafe { f64::to_int_unchecked(self) }
    }
}

impl FloatToInt<u32> for f64 {
    const LOW: Self = -1.0;
    const HIGH: Self = U32_MAX_VALUE_OFFSET;

    unsafe fn to_int_unchecked(self) -> u32 {
        unsafe { f64::to_int_unchecked(self) }
    }
}

impl FloatToInt<i64> for f64 {
    // We need to compare with the very next double to TWO63. 0x402 is epsilon to get us there.
    const LOW: Self = -TWO63 - (0x402 as f64);
    const HIGH: Self = TWO63;

    unsafe fn to_int_unchecked(self) -> i64 {
        unsafe { f64::to_int_unchecked(self) }
    }
}

impl FloatToInt<u64> for f64 {
    const LOW: Self = -1.0;
    const HIGH: Self = TWO64;

    unsafe fn to_int_unchecked(self) -> u64 {
        unsafe { f64::to_int_unchecked(self) }
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches::assert_matches;

    use super::*;

    #[test]
    fn roundtrip_32() {
        let zero: Result<i32, _> = (0 as f64).to_int_checked();
        assert_matches!(zero, Ok(0));

        let min: Result<i32, _> = (i32::MIN as f64).to_int_checked();
        assert_matches!(min, Ok(i32::MIN));
        let min: Result<u32, _> = (u32::MIN as f64).to_int_checked();
        assert_matches!(min, Ok(u32::MIN));

        let max: Result<i32, _> = (i32::MAX as f64).to_int_checked();
        assert_matches!(max, Ok(i32::MAX));
        let max: Result<u32, _> = (u32::MAX as f64).to_int_checked();
        assert_matches!(max, Ok(u32::MAX));
    }

    #[test]
    fn roundtrip_64() {
        let zero: Result<i64, _> = (0 as f64).to_int_checked();
        assert_matches!(zero, Ok(0));

        // 64 bit integers are not exactly representable in f64
        let min: Result<i64, _> = (-TWO63 + 0x201 as f64).to_int_checked();
        assert_matches!(min, Ok(-9223372036854774784));
        let min: Result<u64, _> = (u64::MIN as f64).to_int_checked();
        assert_matches!(min, Ok(u64::MIN));

        let max: Result<i64, _> = (TWO63 - 0x201 as f64).to_int_checked();
        assert_matches!(max, Ok(9223372036854774784));
        let max: Result<u64, _> = (TWO64 - 0x402 as f64).to_int_checked();
        assert_matches!(max, Ok(18446744073709549568));
    }

    macro_rules! check_err32 {
        ($expected: expr, $constant: ident, $offset: expr) => {
            let val: Result<i32, _> = (i32::$constant as f64 + $offset).to_int_checked();
            assert_eq!(val, $expected);
            let val: Result<u32, _> = (u32::$constant as f64 + $offset).to_int_checked();
            assert_eq!(val, $expected);
        };
    }

    macro_rules! check_err64 {
        ($expected: expr, $constant: ident, $offset: expr) => {
            let val: Result<i64, _> = (i64::$constant as f64 + $offset).to_int_checked();
            assert_eq!(val, $expected);
            let val: Result<u64, _> = (u64::$constant as f64 + $offset).to_int_checked();
            assert_eq!(val, $expected);
        };
    }

    #[test]
    fn overflow() {
        check_err32!(Err(FloatToIntError::Overflow), MAX, 1.0);
        check_err64!(Err(FloatToIntError::Overflow), MAX, 1.0);

        check_err32!(Err(FloatToIntError::Overflow), MIN, f64::INFINITY);
        check_err64!(Err(FloatToIntError::Overflow), MIN, f64::INFINITY);
    }

    #[test]
    fn underflow() {
        check_err32!(Err(FloatToIntError::Underflow), MIN, -(1 as f64));
        check_err64!(Err(FloatToIntError::Underflow), MIN, -(0x401 as f64));

        check_err32!(Err(FloatToIntError::Underflow), MAX, f64::NEG_INFINITY);
        check_err64!(Err(FloatToIntError::Underflow), MAX, f64::NEG_INFINITY);
    }

    #[test]
    fn nan() {
        check_err32!(Err(FloatToIntError::NaN), MIN, f64::NAN);
        check_err64!(Err(FloatToIntError::NaN), MIN, f64::NAN);
    }
}
