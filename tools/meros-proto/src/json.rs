use serde::de::{self, DeserializeOwned, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::fmt;
use std::io::{self, Read, Write};

pub(crate) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

// Do not materialize an ordinary serde_json::Value until every nested key
// has been checked. Escapes have already been decoded by MapAccess.
struct Unique(Value);

impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(UniqueVisitor)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Unique;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON with unique keys and integer numbers")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Unique, A::Error> {
        let mut values = Map::new();
        while let Some(key) = entries.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(de::Error::custom("duplicate JSON member"));
            }
            values.insert(key, entries.next_value::<Unique>()?.0);
        }
        Ok(Unique(Value::Object(values)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<Unique, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = entries.next_element::<Unique>()? {
            values.push(value.0);
        }
        Ok(Unique(Value::Array(values)))
    }

    fn visit_unit<E>(self) -> Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
    fn visit_bool<E>(self, x: bool) -> Result<Unique, E> {
        Ok(Unique(x.into()))
    }
    fn visit_str<E>(self, x: &str) -> Result<Unique, E> {
        Ok(Unique(x.into()))
    }
    fn visit_u64<E>(self, x: u64) -> Result<Unique, E> {
        Ok(Unique(x.into()))
    }
    fn visit_i64<E>(self, x: i64) -> Result<Unique, E> {
        Ok(Unique(x.into()))
    }
}

/// Read exactly one UTF-8 JSON value through EOF. Limit includes whitespace.
/// Reject duplicate decoded keys, floats, signed zero and out-of-range integers.
/// The concrete application must still validate its contract.
pub fn read_json<T: DeserializeOwned>(reader: impl Read, limit: usize) -> io::Result<T> {
    let mut bytes = Vec::new();
    reader
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("JSON input exceeds byte limit"));
    }
    let unique: Unique = serde_json::from_slice(&bytes).map_err(io::Error::from)?;
    serde_json::from_value(unique.0).map_err(io::Error::from)
}

/// Require a named JSON object even if the target Rust struct would also
/// deserialize from a positional sequence.
pub fn read_object<T: DeserializeOwned>(reader: impl Read, limit: usize) -> io::Result<T> {
    let fields: Map<String, Value> = read_json(reader, limit)?;
    serde_json::from_value(Value::Object(fields)).map_err(io::Error::from)
}

struct Stage {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for Stage {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit - self.bytes.len() {
            return Err(invalid("JSON output exceeds byte limit"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Stage a compact JSON value and validate its encoded bytes before writing.
/// Use integer fields only. In particular, serde_json represents non-finite
/// Rust floats as null, which cannot be distinguished on the wire.
/// A failing destination can have received a prefix. Check the final status.
pub fn write_json(mut writer: impl Write, value: &impl Serialize, limit: usize) -> io::Result<()> {
    let mut stage = Stage {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut stage, value).map_err(io::Error::from)?;
    serde_json::from_slice::<Unique>(&stage.bytes).map_err(io::Error::from)?;
    writer.write_all(&stage.bytes)?;
    writer.flush()
}
