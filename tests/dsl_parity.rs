#[test]
fn javascript_reference_dsl() {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("dsl-golden.json")).unwrap();
    let mut mismatches = vec![];
    for (i, row) in rows.iter().enumerate() {
        let actual = mihrab_core::dsl::compile_json(row);
        match actual {
            Ok(actual) => {
                let equal = match (actual["sequence"].as_array(), row["sequence"].as_array()) {
                    (Some(a), Some(b)) => {
                        a.len() == b.len()
                            && a.iter().zip(b).all(|(a, b)| {
                                a["position"] == b["position"]
                                    && a["afterMs"].as_f64() == b["afterMs"].as_f64()
                                    && a["speed"].as_f64() == b["speed"].as_f64()
                            })
                    }
                    _ => false,
                };
                if actual["valid"] != row["valid"] || (row["valid"] == true && !equal) {
                    let diff = actual["sequence"]
                        .as_array()
                        .zip(row["sequence"].as_array())
                        .map(|(a, b)| {
                            a.iter()
                                .zip(b)
                                .enumerate()
                                .filter(|(_, (a, b))| {
                                    a["position"] != b["position"]
                                        || a["afterMs"].as_f64() != b["afterMs"].as_f64()
                                        || a["speed"].as_f64() != b["speed"].as_f64()
                                })
                                .take(2)
                                .map(|(i, (a, b))| format!("step {i}: {a} vs {b}"))
                                .collect::<Vec<_>>()
                        });
                    mismatches.push(format!("{i}: {} expected valid={} actual valid={} lengths={:?}/{:?} errors={} diff={diff:?}",row["source"],row["valid"],actual["valid"],row["sequence"].as_array().map(Vec::len),actual["sequence"].as_array().map(Vec::len),actual["errors"]));
                }
            }
            Err(e) => mismatches.push(format!("{i}: {} => {e}", row["source"])),
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n\n"));
}
