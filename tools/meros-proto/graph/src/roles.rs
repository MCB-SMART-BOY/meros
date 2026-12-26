use alloc::collections::BTreeMap;
use alloc::string::String;
use core::fmt;
use serde::de::{Error, MapAccess, Visitor};

// An ordinary map decoder would silently replace an earlier target before
// Delivery::check could see it. Different roles may still share a target.
pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct Roles;

    impl<'de> Visitor<'de> for Roles {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object with unique role names")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut roles = BTreeMap::new();
            while let Some((key, target)) = map.next_entry()? {
                if roles.insert(key, target).is_some() {
                    return Err(A::Error::custom("duplicate role name"));
                }
            }
            Ok(roles)
        }
    }
    decoder.deserialize_map(Roles)
}

#[test]
fn duplicate_roles_cannot_overwrite_a_target() {
    use serde::de::value::{Error, MapDeserializer};

    let decode =
        |pairs: [(&str, &str); 2]| deserialize(MapDeserializer::<_, Error>::new(pairs.into_iter()));
    assert!(decode([("to", "missing"), ("to", "a")]).is_err());
    assert!(decode([("to", "a"), ("to", "a")]).is_err());
    assert_eq!(decode([("from", "a"), ("to", "a")]).unwrap().len(), 2);
}
