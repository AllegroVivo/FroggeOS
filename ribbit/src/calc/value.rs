// The values Ribbit works with, and the variables that hold them.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use core::fmt;
use core::str::FromStr;
use super::error::Error;

// A value that the language works with.
#[derive(Clone)]
pub enum Value {
    Boolean(bool),
    Char(u8),
    String(Rc<String>),
    Byte(u8),
    SByte(i8),
    Int16(i16),
    UInt16(u16),
    Int32(i32),
    UInt32(u32),
    Int64(i64),
    UInt64(u64),
    Single(f32),
    Double(f64),
    Literal(i64),       // a number written in code - stored as i64 until its proper type can be inferred
    Real(f64),          // a decimal number written literally in code
}

impl Value {
    pub(super) fn type_of(&self) -> Type {
        match self {
            Value::Boolean(_) => Type::Boolean,
            Value::Char(_) => Type::Char,
            Value::String(_) => Type::String,
            Value::Byte(_) => Type::Byte,
            Value::SByte(_) => Type::SByte,
            Value::Int16(_) => Type::Int16,
            Value::UInt16(_) => Type::UInt16,
            Value::Int32(_) => Type::Int32,
            Value::UInt32(_) => Type::UInt32,
            Value::Int64(_) | Value::Literal(_) => Type::Int64,
            Value::UInt64(_) => Type::UInt64,
            Value::Single(_) => Type::Single,
            Value::Double(_) | Value::Real(_) => Type::Double,
        }
    }

    pub fn type_name(&self) -> &'static str {
        self.type_of().name()
    }

    // The number in an integer value.
    pub(super) fn integer(&self) -> Option<i128> {
        Some(match *self {
            Value::Byte(n) => n.into(),
            Value::SByte(n) => n.into(),
            Value::Int16(n) => n.into(),
            Value::UInt16(n) => n.into(),
            Value::Int32(n) => n.into(),
            Value::UInt32(n) => n.into(),
            Value::Int64(n) | Value::Literal(n) => n.into(),
            Value::UInt64(n) => n.into(),
            _ => return None,
        })
    }

    // The number as a floating point value.
    pub(super) fn float(&self) -> Option<f64> {
        match *self {
            Value::Single(x) => Some(x.into()),
            Value::Double(x) | Value::Real(x) => Some(x),
            _ => None,
        }
    }

    // The number in an integer value, or a mistake a `place`.
    pub(super) fn number<'a>(&self, place: &'static str) -> Result<i128, Error<'a>> {
        self.integer().ok_or_else(|| Error::WrongType { place, wanted: "Int64", found: self.type_name() })
    }

    // A number of this value's type if it fits.
    pub(super) fn with(&self, n: i128) -> Option<Value> {
        match self {
            Value::Literal(_) => i64::try_from(n).ok().map(Value::Literal),
            value => value.type_of().integer(n),
        }
    }

    // This value as type `ty`.
    pub(super) fn into_type(self, ty: Type) -> Value {
        let literal = matches!(self, Value::Literal(_) | Value::Real(_));
        let converts = literal || self.type_of().common(ty) == Some(ty);
        match (self.integer(), self.float()) {
            (Some(n), _) if converts => ty.integer(n).unwrap_or(self),
            (_, Some(n)) if converts => ty.float(n).unwrap_or(self),
            _ => self,
        }
    }

    // This value, stored as type `ty` under `name`.
    pub(super) fn store(self, ty: Type, name: &str) -> Result<Value, Error<'_>> {
        match self.into_type(ty) {
            value if value.type_of() == ty => Ok(value),
            Value::Literal(_) if ty.range().is_some() => Err(Error::OutOfRange(ty)),
            Value::Real(_) if ty == Type::Single => Err(Error::OutOfRange(ty)),
            value => Err(Error::VariableType { name, wanted: ty.name(), found: value.type_name() }),
        }
    }

    pub(super) fn int64<'a>(self, place: &'static str) -> Result<i64, Error<'a>> {
        match self.into_type(Type::Int64) {
            Value::Int64(n) => Ok(n),
            value => Err(Error::WrongType { place, wanted: "Int64", found: value.type_name() }),
        }
    }

    pub(super) fn boolean<'a>(self, place: &'static str) -> Result<bool, Error<'a>> {
        match self {
            Value::Boolean(b) => Ok(b),
            _ => Err(Error::WrongType { place, wanted: "Boolean", found: self.type_name() }),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Boolean(true) => write!(f, "True"),
            Value::Boolean(false) => write!(f, "False"),
            Value::Char(c) => write!(f, "{}", *c as char),
            Value::String(s) => write!(f, "{}", s),
            Value::UInt64(n) => write!(f, "{}", n),
            Value::Single(x) => write_float(f, &shortest(*x), 9),
            Value::Double(x) | Value::Real(x) => write_float(f, &shortest(*x), 17),
            number => write!(f, "{}", number.integer().unwrap_or_default() as i64)
        }
    }
}

// Number `x` in exponential format with the fewest digits that read back as `x`.
fn shortest<T: fmt::LowerExp + FromStr + PartialEq>(x: T) -> String {
    let e = format!("{:e}", x);
    let digits = e.split('e').next().unwrap_or_default().bytes().filter(u8::is_ascii_digit).count();
    let rounded = format!("{:.*e}", digits.saturating_sub(1), x);
    if rounded.parse::<T>().ok() == Some(x) { rounded } else { e }
}

