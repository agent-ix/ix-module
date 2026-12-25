// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

use ix_module::manifest::ModuleManifest;
use ix_trace_rs::trace;
use serde_json::Value;

const FULL: &str = include_str!("fixtures/full/ix-module.toml");
const MINIMAL: &str = include_str!("fixtures/minimal/ix-module.toml");

#[trace("FR-001-AC-1")]
#[test]
fn published_schema_accepts_v1_toml_and_refuses_nulls_and_zero_protocol_major() {
    let schema = serde_json::from_str(include_str!("../spec/ix-module-v1.schema.json"))
        .expect("parse the published schema");
    let validator = jsonschema::validator_for(&schema).expect("compile the published schema");

    for toml in [FULL, MINIMAL] {
        let draft = ModuleManifest::parse(toml).expect("decode v1 fixture");
        let serialized = toml::to_string(&draft).expect("serialize the draft to TOML");
        validator
            .validate(&toml_as_json(&serialized))
            .expect("schema accepts the serialized draft");
    }

    let zero = FULL.replace("protocols = [1, 2]", "protocols = [0, 2]");
    assert!(
        !validator.is_valid(&toml_as_json(&zero)),
        "schema accepted a zero protocol major"
    );

    let full = toml_as_json(FULL);
    for field in [
        "/commands/0/routes/0/arguments/1/short",
        "/commands/0/routes/0/arguments/0/completion",
        "/elements/0/directory",
    ] {
        let mut value = full.clone();
        *value
            .pointer_mut(field)
            .expect("fixture has the optional field") = Value::Null;
        assert!(
            !validator.is_valid(&value),
            "schema accepted an explicit null at {field}"
        );
    }
}

fn toml_as_json(source: &str) -> Value {
    let value: toml::Table = toml::from_str(source).expect("read fixture as untyped TOML");
    serde_json::to_value(value).expect("serialize TOML data as JSON for schema validation")
}
