#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ref {
    pub num: u32,
    pub generation: u16,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dict(pub Vec<(Vec<u8>, Object)>);

#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Null,
    Bool(bool),
    Number(Vec<u8>),
    Text(Vec<u8>),
    Name(Vec<u8>),
    Array(Vec<Object>),
    Dict(Dict),
    Ref(Ref),
    Stream(Dict, Vec<u8>),
}

impl Dict {
    pub fn get(&self, key: &[u8]) -> Option<&Object> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn has(&self, key: &[u8]) -> bool {
        self.get(key).is_some()
    }

    pub fn set(&mut self, key: &[u8], value: Object) {
        match self.0.iter_mut().find(|(name, _)| name == key) {
            Some((_, slot)) => *slot = value,
            None => self.0.push((key.to_vec(), value)),
        }
    }

    pub fn integer(&self, key: &[u8]) -> Option<i64> {
        self.get(key)?.integer()
    }

    pub fn reference(&self, key: &[u8]) -> Option<Ref> {
        self.get(key)?.reference()
    }

    pub fn is_type(&self, name: &[u8]) -> bool {
        self.get(b"Type").is_some_and(|kind| kind.is_name(name))
    }
}

impl Object {
    pub fn integer(&self) -> Option<i64> {
        let Self::Number(raw) = self else {
            return None;
        };

        std::str::from_utf8(raw).ok()?.parse().ok()
    }

    pub fn reference(&self) -> Option<Ref> {
        match self {
            Self::Ref(found) => Some(*found),
            _ => None,
        }
    }

    pub fn dict(&self) -> Option<&Dict> {
        match self {
            Self::Dict(dict) | Self::Stream(dict, _) => Some(dict),
            _ => None,
        }
    }

    pub fn items(&self) -> Option<&[Object]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn is_name(&self, name: &[u8]) -> bool {
        matches!(self, Self::Name(found) if found == name)
    }

    pub fn number(value: i64) -> Self {
        Self::Number(value.to_string().into_bytes())
    }
}
