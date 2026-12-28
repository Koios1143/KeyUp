//! Generates JSON Schema from the `model!` declarations in kara-core, for the OpenAPI document.
//! This keeps the document consistent with the types without adding a dependency to kara-core.
use proc_macro2::{TokenStream, TokenTree};
use serde_json::{Map, Value, json};
use std::{env, fs, path::Path};
use syn::{Attribute, Expr, Fields, GenericArgument, Item, Lit, Meta, PathArguments, Type};

fn main() {
    let root = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let src = Path::new(&root).join("../kara-core/src");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed=build.rs");
    // rust-embed embeds this folder in release builds; it may not exist yet.
    println!("cargo:rerun-if-changed={}", Path::new(&root).join("../../web/dist").display());

    let mut schemas = Map::new();
    let mut files: Vec<_> = fs::read_dir(&src)
        .expect("kara-core/src")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    for f in files {
        println!("cargo:rerun-if-changed={}", f.display());
        let text = fs::read_to_string(&f).expect("read kara-core source");
        let Ok(file) = syn::parse_file(&text) else { continue };
        for item in file.items {
            if let Item::Macro(m) = item
                && m.mac.path.is_ident("model")
            {
                let (tokens, union) = normalise(m.mac.tokens);
                match syn::parse2::<Item>(tokens) {
                    Ok(Item::Struct(s)) => {
                        schemas.insert(s.ident.to_string(), object(&s.fields, &s.attrs));
                    }
                    Ok(Item::Enum(e)) => {
                        let v = if union {
                            let one: Vec<Value> = e
                                .variants
                                .iter()
                                .map(|v| {
                                    let mut o = object(&v.fields, &v.attrs);
                                    let tag = snake(&v.ident.to_string());
                                    o["properties"]["type"] = json!({ "const": tag });
                                    if let Some(r) = o["required"].as_array_mut() {
                                        r.insert(0, json!("type"));
                                    }
                                    o["title"] = json!(tag);
                                    o
                                })
                                .collect();
                            json!({ "oneOf": one, "discriminator": { "propertyName": "type" } })
                        } else {
                            json!({ "type": "string", "enum": e.variants.iter().map(|v| snake(&v.ident.to_string())).collect::<Vec<_>>() })
                        };
                        schemas.insert(e.ident.to_string(), described(v, &e.attrs));
                    }
                    _ => println!(
                        "cargo:warning=cannot parse a model! declaration in {}",
                        f.display()
                    ),
                }
            }
        }
    }
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("schemas.json");
    fs::write(out, Value::Object(schemas).to_string()).expect("write schemas.json");
}

/// `pub union X` → `pub enum X`, and reports whether it was a union.
fn normalise(ts: TokenStream) -> (TokenStream, bool) {
    let mut union = false;
    let out = ts
        .into_iter()
        .map(|t| match t {
            TokenTree::Ident(i) if i == "union" => {
                union = true;
                TokenTree::Ident(proc_macro2::Ident::new("enum", i.span()))
            }
            t => t,
        })
        .collect();
    (out, union)
}

fn doc(attrs: &[Attribute]) -> Option<String> {
    let lines: Vec<String> = attrs
        .iter()
        .filter_map(|a| match &a.meta {
            Meta::NameValue(nv) if nv.path.is_ident("doc") => match &nv.value {
                Expr::Lit(l) => match &l.lit {
                    Lit::Str(s) => Some(s.value().trim().to_string()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}
fn described(mut v: Value, attrs: &[Attribute]) -> Value {
    if let Some(d) = doc(attrs) {
        v["description"] = json!(d);
    }
    v
}
fn object(fields: &Fields, attrs: &[Attribute]) -> Value {
    let (mut props, mut required) = (Map::new(), vec![]);
    for f in fields {
        let Some(name) = f.ident.as_ref().map(|i| i.to_string()) else { continue };
        if !is_option(&f.ty) {
            required.push(json!(name));
        }
        props.insert(name, described(schema(&f.ty), &f.attrs));
    }
    described(json!({ "type": "object", "properties": props, "required": required }), attrs)
}
fn is_option(t: &Type) -> bool {
    matches!(t, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Option"))
}
fn args(a: &PathArguments) -> Vec<Value> {
    match a {
        PathArguments::AngleBracketed(a) => a
            .args
            .iter()
            .filter_map(|g| if let GenericArgument::Type(t) = g { Some(schema(t)) } else { None })
            .collect(),
        _ => vec![],
    }
}
fn schema(t: &Type) -> Value {
    match t {
        Type::Tuple(t) => {
            let items: Vec<Value> = t.elems.iter().map(schema).collect();
            json!({ "type": "array", "minItems": items.len(), "maxItems": items.len(), "prefixItems": items })
        }
        Type::Path(p) => {
            let Some(seg) = p.path.segments.last() else { return json!({}) };
            let mut a = args(&seg.arguments);
            match seg.ident.to_string().as_str() {
                "String" | "Id" => json!({ "type": "string" }),
                "bool" => json!({ "type": "boolean" }),
                "f32" | "f64" | "UnixMs" => json!({ "type": "number" }),
                "u8" | "u16" | "u32" | "u64" | "usize" => {
                    json!({ "type": "integer", "minimum": 0 })
                }
                "i8" | "i16" | "i32" | "i64" => json!({ "type": "integer" }),
                "Vec" => json!({ "type": "array", "items": a.pop().unwrap_or(json!({})) }),
                "Box" => a.pop().unwrap_or(json!({})),
                "Option" => json!({ "anyOf": [a.pop().unwrap_or(json!({})), { "type": "null" }] }),
                "BTreeMap" | "HashMap" => {
                    json!({ "type": "object", "additionalProperties": a.pop().unwrap_or(json!({})) })
                }
                other => json!({ "$ref": format!("#/components/schemas/{other}") }),
            }
        }
        _ => json!({}),
    }
}
fn snake(s: &str) -> String {
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            o.push('_');
        }
        o.extend(c.to_lowercase());
    }
    o
}
