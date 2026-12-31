//! Release inputs are reviewed as written. Do not silently drop duplicate fields.
use anyhow::{ensure, Result};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;
struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Json)
    }
}
struct Json;
impl<'de> Visitor<'de> for Json {
    type Value = Unique;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value without repeated fields")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut items: A) -> Result<Unique, A::Error> {
        let mut out = Map::new();
        while let Some(k) = items.next_key::<String>()? {
            if out.contains_key(&k) {
                return Err(de::Error::custom(format!("Repeated field {k:?}")));
            }
            out.insert(k, items.next_value::<Unique>()?.0);
        }
        Ok(Unique(Value::Object(out)))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Unique, A::Error> {
        let mut out = vec![];
        while let Some(v) = items.next_element::<Unique>()? {
            out.push(v.0);
        }
        Ok(Unique(Value::Array(out)))
    }
    fn visit_unit<E>(self) -> Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
    fn visit_bool<E>(self, v: bool) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_str<E>(self, v: &str) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
}
pub fn object(bytes: &[u8]) -> Result<Value> {
    let Unique(value) = serde_json::from_slice(bytes)?;
    ensure!(value.is_object(), "Expected a JSON object");
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_fields_and_escaped_aliases() {
        for raw in [
            r#"{"a":1,"a":2}"#,
            r#"{"files":[{"id":2,"\u0069d":2}]}"#,
            "[]",
            "true",
            "{}{}",
        ] {
            assert!(object(raw.as_bytes()).is_err());
        }
        let bytes =
            br#"{"values":[null,0,1.25,9223372036854775808,-1,true,{"name":"old"}],"name":"new"}"#;
        assert_eq!(
            object(bytes).unwrap(),
            serde_json::from_slice::<Value>(bytes).unwrap()
        );
    }
}
