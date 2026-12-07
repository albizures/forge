use serde::{Deserialize, Serialize};

/// A request in one Workspace: the Workspace Id the CLI chose, flattened next to the request's
/// own fields. It carries no cwd, no path and no marker location; the daemon never selects.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SelectedRecordRequest<T> {
    pub workspace: String,
    #[serde(flatten)]
    pub record: T,
}
// Serde's flattened deserializer can discard fields before the inner request's
// deny_unknown_fields sees them. Extract the Workspace explicitly so that obsolete inputs, such
// as a cwd, are refused rather than ignored.
impl<'de, T: serde::de::DeserializeOwned> Deserialize<'de> for SelectedRecordRequest<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RequestFields;
        impl<'de> serde::de::Visitor<'de> for RequestFields {
            type Value = serde_json::Map<String, serde_json::Value>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object with a Workspace and unique request fields")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Self::Value, M::Error> {
                let mut fields = serde_json::Map::new();
                while let Some((key, value)) = map.next_entry::<String, serde_json::Value>()? {
                    if fields.contains_key(&key) {
                        return Err(serde::de::Error::custom(format!("duplicate field {key}")));
                    }
                    fields.insert(key, value);
                }
                Ok(fields)
            }
        }
        let mut fields = deserializer.deserialize_map(RequestFields)?;
        let workspace = fields
            .remove("workspace")
            .ok_or_else(|| serde::de::Error::missing_field("workspace"))?;
        let workspace = serde_json::from_value(workspace).map_err(serde::de::Error::custom)?;
        let record = serde_json::from_value(serde_json::Value::Object(fields))
            .map_err(serde::de::Error::custom)?;
        Ok(Self { workspace, record })
    }
}

impl<T> SelectedRecordRequest<T> {
    pub fn selected(workspace: impl Into<String>, record: T) -> Self {
        Self {
            workspace: workspace.into(),
            record,
        }
    }
}
