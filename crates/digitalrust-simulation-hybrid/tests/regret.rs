//! dafrion-sim #3: ranking decision alternatives by worst-case regret on a higher-is-better KPI.

use digitalrust_simulation_hybrid::analysis::{RegretAnalysis, minimax_regret};
use std::collections::BTreeMap;

fn table(rows: &[(&str, &[(&str, f64)])]) -> BTreeMap<String, BTreeMap<String, f64>> {
    rows.iter()
        .map(|(alt, cases)| {
            (
                (*alt).to_owned(),
                cases.iter().map(|(c, v)| ((*c).to_owned(), *v)).collect(),
            )
        })
        .collect()
}

fn alt<'a>(
    r: &'a RegretAnalysis,
    id: &str,
) -> &'a digitalrust_simulation_hybrid::analysis::AlternativeRegret {
    r.alternatives.iter().find(|a| a.alternative == id).unwrap()
}

#[test]
fn issue_example_max_regrets_are_50_and_40() {
    let r = minimax_regret(
        "npv",
        &table(&[
            ("A", &[("c1", 100.0), ("c2", 0.0)]),
            ("B", &[("c1", 60.0), ("c2", 50.0)]),
        ]),
    )
    .unwrap();
    assert_eq!(r.cases, ["c1", "c2"]);
    assert_eq!(
        r.best_by_case,
        BTreeMap::from([("c1".into(), 100.0), ("c2".into(), 50.0)])
    );
    let (a, b) = (alt(&r, "A"), alt(&r, "B"));
    assert_eq!(
        (a.max_regret, a.max_regret_cases.as_slice()),
        (50.0, ["c2".to_owned()].as_slice())
    );
    assert_eq!(
        (b.max_regret, b.max_regret_cases.as_slice()),
        (40.0, ["c1".to_owned()].as_slice())
    );
    assert_eq!(
        (a.worst_kpi, a.worst_kpi_cases.as_slice()),
        (0.0, ["c2".to_owned()].as_slice())
    );
    assert_eq!(
        (b.worst_kpi, b.worst_kpi_cases.as_slice()),
        (50.0, ["c2".to_owned()].as_slice())
    );
    assert_eq!(a.regret_by_case["c1"], 0.0);
    assert_eq!(r.minimax_regret, 40.0);
    assert_eq!(r.minimum_regret_choices, ["B"]);
    assert_eq!(
        r.alternatives[0].alternative, "B",
        "ranked by maximum regret"
    );
    assert!(r.higher_is_better);
}

#[test]
fn ties_list_every_choice_and_every_case() {
    let r = minimax_regret(
        "npv",
        &table(&[
            ("A", &[("c1", 100.0), ("c2", 0.0), ("c3", 0.0)]),
            ("B", &[("c1", 0.0), ("c2", 100.0), ("c3", 100.0)]),
            ("C", &[("c1", -20.0), ("c2", 0.0), ("c3", 50.0)]),
        ]),
    )
    .unwrap();
    assert_eq!(r.minimum_regret_choices, ["A", "B"]);
    assert_eq!(r.minimax_regret, 100.0);
    assert_eq!(alt(&r, "A").max_regret_cases, ["c2", "c3"]);
    assert_eq!(alt(&r, "A").worst_kpi_cases, ["c2", "c3"]);
    assert_eq!(
        (
            alt(&r, "C").max_regret,
            alt(&r, "C").max_regret_cases.as_slice()
        ),
        (120.0, ["c1".to_owned()].as_slice())
    );
    // Tied alternatives are ordered by id, after them the higher regret.
    assert_eq!(
        r.alternatives
            .iter()
            .map(|a| a.alternative.as_str())
            .collect::<Vec<_>>(),
        ["A", "B", "C"]
    );

    // Identical alternatives are both minimum-regret choices with zero regret.
    let same = minimax_regret(
        "npv",
        &table(&[("A", &[("c1", 5.0)]), ("B", &[("c1", 5.0)])]),
    )
    .unwrap();
    assert_eq!(same.minimum_regret_choices, ["A", "B"]);
    assert_eq!(same.minimax_regret, 0.0);
}

