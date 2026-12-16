//! The C2SIM-aligned metamodel layers of ADR-028, shipped as a crate so that consumers outside this
//! repository compose them with `digitalrust_simulation::Metamodel::compose` without copying them.

/// Layer 1 of ADR-028: domain-independent concepts inspired by C2SIM Core (metamodel JSON).
pub const CORE_LAYER: &str = include_str!("../data/c2sim-core-layer.json");

/// Layer 2 of ADR-028: the military classification profile inspired by C2SIM SMX (metamodel JSON).
pub const SMX_PROFILE: &str = include_str!("../data/c2sim-smx-profile.json");

#[cfg(test)]
mod tests {
    use digitalrust_simulation::Metamodel;

    #[test]
    fn layers_parse_and_compose() {
        let core: Metamodel = serde_json::from_str(super::CORE_LAYER).unwrap();
        let smx: Metamodel = serde_json::from_str(super::SMX_PROFILE).unwrap();
        let composed = Metamodel::compose(&[&core, &smx]).unwrap();
        assert!(composed.is_subtype("MilitaryUnit", "Entity"));
    }
}
