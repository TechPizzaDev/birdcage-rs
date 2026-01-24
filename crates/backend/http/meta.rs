use simd_json::{
    TryTypeError, ValueType,
    prelude::{TypedScalarValue, TypedValue, ValueAsScalar, ValueIntoString, ValueTryAsScalar},
    tape::Value,
};

pub fn non_null<'a, 'b>(value: Value<'a, 'b>) -> Option<Value<'a, 'b>> {
    if value.is_null() { None } else { Some(value) }
}

pub fn into_str<'input>(value: Value<'_, 'input>) -> Result<&'input str, TryTypeError> {
    value.into_string().ok_or(TryTypeError {
        expected: ValueType::String,
        got: value.value_type(),
    })
}

pub fn parse_u64(value: Value<'_, '_>) -> Result<u64, TryTypeError> {
    match value.as_str() {
        Some(str) => str.parse::<u64>().map_err(|_| TryTypeError {
            expected: ValueType::U64,
            got: ValueType::String,
        }),
        None => value.try_as_u64(),
    }
}

pub fn parse_some_u64(value: Value<'_, '_>) -> Result<Option<u64>, TryTypeError> {
    if value.is_null() {
        Ok(None)
    } else {
        parse_u64(value).map(Option::Some)
    }
}