#[test]
fn incomplete_or_invalid_comparisons_are_refused() {
    let incomplete = minimax_regret(
        "npv",
        &table(&[("A", &[("c1", 1.0), ("c2", 2.0)]), ("B", &[("c1", 3.0)])]),
    )
    .unwrap_err();
    assert!(
        incomplete.contains("incomplete comparison") && incomplete.contains("c2"),
        "{incomplete}"
    );
    assert!(minimax_regret("npv", &table(&[("A", &[("c1", 1.0)])])).is_err());
    assert!(minimax_regret("npv", &table(&[("A", &[]), ("B", &[])])).is_err());
    assert!(
        minimax_regret(
            "npv",
            &table(&[("A", &[("c1", f64::NAN)]), ("B", &[("c1", 1.0)])])
        )
        .is_err()
    );
}

/// EuroCom Canadian expansion (Dafrion #203): deterministic NPV delta against no entry, CAD, of
/// each entry alternative under four stress cases. Produced with Dafrion 72d3c07,
/// `dafrion simulate --case eurocom-reference.forecast.json` (definition 0.14.0-draft), with the
/// modes of `as_opportunities` and `as_win` set to their declared lows (weak demand) and of
/// `as_internal_slot_cost` and `as_variable` to their highs (high cost). The base case equals the
/// committed reference evaluation (direct entry 1 224 340.80).
#[test]
fn eurocom_expansion_ranks_by_worst_case_regret() {
    let npv = table(&[
        (
            "sc_no_entry",
            &[
                ("base", 0.0),
                ("weak_demand", 0.0),
                ("high_cost", 0.0),
                ("weak_demand_high_cost", 0.0),
            ],
        ),
        (
            "sc_direct",
            &[
                ("base", 1_224_340.80),
                ("weak_demand", -2_542_844.13),
                ("high_cost", -891_165.81),
                ("weak_demand_high_cost", -4_186_776.16),
            ],
        ),
        (
            "sc_capacity_first",
            &[
                ("base", 825_083.47),
                ("weak_demand", -2_718_592.12),
                ("high_cost", -1_242_591.98),
                ("weak_demand_high_cost", -4_341_853.16),
            ],
        ),
        (
            "sc_partner",
            &[
                ("base", 1_917_019.01),
                ("weak_demand", -833_742.97),
                ("high_cost", 337_638.44),
                ("weak_demand_high_cost", -1_941_268.87),
            ],
        ),
    ]);
    let r = minimax_regret("npv_delta_vs_no_entry_cad", &npv).unwrap();
    let close = |a: f64, b: f64| (a - b).abs() < 0.01;
    // Partner entry is best in base and high cost; staying out is best when demand is weak.
    assert!(close(r.best_by_case["base"], 1_917_019.01));
    assert!(close(r.best_by_case["weak_demand"], 0.0));
    // Staying out regrets the base case most; partner entry regrets the combined stress most.
    let out = alt(&r, "sc_no_entry");
    assert!(close(out.max_regret, 1_917_019.01) && out.max_regret_cases == ["base"]);
    let partner = alt(&r, "sc_partner");
    assert!(close(partner.max_regret, 1_941_268.87));
    assert_eq!(partner.max_regret_cases, ["weak_demand_high_cost"]);
    assert!(close(partner.worst_kpi, -1_941_268.87));
    assert!(close(alt(&r, "sc_direct").max_regret, 4_186_776.16));
    assert!(close(alt(&r, "sc_capacity_first").max_regret, 4_341_853.16));
    // Minimax regret narrowly prefers staying out (by about 24 000 CAD) over partner entry.
    assert_eq!(r.minimum_regret_choices, ["sc_no_entry"]);
    assert_eq!(
        r.alternatives
            .iter()
            .map(|a| a.alternative.as_str())
            .collect::<Vec<_>>(),
        [
            "sc_no_entry",
            "sc_partner",
            "sc_direct",
            "sc_capacity_first"
        ]
    );
}
