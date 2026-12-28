//! Rewrites the graph of the separation model so that it needs less memory, with the same result.
//!
//! The export has a fixed window of eight seconds, for which one attention over time takes 60 bands
//! × 8 heads × 801 × 801 values, 1.2 GB, more than once. The bands do not depend on each other, so
//! they can go one part after the other. The weights stay in the original file, which the new graph
//! refers to.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, Read, Seek},
    path::Path,
};

const BANDS: usize = 60;
const PARTS: usize = 10;
/// Tensors from this size on stay in the original file.
const LARGE: u64 = 1024;
const SIZES: &str = "parts_of_bands";

// Fields of the messages in onnx.proto that matter here.
const MODEL_GRAPH: u64 = 7;
const GRAPH_NODE: u64 = 1;
const GRAPH_INITIALIZER: u64 = 5;
const TENSOR_RAW: u64 = 9;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("ONNX file: {what}"))
}

// ---- protobuf ----

fn varint(r: &mut impl Read) -> io::Result<Option<u64>> {
    let mut v = 0u64;
    for i in 0..10 {
        let mut b = [0u8];
        if r.read(&mut b)? == 0 {
            return if i == 0 { Ok(None) } else { Err(bad("ends in a number")) };
        }
        v |= u64::from(b[0] & 127) << (7 * i);
        if b[0] < 128 {
            return Ok(Some(v));
        }
    }
    Err(bad("number too long"))
}
enum Value {
    Number(u64),
    Bytes(u64),
    Fixed(Vec<u8>),
}
/// Number and value of the next field. The content of [`Value::Bytes`] is still to be read.
fn field(r: &mut impl Read) -> io::Result<Option<(u64, Value)>> {
    let Some(key) = varint(r)? else { return Ok(None) };
    let mut fixed = |n| {
        let mut b = vec![0u8; n];
        r.read_exact(&mut b).map(|_| b)
    };
    Ok(Some((
        key >> 3,
        match key & 7 {
            0 => Value::Number(varint(r)?.ok_or_else(|| bad("ends in a field"))?),
            1 => Value::Fixed(fixed(8)?),
            2 => Value::Bytes(varint(r)?.ok_or_else(|| bad("ends in a field"))?),
            5 => Value::Fixed(fixed(4)?),
            _ => return Err(bad("unknown kind of field")),
        },
    )))
}
fn bytes(r: &mut impl Read, n: u64) -> io::Result<Vec<u8>> {
    let mut b = Vec::new();
    if r.take(n).read_to_end(&mut b)? as u64 == n { Ok(b) } else { Err(bad("ends in a field")) }
}
fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v > 127 {
        out.push(v as u8 | 128);
        v >>= 7
    }
    out.push(v as u8);
}
fn put_number(out: &mut Vec<u8>, f: u64, v: u64) {
    put_varint(out, f << 3);
    put_varint(out, v)
}
fn put(out: &mut Vec<u8>, f: u64, b: &[u8]) {
    put_varint(out, f << 3 | 2);
    put_varint(out, b.len() as u64);
    out.extend_from_slice(b)
}
fn copy(out: &mut Vec<u8>, r: &mut impl Read, f: u64, v: Value) -> io::Result<()> {
    match v {
        Value::Number(n) => put_number(out, f, n),
        Value::Bytes(n) => {
            let b = bytes(r, n)?;
            put(out, f, &b)
        }
        Value::Fixed(b) => {
            put_varint(out, f << 3 | if b.len() == 8 { 1 } else { 5 });
            out.extend(b)
        }
    }
    Ok(())
}

// ---- graph ----

struct Node {
    raw: Vec<u8>,
    inputs: Vec<String>,
    outputs: Vec<String>,
    name: String,
    op: String,
}
impl Node {
    fn read(raw: Vec<u8>) -> io::Result<Self> {
        let (mut inputs, mut outputs, mut name, mut op) =
            (vec![], vec![], String::new(), String::new());
        let mut r = &raw[..];
        while let Some((f, v)) = field(&mut r)? {
            let Value::Bytes(n) = v else { continue };
            let b = bytes(&mut r, n)?;
            let text = || String::from_utf8(b).map_err(|_| bad("name"));
            match f {
                1 => inputs.push(text()?),
                2 => outputs.push(text()?),
                3 => name = text()?,
                4 => op = text()?,
                _ => {}
            }
        }
        Ok(Self { raw, inputs, outputs, name, op })
    }
}
fn put_node(out: &mut Vec<u8>, op: &str, inputs: &[&str], outputs: &[String], axis: Option<i64>) {
    let mut n = Vec::new();
    for i in inputs {
        put(&mut n, 1, i.as_bytes())
    }
    for o in outputs {
        put(&mut n, 2, o.as_bytes())
    }
    put(&mut n, 3, format!("parts/{}", outputs[0]).as_bytes());
    put(&mut n, 4, op.as_bytes());
    if let Some(a) = axis {
        let mut at = Vec::new();
        put(&mut at, 1, b"axis");
        put_number(&mut at, 3, a as u64);
        put_number(&mut at, 20, 2);
        put(&mut n, 5, &at);
    }
    put(out, GRAPH_NODE, &n);
}
/// Attention over time comes first in each pair of layers.
fn over_time(name: &str) -> bool {
    let mut p = name.split('/').skip(1);
    p.next().and_then(|l| l.strip_prefix("layers.")).is_some_and(|l| l.ends_with(".0"))
        && name.ends_with("/attend/Softmax")
}

