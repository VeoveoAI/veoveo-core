//! The data-only view of the native engine's generated metadata. The caller
//! retains the original document for signatures, overloads and documentation.
use crate::{Callable, Function, ProfileError};
use serde_json::Value;
use std::collections::BTreeSet;

fn invalid() -> ProfileError {
    ProfileError::Metadata("invalid binding metadata".to_owned())
}

fn nonblank(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.trim().is_empty())
}

/// Collect public callable names and arities from generated Rhai metadata.
/// Overloads share a callable identity but retain distinct native signatures
/// in the input document. An empty module advertises no bindings.
pub fn binding_calls(metadata: &Value) -> Result<BTreeSet<Callable>, ProfileError> {
    let mut pending = vec![(String::new(), metadata)];
    let mut calls = BTreeSet::new();
    while let Some((namespace, value)) = pending.pop() {
        let object = value.as_object().ok_or_else(invalid)?;
        if let Some(functions) = object.get("functions") {
            for function in functions.as_array().ok_or_else(invalid)? {
                let name = function["name"]
                    .as_str()
                    .filter(|name| !name.trim().is_empty())
                    .ok_or_else(invalid)?;
                let arity = function["numParams"]
                    .as_u64()
                    .and_then(|value| usize::try_from(value).ok())
                    .ok_or_else(invalid)?;
                if let Some(params) = function.get("params") {
                    let params = params.as_array().ok_or_else(invalid)?;
                    if params.len() > arity
                        || params.iter().any(|param| {
                            !param.is_object()
                                || ["name", "type"].iter().any(|key| {
                                    param.get(*key).is_some_and(|value| !nonblank(value))
                                })
                        })
                    {
                        return Err(invalid());
                    }
                }
                match function["access"].as_str() {
                    Some("public") => {
                        calls.insert(Callable {
                            namespace: namespace.clone(),
                            function: Function::new(name, arity),
                        });
                    }
                    Some("private") => (),
                    _ => return Err(invalid()),
                }
            }
        }
        if let Some(modules) = object.get("modules") {
            for (name, module) in modules.as_object().ok_or_else(invalid)? {
                if name.trim().is_empty() || name.contains("::") {
                    return Err(invalid());
                }
                let nested = if namespace.is_empty() {
                    name.clone()
                } else {
                    format!("{namespace}::{name}")
                };
                pending.push((nested, module));
            }
        }
        if let Some(types) = object.get("customTypes") {
            for typ in types.as_array().ok_or_else(invalid)? {
                if !nonblank(&typ["typeName"]) || !nonblank(&typ["displayName"]) {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(calls)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn interprets_public_calls_and_absent_bindings() {
        assert!(binding_calls(&json!({})).unwrap().is_empty());
        let metadata = json!({
            "functions":[
                {"name":"read","numParams":0,"access":"public"},
                {"name":"hidden","numParams":1,"access":"private"}
            ],
            "modules":{"nested":{"modules":{"leaf":{"functions":[
                {"name":"read","numParams":1,"access":"public","params":[{"type":"i64"}]}
            ]}}}}
        });
        assert_eq!(
            binding_calls(&metadata).unwrap(),
            BTreeSet::from([
                Callable::global("read", 0),
                Callable {
                    namespace: "nested::leaf".to_owned(),
                    function: Function::new("read", 1)
                },
            ])
        );
    }

    #[test]
    fn refuses_malformed_binding_entries() {
        for metadata in [
            json!(null),
            json!({"functions":{}}),
            json!({"functions":[null]}),
            json!({"functions":[{"name":"x","numParams":0,"access":"unknown"}]}),
            json!({"functions":[{"name":"x","numParams":-1,"access":"public"}]}),
            json!({"functions":[{"name":"x","numParams":0,"access":"public","params":[{}]}]}),
            json!({"functions":[{"name":"x","numParams":1,"access":"public","params":[true]}]}),
            json!({"functions":[{"name":"x","numParams":1,"access":"public","params":[{"type":true}]}]}),
            json!({"modules":[]}),
            json!({"modules":{"x::y":{}}}),
            json!({"modules":{"x":null}}),
            json!({"customTypes":[{}]}),
            json!({"customTypes":[{"typeName":"T","displayName":""}]}),
        ] {
            assert!(binding_calls(&metadata).is_err(), "{metadata}");
        }
    }
}
