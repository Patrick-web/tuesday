//! Every query Tuesday sends must be valid against monday.com's real schema
//! (research/schema-2026-10.graphql, API version 2026-10).

use apollo_compiler::{ExecutableDocument, Schema};
use monday_api::queries;

fn schema() -> apollo_compiler::validation::Valid<Schema> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../research/schema-2026-10.graphql"
    );
    let sdl =
        without_builtin_scalars(&std::fs::read_to_string(path).expect("read the recorded schema"));
    Schema::parse_and_validate(sdl, "schema.graphql").unwrap_or_else(|e| panic!("schema: {e}"))
}

/// monday's schema re-declares GraphQL's built-in scalars, which the validator rejects.
/// Drop each `scalar Int` (etc.) together with the description block just above it.
fn without_builtin_scalars(sdl: &str) -> String {
    let builtins = [
        "scalar Int",
        "scalar Float",
        "scalar String",
        "scalar Boolean",
        "scalar ID",
    ];
    let mut out: Vec<&str> = Vec::new();
    for line in sdl.lines() {
        if builtins.contains(&line.trim()) {
            while out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.pop();
            }
            continue;
        }
        out.push(line);
    }
    out.join("\n")
}

pub fn assert_valid(schema: &apollo_compiler::validation::Valid<Schema>, name: &str, query: &str) {
    if let Err(e) = ExecutableDocument::parse_and_validate(schema, query, name) {
        panic!("query `{name}` is not valid against the monday.com schema:\n{e}");
    }
}

#[test]
fn all_queries_match_the_schema() {
    let s = schema();
    for (name, q) in queries::all() {
        assert_valid(&s, name, &q);
    }
}
