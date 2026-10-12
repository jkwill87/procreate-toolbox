//! Minimal reader for Apple `NSKeyedArchiver` binary plists, which is how
//! Procreate stores `Document.archive`. Adapted from silicate's `ns_archive`.

use plist::{Dictionary, Uid, Value};

use crate::{Error, Result};

pub struct KeyedArchive {
    objects: Vec<Value>,
    root: Uid,
}

impl KeyedArchive {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let value = Value::from_reader(std::io::Cursor::new(bytes))?;
        let mut dict = match value {
            Value::Dictionary(d) => d,
            _ => return Err(Error::Archive("archive is not a dictionary".into())),
        };
        let objects = match dict.remove("$objects") {
            Some(Value::Array(a)) => a,
            _ => return Err(Error::Archive("missing $objects".into())),
        };
        let root = dict
            .get("$top")
            .and_then(Value::as_dictionary)
            .and_then(|top| top.get("root"))
            .and_then(Value::as_uid)
            .copied()
            .ok_or_else(|| Error::Archive("missing $top.root".into()))?;
        Ok(Self { objects, root })
    }

    pub fn root(&self) -> Result<Object<'_>> {
        self.object(self.root)?.ok_or_else(|| Error::Archive("root object is null".into()))
    }

    fn resolve(&self, uid: Uid) -> Result<Option<&Value>> {
        let index = uid.get() as usize;
        let value = self.objects.get(index).ok_or_else(|| Error::Archive(format!("dangling reference {index}")))?;
        Ok(match value {
            Value::String(s) if index == 0 && s == "$null" => None,
            other => Some(other),
        })
    }

    fn object(&self, uid: Uid) -> Result<Option<Object<'_>>> {
        Ok(match self.resolve(uid)? {
            Some(Value::Dictionary(dict)) => Some(Object { archive: self, dict }),
            Some(_) => return Err(Error::Archive("expected an object".into())),
            None => None,
        })
    }
}

/// A keyed object inside the archive, with typed accessors that follow UIDs.
#[derive(Clone, Copy)]
pub struct Object<'a> {
    archive: &'a KeyedArchive,
    dict: &'a Dictionary,
}

impl<'a> Object<'a> {
    pub fn class_name(&self) -> Option<&'a str> {
        let uid = self.dict.get("$class")?.as_uid()?;
        let class = self.archive.resolve(*uid).ok()??.as_dictionary()?;
        class.get("$classname")?.as_string()
    }

    /// Resolves `key`, following a UID if present. Missing keys and `$null` both yield `None`.
    fn value(&self, key: &str) -> Result<Option<&'a Value>> {
        match self.dict.get(key) {
            None => Ok(None),
            Some(Value::Uid(uid)) => self.archive.resolve(*uid),
            Some(v) => Ok(Some(v)),
        }
    }

    pub fn get<T: Decode<'a>>(&self, key: &str) -> Result<Option<T>> {
        match self.value(key)? {
            None => Ok(None),
            Some(v) => T::decode(self.archive, v).map(Some).map_err(|e| e.context(key)),
        }
    }

    pub fn require<T: Decode<'a>>(&self, key: &str) -> Result<T> {
        self.get(key)?.ok_or_else(|| Error::Archive(format!("missing required key `{key}`")))
    }
}

pub trait Decode<'a>: Sized {
    fn decode(archive: &'a KeyedArchive, value: &'a Value) -> Result<Self>;
}

fn mismatch(expected: &str) -> Error {
    Error::Archive(format!("expected {expected}"))
}

impl<'a> Decode<'a> for bool {
    fn decode(_: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        match value {
            Value::Boolean(b) => Ok(*b),
            Value::Integer(i) => Ok(i.as_signed() != Some(0)),
            _ => Err(mismatch("boolean")),
        }
    }
}

impl<'a> Decode<'a> for i64 {
    fn decode(_: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        match value {
            Value::Integer(i) => i.as_signed().or_else(|| i.as_unsigned().map(|u| u as i64)).ok_or_else(|| mismatch("integer")),
            Value::Real(r) => Ok(*r as i64),
            Value::Boolean(b) => Ok(*b as i64),
            _ => Err(mismatch("integer")),
        }
    }
}

impl<'a> Decode<'a> for u32 {
    fn decode(archive: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        u32::try_from(i64::decode(archive, value)?).map_err(|_| mismatch("u32"))
    }
}

impl<'a> Decode<'a> for f64 {
    fn decode(_: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        match value {
            Value::Real(r) => Ok(*r),
            Value::Integer(i) => i.as_signed().map(|i| i as f64).ok_or_else(|| mismatch("number")),
            _ => Err(mismatch("number")),
        }
    }
}

impl<'a> Decode<'a> for f32 {
    fn decode(archive: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        f64::decode(archive, value).map(|v| v as f32)
    }
}

impl<'a> Decode<'a> for &'a [u8] {
    fn decode(_: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        match value {
            Value::Data(d) => Ok(d),
            Value::Dictionary(d) => match d.get("NS.data") {
                Some(Value::Data(d)) => Ok(d),
                _ => Err(mismatch("data")),
            },
            _ => Err(mismatch("data")),
        }
    }
}

impl<'a> Decode<'a> for String {
    fn decode(archive: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        match value {
            Value::String(s) => Ok(s.clone()),
            Value::Dictionary(d) => match d.get("NS.string") {
                Some(Value::String(s)) => Ok(s.clone()),
                Some(Value::Uid(uid)) => match archive.resolve(*uid)? {
                    Some(v) => String::decode(archive, v),
                    None => Err(mismatch("string")),
                },
                _ => Err(mismatch("string")),
            },
            _ => Err(mismatch("string")),
        }
    }
}

impl<'a> Decode<'a> for Object<'a> {
    fn decode(archive: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        match value {
            Value::Dictionary(dict) => Ok(Object { archive, dict }),
            _ => Err(mismatch("object")),
        }
    }
}

/// An `NSArray`: resolves every element of `NS.objects`.
impl<'a> Decode<'a> for Vec<Object<'a>> {
    fn decode(archive: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        let items = value.as_dictionary().and_then(|d| d.get("NS.objects")).and_then(Value::as_array).ok_or_else(|| mismatch("array"))?;
        items
            .iter()
            .filter_map(|item| match item {
                Value::Uid(uid) => archive.object(*uid).transpose(),
                Value::Dictionary(dict) => Some(Ok(Object { archive, dict })),
                _ => Some(Err(mismatch("array element"))),
            })
            .collect()
    }
}

/// A `CGSize` string such as `"{1515, 1433}"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeString(pub u32, pub u32);

impl<'a> Decode<'a> for SizeString {
    fn decode(archive: &'a KeyedArchive, value: &'a Value) -> Result<Self> {
        let s = String::decode(archive, value)?;
        let inner = s.trim().trim_start_matches('{').trim_end_matches('}');
        let mut parts = inner.split(',').map(|p| p.trim().parse::<f64>());
        match (parts.next(), parts.next(), parts.next()) {
            (Some(Ok(w)), Some(Ok(h)), None) if w >= 0.0 && h >= 0.0 => Ok(SizeString(w.round() as u32, h.round() as u32)),
            _ => Err(Error::Archive(format!("invalid size string {s:?}"))),
        }
    }
}
