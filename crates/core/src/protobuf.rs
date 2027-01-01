//! Just enough protobuf to look at single fields of a message without a
//! description. https://protobuf.dev/programming-guides/encoding/

use crate::record::Unreadable;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed,
}

/// The first field with this number, if there is one.
pub fn field(message: &[u8], wanted: u64) -> Result<Option<Value<'_>>, Unreadable> {
    let mut rest = message;
    while !rest.is_empty() {
        let key = number(&mut rest)?;
        let value = match key & 7 {
            0 => Value::Number(number(&mut rest)?),
            1 => fixed(&mut rest, 8)?,
            2 => {
                let length = usize::try_from(number(&mut rest)?).map_err(|_| Unreadable)?;
                Value::Bytes(take(&mut rest, length)?)
            }
            5 => fixed(&mut rest, 4)?,
            _ => return Err(Unreadable),
        };
        if key >> 3 == wanted {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// The message inside this field.
pub fn message(outer: &[u8], wanted: u64) -> Result<Option<&[u8]>, Unreadable> {
    match field(outer, wanted)? {
        Some(Value::Bytes(bytes)) => Ok(Some(bytes)),
        Some(_) => Err(Unreadable),
        None => Ok(None),
    }
}

/// The number in this field. Protobuf leaves out zeros.
pub fn count(outer: &[u8], wanted: u64) -> Result<u64, Unreadable> {
    match field(outer, wanted)? {
        Some(Value::Number(number)) => Ok(number),
        Some(_) => Err(Unreadable),
        None => Ok(0),
    }
}

pub fn number(rest: &mut &[u8]) -> Result<u64, Unreadable> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = take(rest, 1)?[0];
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(value);
        }
    }
    Err(Unreadable)
}

fn take<'a>(rest: &mut &'a [u8], length: usize) -> Result<&'a [u8], Unreadable> {
    let (taken, left) = rest.split_at_checked(length).ok_or(Unreadable)?;
    *rest = left;
    Ok(taken)
}

fn fixed<'a>(rest: &mut &'a [u8], length: usize) -> Result<Value<'a>, Unreadable> {
    take(rest, length).map(|_| Value::Fixed)
}

/// Writes messages for made-up records.
#[cfg(test)]
pub mod write {
    pub fn number(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        while value >= 0x80 {
            out.push(value as u8 | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
        out
    }

    pub fn count(field: u64, value: u64) -> Vec<u8> {
        [number(field << 3), number(value)].concat()
    }

    pub fn bytes(field: u64, value: impl AsRef<[u8]>) -> Vec<u8> {
        let value = value.as_ref();
        [&number(field << 3 | 2), &number(value.len() as u64), value].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_fields_behind_others() {
        let data = [
            write::bytes(1, "text"),
            vec![0x15, 1, 2, 3, 4],
            write::count(3, 300),
        ]
        .concat();
        assert_eq!(message(&data, 1), Ok(Some(&b"text"[..])));
        assert_eq!(count(&data, 3), Ok(300));
        assert_eq!(count(&data, 4), Ok(0));
    }

    #[test]
    fn a_cut_message_is_an_error() {
        let data = write::bytes(1, "text");
        assert_eq!(field(&data[..3], 2), Err(Unreadable));
        assert_eq!(field(&[0x80], 2), Err(Unreadable));
    }
}
