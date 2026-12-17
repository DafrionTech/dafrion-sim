# dafrion-sim

Reusable simulation foundation: engine-independent metamodel contracts, System Dynamics on [Simlin](https://github.com/bpowers/simlin), agent-based scheduling on krABMaga, hybrid SD and ABM coordination, Fabric event publication and experiment management (templates, runs, receipts, analysis). It runs any metamodel and set of equations; domains (a battle game, an enterprise forecast) live in the repositories that use it.

| Crate | What |
|---|---|
| `digitalrust-simulation` | engine-independent contracts: metamodel, world, lifecycle, events |
| `digitalrust-simulation-krabmaga` | krABMaga scheduling adapter; no krABMaga types cross the interface |
| `digitalrust-simulation-fabric` | publishes simulation events to an isolated Fabric broker journal |
| `digitalrust-simulation-hybrid` | Simlin adapter, hybrid SD+ABM coordinator, experiment templates, runs and analysis |
| `digitalrust-simulation-c2sim` | the C2SIM-aligned metamodel layers (core layer and SMX profile) |

The crates and their history were moved from [DafrionTech/DigitalRust](https://github.com/DafrionTech/DigitalRust) by [ADR-032](docs/adr/ADR-032-simulation-foundation.md); the crate names are unchanged for now.

Users: [FreeTAKTeam/r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager) (battle management, GroundSim) and, per ADR-032, Dafrion's System Dynamics forecasting.

## Build

Requires the toolchain in `rust-toolchain.toml` and, on Linux, `pkg-config` and Fontconfig development packages (krABMaga's plotters).

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --locked --all-features
cargo run --locked -p digitalrust-simulation-hybrid --example service_management
```

## Licence

EPL-2.0 ([LICENSE](LICENSE)). Contributor and agent rules: [AGENTS.md](AGENTS.md).
