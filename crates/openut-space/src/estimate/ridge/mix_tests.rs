use super::*;

#[test]
fn retained_factor_uses_the_exact_penalized_prior_equations_and_weight() {
    let mut subset = Subset::new(0);
    let d = dimension(0);
    subset.weight = 3.0;
    subset.gram = (0..d)
        .flat_map(|i| (0..=i).map(move |j| if i == j { 3.0 } else { 0.0 }))
        .collect();
    subset.rhs = vec![[1.0, 2.0, 3.0]; d];
    let prior = PriorModel {
        gram: (0..d)
            .flat_map(|i| (0..=i).map(move |j| if i == j { 2.0 } else { 0.0 }))
            .collect(),
        rhs: vec![[0.5; 3]; d],
        min: vec![-1.0; d],
        max: vec![1.0; d],
        coefficients: None,
        attempted: false,
        failed: false,
    };
    let params = Params {
        ood_mix: 2.0,
        prior_weight: 4.0,
        ridge_mu: 0.5,
        ..Params::default()
    };
    assert!(subset.solve(1, &params, Some(&prior)));
    let model = subset.frozen().unwrap();
    let (lower, weight) = model.factor.as_ref().unwrap();
    assert_eq!(*weight, 7.0);
    let diagonal: Vec<_> = (0..d).map(|i| lower[packed(i, i)].powi(2)).collect();
    assert!((diagonal[0] - 11.0).abs() < 1e-9);
    assert!(diagonal[1..].iter().all(|x| (*x - 14.5).abs() < 1e-9));
    let z = vec![1.0; d];
    let actual = leverage(lower, *weight, z).unwrap();
    let manual = 7.0 * (1.0 / 11.0 + (d - 1) as f64 / 14.5) / d as f64;
    assert!((actual - manual).abs() < 1e-9);
    // A prepare-time query uses this same allocation, not another factorization.
    let again = subset.frozen().unwrap();
    assert!(Arc::ptr_eq(lower, &again.factor.as_ref().unwrap().0));
}

#[test]
fn range_weight_uses_the_unscaled_largest_selected_feature_excess() {
    let mut subset = Subset::new(0);
    let d = dimension(0);
    subset.coefficients = Some(Arc::new(vec![[0.0; 3]; d]));
    let mut model = subset.frozen().unwrap();
    model.range = Some(Arc::new(([-1.0; FEATURES], [1.0; FEATURES])));
    let mut frame = Frame {
        mask: 0,
        values: [0.0; FEATURES],
        origin: Vec3::ZERO,
        yaw: Mat3::IDENTITY,
        torso_error: None,
    };
    frame.values[1] = 1.25;
    let params = Params {
        ridge_range_margin: 0.05,
        ..Params::default()
    };
    assert!((model.excess(&frame, &params).unwrap() - 0.2).abs() < 1e-9);
    frame.values[2] = -1.5;
    assert!((model.excess(&frame, &params).unwrap() - 0.45).abs() < 1e-9);
}