// Writes a floating point number out.
fn write_float(f: &mut fmt::Formatter<'_>, e: &str, max: i32) -> fmt::Result {
    let (sign, e) = match e.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", e),
    };
    let Some((mantissa, exponent)) = e.split_once('e') else {
        return write!(f, "{}{}", sign, if e == "inf" { "Infinity" } else { e });
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits = mantissa.replace('.', "");
    if exponent < -4 || exponent >= max {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        let exponent_sign = if exponent < 0 { "-" } else { "+" };
        write!(f, "{}{}{}{}E{}{:02}", sign, first, point, rest, exponent_sign, exponent.abs())
    } else if exponent < 0 {
        let width = digits.len() + (-exponent - 1) as usize;
        write!(f, "{}0.{:0>width$}", sign, digits, width = width)
    } else if digits.len() > exponent as usize + 1 {
        let (whole, fraction) = digits.split_at(exponent as usize + 1);
        write!(f, "{}{}.{}", sign, whole, fraction)
    } else {
        write!(f, "{}{:0<width$}", sign, digits, width = exponent as usize + 1)
    }
}

// Available types to declare a variable with.
#[derive(Clone, Copy, PartialEq)]
pub enum Type {
    Boolean,
    Char,
    String,
    Byte,
    SByte,
    Int16,
    UInt16,
    Int32,
    UInt32,
    Int64,
    UInt64,
    Single,
    Double,
}

const INTEGERS: [Type; 8] = [
    Type::Byte,
    Type::SByte,
    Type::Int16,
    Type::UInt16,
    Type::Int32,
    Type::UInt32,
    Type::Int64,
    Type::UInt64
];

impl Type {
    pub(super) fn name(self) -> &'static str {
        match self {
            Type::Boolean => "Boolean",
            Type::Char => "Char",
            Type::String => "String",
            Type::Byte => "Byte",
            Type::SByte => "SByte",
            Type::Int16 => "Int16",
            Type::UInt16 => "UInt16",
            Type::Int32 => "Int32",
            Type::UInt32 => "UInt32",
            Type::Int64 => "Int64",
            Type::UInt64 => "UInt64",
            Type::Single => "Single",
            Type::Double => "Double",
        }
    }

    // Whether this is a floating point type.
    pub(super) fn is_float(self) -> bool {
        matches!(self, Type::Single | Type::Double)
    }

    // Whether this is a number type.
    pub(super) fn is_number(self) -> bool {
        INTEGERS.contains(&self) || self.is_float()
    }

    // The value of a variable declared with no assignment.
    pub(super) fn zero(self) -> Option<Value> {
        match self {
            Type::Boolean => Some(Value::Boolean(false)),
            Type::Char => Some(Value::Char(0)),
            Type::String => None,
            number => number.integer(0),
        }
    }

    // The smallest and largest values an integer type can hold.
    pub(super) fn range(self) -> Option<(i128, i128)> {
        Some(match self {
            Type::Byte => (0, u8::MAX.into()),
            Type::SByte => (i8::MIN.into(), i8::MAX.into()),
            Type::Int16 => (i16::MIN.into(), i16::MAX.into()),
            Type::UInt16 => (0, u16::MAX.into()),
            Type::Int32 => (i32::MIN.into(), i32::MAX.into()),
            Type::UInt32 => (0, u32::MAX.into()),
            Type::Int64 => (i64::MIN.into(), i64::MAX.into()),
            Type::UInt64 => (0, u64::MAX.into()),
            _ => return None,
        })
    }

    // The value of this integer type that holds `n`, if it fits. Rounded for floats.
    pub(super) fn integer(self, n: i128) -> Option<Value> {
        Some(match self {
            Type::Byte => Value::Byte(n.try_into().ok()?),
            Type::SByte => Value::SByte(n.try_into().ok()?),
            Type::Int16 => Value::Int16(n.try_into().ok()?),
            Type::UInt16 => Value::UInt16(n.try_into().ok()?),
            Type::Int32 => Value::Int32(n.try_into().ok()?),
            Type::UInt32 => Value::UInt32(n.try_into().ok()?),
            Type::Int64 => Value::Int64(n.try_into().ok()?),
            Type::UInt64 => Value::UInt64(n.try_into().ok()?),
            Type::Single => Value::Single(n as f32),
            Type::Double => Value::Double(n as f64),
            _ => return None,
        })
    }

    // The value of this float type that holds `x`.
    pub(super) fn float(self, x: f64) -> Option<Value> {
        match self {
            Type::Single if x.is_finite() && (x as f32).is_infinite() => None,
            Type::Single => Some(Value::Single(x as f32)),
            Type::Double => Some(Value::Double(x)),
            _ => None,
        }
    }

    // `n` brought into this integer type's range by keeping its low bits.
    pub(super) fn wrap(self, n: i128) -> i128 {
        let (min, max) = self.range().unwrap_or_default();
        (n.wrapping_sub(min) & (max - min)) + min
    }

    // The smallest number type that will hold every value of both types.
    pub(super) fn common(self, other: Type) -> Option<Type> {
        match (self, other) {
            _ if !(self.is_number() && other.is_number()) => None,
            (Type::Double, _) | (_, Type::Double) => Some(Type::Double),
            (Type::Single, _) | (_, Type::Single) => Some(Type::Single),
            _ => {
                let ((a_min, a_max), (b_min, b_max)) = (self.range()?, other.range()?);
                INTEGERS.into_iter().find(|ty| {
                    ty.range().is_some_and(|(min, max)| min <= a_min.min(b_min) && max >= a_max.max(b_max))
                })
            },
        }
    }
}

// A single declared variable.
pub struct Variable {
    pub value: Value,
    pub constant: bool,
}

// All declared variables by name.
pub type Variables = BTreeMap<String, Variable>;