/// The graph of `model` with attention over time in parts, or `None` if it is not built as
/// expected. Its large tensors refer to `model`, so the session has to be told the folder of that
/// file.
pub fn in_parts(model: &Path) -> io::Result<Option<Vec<u8>>> {
    let name = model.file_name().and_then(|n| n.to_str()).ok_or_else(|| bad("file name"))?;
    let file = File::open(model)?;
    let length = file.metadata()?.len();
    let mut r = BufReader::new(file);
    let (mut out, mut graph, mut nodes) = (vec![], vec![], vec![]);
    while let Some((f, v)) = field(&mut r)? {
        let Value::Bytes(size) = v else {
            copy(&mut out, &mut r, f, v)?;
            continue;
        };
        if f != MODEL_GRAPH {
            copy(&mut out, &mut r, f, v)?;
            continue;
        }
        let end = r.stream_position()?.saturating_add(size);
        // Weights are skipped, so nothing else would notice.
        if end > length {
            return Err(bad("incomplete"));
        }
        while r.stream_position()? < end {
            let Some((f, v)) = field(&mut r)? else { return Err(bad("ends in the graph")) };
            match (f, v) {
                (GRAPH_NODE, Value::Bytes(n)) => nodes.push(Node::read(bytes(&mut r, n)?)?),
                (GRAPH_INITIALIZER, Value::Bytes(n)) => {
                    let t = tensor(&mut r, n, name)?;
                    put(&mut graph, GRAPH_INITIALIZER, &t)
                }
                (f, v) => copy(&mut graph, &mut r, f, v)?,
            }
        }
    }
    let Some(new) = split(&nodes) else { return Ok(None) };
    // The sizes of the parts.
    let mut t = Vec::new();
    put_number(&mut t, 1, PARTS as u64);
    put_number(&mut t, 2, 7);
    put(&mut t, 8, SIZES.as_bytes());
    put(&mut t, TENSOR_RAW, &((BANDS / PARTS) as i64).to_le_bytes().repeat(PARTS));
    put(&mut graph, GRAPH_INITIALIZER, &t);
    graph.extend(new);
    put(&mut out, MODEL_GRAPH, &graph);
    Ok(Some(out))
}
fn tensor(r: &mut (impl Read + Seek), size: u64, file: &str) -> io::Result<Vec<u8>> {
    let end = r.stream_position()? + size;
    let mut t = Vec::new();
    while r.stream_position()? < end {
        match field(r)?.ok_or_else(|| bad("ends in a tensor"))? {
            (TENSOR_RAW, Value::Bytes(n)) if n >= LARGE => {
                for (k, v) in [
                    ("location", file.to_string()),
                    ("offset", r.stream_position()?.to_string()),
                    ("length", n.to_string()),
                ] {
                    let mut e = Vec::new();
                    put(&mut e, 1, k.as_bytes());
                    put(&mut e, 2, v.as_bytes());
                    put(&mut t, 13, &e);
                }
                // Data location: external.
                put_number(&mut t, 14, 1);
                r.seek_relative(i64::try_from(n).map_err(|_| bad("size"))?)?;
            }
            (f, v) => copy(&mut t, r, f, v)?,
        }
    }
    Ok(t)
}
/// MatMul → Softmax → MatMul becomes Split → [`PARTS`] times the same → Concat.
fn split(nodes: &[Node]) -> Option<Vec<u8>> {
    let made: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .flat_map(|(i, n)| n.outputs.iter().map(move |o| (o.as_str(), i)))
        .collect();
    let mut used: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        for x in &n.inputs {
            used.entry(x).or_default().push(i)
        }
    }
    // `None`: leave out.
    let mut new: HashMap<usize, Option<Vec<u8>>> = HashMap::new();
    for (i, soft) in
        nodes.iter().enumerate().filter(|(_, n)| n.op == "Softmax" && over_time(&n.name))
    {
        let first = *made.get(soft.inputs.first()?.as_str())?;
        let [last] = used.get(soft.outputs.first()?.as_str())?[..] else { return None };
        let (a, z) = (&nodes[first], &nodes[last]);
        if a.op != "MatMul"
            || z.op != "MatMul"
            || used[soft.inputs[0].as_str()].len() != 1
            || z.inputs.first() != soft.outputs.first()
        {
            return None;
        }
        let ([q, k], [_, v], [to]) = (&a.inputs[..], &z.inputs[..], &z.outputs[..]) else {
            return None;
        };
        let at = |what: &str, i: usize| format!("{to}.{what}{i}");
        let mut b = Vec::new();
        for (x, what) in [(q, "q"), (k, "k"), (v, "v")] {
            put_node(
                &mut b,
                "Split",
                &[x, SIZES],
                &(0..PARTS).map(|i| at(what, i)).collect::<Vec<_>>(),
                Some(0),
            )
        }
        for i in 0..PARTS {
            put_node(&mut b, "MatMul", &[&at("q", i), &at("k", i)], &[at("m", i)], None);
            put_node(&mut b, "Softmax", &[&at("m", i)], &[at("s", i)], Some(-1));
            put_node(&mut b, "MatMul", &[&at("s", i), &at("v", i)], &[at("o", i)], None);
        }
        let parts: Vec<String> = (0..PARTS).map(|i| at("o", i)).collect();
        put_node(
            &mut b,
            "Concat",
            &parts.iter().map(String::as_str).collect::<Vec<_>>(),
            std::slice::from_ref(to),
            Some(0),
        );
        new.extend([(first, None), (i, None), (last, Some(b))]);
    }
    if new.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        match new.remove(&i) {
            None => put(&mut out, GRAPH_NODE, &n.raw),
            Some(Some(b)) => out.extend(b),
            Some(None) => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(layer: &str) -> Vec<u8> {
        let (mut m, mut g) = (Vec::new(), Vec::new());
        put_number(&mut m, 1, 8);
        let mut node = |op: &str, i: &[&str], o: &str, name: &str| {
            let mut n = Vec::new();
            for i in i {
                put(&mut n, 1, i.as_bytes())
            }
            put(&mut n, 2, o.as_bytes());
            put(&mut n, 3, name.as_bytes());
            put(&mut n, 4, op.as_bytes());
            put(&mut g, GRAPH_NODE, &n);
        };
        node("MatMul", &["q", "k"], "m", "a");
        node("Softmax", &["m"], "s", &format!("/{layer}/layers.0.0/attend/Softmax"));
        node("MatMul", &["s", "v"], "o", "b");
        node("Add", &["o", "w"], "y", "c");
        let mut t = Vec::new();
        put(&mut t, 8, b"w");
        put(&mut t, TENSOR_RAW, &[7; 5000]);
        put(&mut g, GRAPH_INITIALIZER, &t);
        put(&mut m, MODEL_GRAPH, &g);
        m
    }
    fn fields(mut b: &[u8]) -> Vec<(u64, Vec<u8>)> {
        let mut out = vec![];
        while let Some((f, v)) = field(&mut b).unwrap() {
            out.push((
                f,
                match v {
                    Value::Bytes(n) => bytes(&mut b, n).unwrap(),
                    Value::Number(n) => n.to_string().into_bytes(),
                    Value::Fixed(b) => b,
                },
            ))
        }
        out
    }

    #[test]
    fn attention_in_parts_with_the_weights_in_the_old_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("model.onnx");
        let old = model("layers.0.0");
        std::fs::write(&p, &old).unwrap();
        let new = in_parts(&p).unwrap().unwrap();
        assert!(new.len() < 4000, "{}", new.len());
        let m = fields(&new);
        assert_eq!(m[0], (1, b"8".to_vec()));
        let g = fields(&m[1].1);
        let nodes: Vec<Node> = g
            .iter()
            .filter(|f| f.0 == GRAPH_NODE)
            .map(|f| Node::read(f.1.clone()).unwrap())
            .collect();
        assert_eq!(nodes.iter().filter(|n| n.op == "Softmax").count(), PARTS);
        assert_eq!(
            nodes
                .iter()
                .map(|n| n.op.as_str())
                .filter(|o| !["MatMul", "Softmax"].contains(o))
                .collect::<Vec<_>>(),
            ["Split", "Split", "Split", "Concat", "Add"]
        );
        assert!(
            nodes.iter().any(|n| n.op == "Concat" && n.outputs == ["o"] && n.inputs.len() == PARTS)
        );
        // Where the tensor says that it is, there it is.
        let t = fields(&g.iter().find(|f| f.0 == GRAPH_INITIALIZER).unwrap().1);
        let at: HashMap<String, String> = t
            .iter()
            .filter(|f| f.0 == 13)
            .map(|f| {
                let e = fields(&f.1);
                (
                    String::from_utf8(e[0].1.clone()).unwrap(),
                    String::from_utf8(e[1].1.clone()).unwrap(),
                )
            })
            .collect();
        let offset: usize = at["offset"].parse().unwrap();
        assert_eq!(
            (at["location"].as_str(), at["length"].as_str(), &old[offset..offset + 5000]),
            ("model.onnx", "5000", &[7u8; 5000][..])
        );
        assert!(old[offset - 1] != 7 && t.contains(&(14, b"1".to_vec())));
    }
    #[test]
    fn other_models_are_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("model.onnx");
        std::fs::write(&p, model("layers.0.1")).unwrap();
        assert!(in_parts(&p).unwrap().is_none());
        let whole = model("layers.0.0");
        for n in [1, 30, 200, whole.len() - 1] {
            std::fs::write(&p, &whole[..n]).unwrap();
            assert!(in_parts(&p).is_err(), "{n}")
        }
    }
}
