use glide_core::robust_stats;

#[test]
fn median_and_mad_ignore_a_large_outlier() {
    let (median, sigma) = robust_stats(&mut [1.0, 3.0, 2.0, 4.0, 2_000.0]);
    assert_eq!(median, 3.0);
    assert!((sigma - 1.4826).abs() < 1e-12);
}

#[test]
fn median_averages_the_two_middle_values() {
    let (median, sigma) = robust_stats(&mut [-7.0, 4.0, -1.0, 1.0]);
    assert_eq!(median, 0.0);
    assert!((sigma - 3.7065).abs() < 1e-12);
}

#[test]
fn constant_and_empty_windows_are_safe() {
    assert_eq!(robust_stats(&mut [8.0; 32]), (8.0, 0.0));
    assert_eq!(robust_stats(&mut []), (0.0, 0.0));
}
