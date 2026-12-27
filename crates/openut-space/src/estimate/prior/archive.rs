//! Height bins and independent archives for each tracker fit. No I/O or clock.

use std::collections::BTreeSet;

use super::{Part, PartPrior, PriorError, PriorSnapshot, SubsetPrior};
use crate::estimate::{FitBaseline, Params, fit::matching_fit_parts};

const MAX_GROUPS: usize = 3;
const MAX_CAP: u64 = 18_000;

pub(in crate::estimate) fn height_bin(height_m: f64) -> usize {
    [0.5, 0.95, 1.35].partition_point(|&limit| height_m >= limit)
}

/// One fit's consistent, normalized statistics, split by HMD height.
#[derive(Clone, Debug, PartialEq)]
pub struct BinnedPrior {
    /// Torso, left foot, right foot, in that order.
    pub fit: [FitBaseline; 3],
    /// Heights below 0.5, then 0.5–0.95, 0.95–1.35, and 1.35 metres or above.
    pub bins: [PriorSnapshot; 4],
}

impl BinnedPrior {
    fn validate(&self) -> Result<(), PriorError> {
        if self.fit.iter().any(|part| !part.valid())
            || self.bins.iter().all(|bin| bin.parts.is_empty())
        {
            return Err(PriorError);
        }
        for bin in &self.bins {
            bin.validate()?;
        }
        Ok(())
    }

    /// Weight each subset's bin averages by its own recorded counts.
    pub fn collapsed(&self) -> PriorSnapshot {
        let mut combined = PriorSnapshot::default();
        for bin in &self.bins {
            merge_bin(&mut combined, bin, u64::MAX);
        }
        combined
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PriorGroup {
    pub last_used: u64,
    pub prior: BinnedPrior,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PriorArchive {
    pub groups: Vec<PriorGroup>,
}

impl PriorArchive {
    pub fn validate(&self) -> Result<(), PriorError> {
        if self.groups.len() > MAX_GROUPS {
            return Err(PriorError);
        }
        for group in &self.groups {
            group.prior.validate()?;
            if group
                .prior
                .bins
                .iter()
                .flat_map(|bin| &bin.parts)
                .any(|part| part.samples > MAX_CAP)
            {
                return Err(PriorError);
            }
        }
        Ok(())
    }

    /// Drop expired groups using an explicit time, returning whether any expired.
    pub fn retain_fresh(&mut self, at_unix_s: u64, params: &Params) -> bool {
        let before = self.groups.len();
        let max_seconds = params.prior_max_age_days * 86_400.0;
        self.groups
            .retain(|group| at_unix_s.saturating_sub(group.last_used) as f64 <= max_seconds);
        self.groups.len() != before
    }

    /// Keep a selected group fresh even if this night had too few new samples.
    /// The signatures come from the immutable archive loaded at startup.
    pub fn touch_used(&mut self, used: &[[FitBaseline; 3]], at_unix_s: u64) {
        for fit in used {
            if let Some(index) = self.groups.iter().position(|group| group.prior.fit == *fit) {
                let mut group = self.groups.remove(index);
                group.last_used = at_unix_s.max(group.last_used);
                self.groups.push(group);
            }
        }
    }

    /// Always merge into the archive loaded at startup. The night is a
    /// cumulative snapshot, so a later save must have the same starting point.
    pub fn merged(
        &self,
        night: &[BinnedPrior],
        at_unix_s: u64,
        params: &Params,
    ) -> Result<Self, PriorError> {
        self.validate()?;
        if !(600..=MAX_CAP).contains(&params.prior_bin_cap) {
            return Err(PriorError);
        }
        let mut updated = self.clone();
        updated.retain_fresh(at_unix_s, params);
        for prior in night {
            prior.validate()?;
            let same_fit = updated.matching_group(prior, params);
            let mut new = same_fit.map_or_else(
                || BinnedPrior {
                    fit: prior.fit.clone(),
                    bins: std::array::from_fn(|_| PriorSnapshot::default()),
                },
                |index| updated.groups.remove(index).prior,
            );
            for (bin, incoming) in new.bins.iter_mut().zip(&prior.bins) {
                merge_bin(bin, incoming, params.prior_bin_cap);
            }
            // Keep the fit of the latest matching cohort for future comparisons.
            new.fit = prior.fit.clone();
            updated.groups.push(PriorGroup {
                last_used: at_unix_s,
                prior: new,
            });
            if updated.groups.len() > MAX_GROUPS {
                let oldest = updated
                    .groups
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, group)| group.last_used)
                    .map_or(0, |(index, _)| index);
                updated.groups.remove(oldest);
            }
        }
        updated.validate()?;
        Ok(updated)
    }

    /// Compare fits before merging, using the same rule for both writes and evaluation.
    fn matching_group(&self, prior: &BinnedPrior, params: &Params) -> Option<usize> {
        self.groups
            .iter()
            .enumerate()
            .filter(|(_, group)| {
                matching_fit_parts(&group.prior.fit, &prior.fit, params) == [true; 3]
            })
            .max_by_key(|(_, group)| group.last_used)
            .map(|(index, _)| index)
    }

    /// Fill only the requested missing parts for cyclic evaluation. Keep every
    /// historical cohort and its fit and recency. An incompatible future fit
    /// can use a free slot but never displaces a historical group.
    pub fn add_fallbacks(
        &mut self,
        night: &[BinnedPrior],
        missing: &BTreeSet<Part>,
        params: &Params,
    ) -> Result<(), PriorError> {
        if !(600..=MAX_CAP).contains(&params.prior_bin_cap) {
            return Err(PriorError);
        }
        self.validate()?;
        for prior in night {
            prior.validate()?;
        }
        // New groups are lower priority than historical groups. Insert in
        // reverse order to keep the more recent of the fallback fits first
        // when the archive is read (future nights arrive in reverse order).
        for prior in night.iter().rev() {
            let incoming = prior.bins.each_ref().map(|bin| PriorSnapshot {
                parts: bin
                    .parts
                    .iter()
                    .filter(|part| missing.contains(&part.part))
                    .cloned()
                    .collect(),
            });
            if incoming.iter().all(|bin| bin.parts.is_empty()) {
                continue;
            }
            if let Some(index) = self.matching_group(prior, params) {
                let saved = &mut self.groups[index].prior;
                for (bin, mut incoming) in saved.bins.iter_mut().zip(incoming) {
                    // Multiple fits from the same future night can match an
                    // existing fit; use the newest available bin rather than
                    // reweighting stats through a second fallback.
                    incoming
                        .parts
                        .retain(|added| !bin.parts.iter().any(|old| old.part == added.part));
                    merge_bin(bin, &incoming, params.prior_bin_cap);
                }
            } else if self.groups.len() < MAX_GROUPS {
                let mut bins = std::array::from_fn(|_| PriorSnapshot::default());
                for (bin, incoming) in bins.iter_mut().zip(&incoming) {
                    merge_bin(bin, incoming, params.prior_bin_cap);
                }
                self.groups.insert(
                    0,
                    PriorGroup {
                        last_used: 0,
                        prior: BinnedPrior {
                            fit: prior.fit.clone(),
                            bins,
                        },
                    },
                );
            }
        }
        self.validate()
    }
}

/// Cache the precombined groups once, before tracking. Choosing a fit on a
/// standing sample does not recombine or solve any equations.
#[derive(Clone, Debug, Default)]
pub(in crate::estimate) struct PriorChoices {
    groups: Vec<([FitBaseline; 3], PriorSnapshot)>,
}

pub(in crate::estimate) type SelectedFit = (usize, [bool; 3]);

impl PriorChoices {
    pub(in crate::estimate) fn new(archive: PriorArchive) -> Self {
        let mut groups = archive.groups;
        // Stable order plus reverse traversal makes the last saved group win ties.
        groups.sort_by_key(|group| group.last_used);
        Self {
            groups: groups
                .into_iter()
                .rev()
                .map(|group| {
                    let combined = group.prior.collapsed();
                    (group.prior.fit, combined)
                })
                .collect(),
        }
    }

    pub(in crate::estimate) fn startup(&self) -> Option<&PriorSnapshot> {
        self.groups.first().map(|(_, snapshot)| snapshot)
    }

    pub(in crate::estimate) fn fit(&self, index: usize) -> Option<&[FitBaseline; 3]> {
        self.groups.get(index).map(|(fit, _)| fit)
    }

    pub(in crate::estimate) fn select(
        &self,
        fit: &[FitBaseline; 3],
        params: &Params,
    ) -> Option<(SelectedFit, PriorSnapshot)> {
        let (index, (_, snapshot), matches, _) = self
            .groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let matches = matching_fit_parts(&group.0, fit, params);
                let count = matches.iter().filter(|&&matches| matches).count();
                (index, group, matches, count)
            })
            .filter(|(_, (_, snapshot), matches, _)| {
                snapshot.parts.iter().any(|part| {
                    matches[part.part.index()]
                        && part.subsets.iter().any(|subset| {
                            subset
                                .references
                                .iter()
                                .all(|reference| matches[reference.index()])
                        })
                })
            })
            .max_by_key(|(index, _, _, count)| (*count, std::cmp::Reverse(*index)))?;
        let mut snapshot = snapshot.clone();
        snapshot.parts.retain_mut(|part| {
            part.subsets.retain(|subset| {
                subset
                    .references
                    .iter()
                    .all(|reference| matches[reference.index()])
            });
            matches[part.part.index()] && !part.subsets.is_empty()
        });
        Some(((index, matches), snapshot))
    }
}

pub(in crate::estimate) fn record_subset_bins(
    night: &mut Vec<BinnedPrior>,
    part: Part,
    bins: [Option<SubsetPrior>; 4],
    params: &Params,
) {
    let Some(fit) = bins
        .iter()
        .flatten()
        .find_map(|bin| bin.fit.as_ref())
        .and_then(|signature| {
            let [(_, torso), (_, left), (_, right)] = signature.context.as_slice() else {
                return None;
            };
            Some([torso.clone(), left.clone(), right.clone()])
        })
    else {
        return;
    };
    let bins = bins.map(|subset| PriorSnapshot {
        parts: subset
            .map(|subset| PartPrior {
                part,
                samples: subset.samples,
                subsets: vec![subset],
            })
            .into_iter()
            .collect(),
    });
    record_binned_prior(night, BinnedPrior { fit, bins }, params);
}

/// Combine disjoint cohort fragments from the same night before applying the
/// per-night sample cap. Neither closed fragments nor live bins are copied in
/// twice, even when the application saves repeatedly.
pub(in crate::estimate) fn record_binned_prior(
    night: &mut Vec<BinnedPrior>,
    mut incoming: BinnedPrior,
    params: &Params,
) {
    if let Some(index) = night
        .iter()
        .position(|group| matching_fit_parts(&group.fit, &incoming.fit, params) == [true; 3])
    {
        let mut earlier = night.remove(index);
        for (bin, add) in earlier.bins.iter_mut().zip(&incoming.bins) {
            merge_bin(bin, add, u64::MAX);
            // Subsets within a part may see the same pose. Report the count
            // of the largest subset, not the sum of overlapping subsets.
            for part in &mut bin.parts {
                part.samples = part.subsets.iter().map(|s| s.samples).max().unwrap_or(0);
            }
        }
        incoming.bins = earlier.bins;
    }
    night.push(incoming);
    if night.len() > MAX_GROUPS {
        night.remove(0);
    }
}

fn merge_bin(saved: &mut PriorSnapshot, incoming: &PriorSnapshot, cap: u64) {
    for added in &incoming.parts {
        if let Some(part) = saved.parts.iter_mut().find(|p| p.part == added.part) {
            part.samples = combined_count(part.samples, added.samples, cap);
            for subset in &added.subsets {
                if let Some(old) = part
                    .subsets
                    .iter_mut()
                    .find(|old| old.references == subset.references && old.hip == subset.hip)
                {
                    merge_subset(old, subset, cap);
                } else {
                    part.subsets.push(capped_subset(subset, cap));
                }
            }
            sort_subsets(part);
        } else {
            let mut part = PartPrior {
                part: added.part,
                samples: added.samples.min(cap),
                subsets: added
                    .subsets
                    .iter()
                    .map(|s| capped_subset(s, cap))
                    .collect(),
            };
            sort_subsets(&mut part);
            saved.parts.push(part);
        }
    }
    saved.parts.sort_by_key(|part| part.part);
}

fn sort_subsets(part: &mut PartPrior) {
    part.subsets
        .sort_by(|a, b| (&a.references, a.hip).cmp(&(&b.references, b.hip)));
}

fn combined_count(old: u64, new: u64, cap: u64) -> u64 {
    old.saturating_add(new.min(cap)).min(cap)
}

fn capped_subset(subset: &SubsetPrior, cap: u64) -> SubsetPrior {
    let mut subset = subset.clone();
    subset.samples = subset.samples.min(cap);
    subset
}

fn merge_subset(old: &mut SubsetPrior, new: &SubsetPrior, cap: u64) {
    let n0 = old.samples as f64;
    let n1 = new.samples.min(cap) as f64;
    let total = n0 + n1;
    let combine = |a, b| (n0 / total) * a + (n1 / total) * b;
    for (old, new) in old.gram.iter_mut().zip(&new.gram) {
        *old = combine(*old, *new);
    }
    for (old, new) in old.rhs.iter_mut().flatten().zip(new.rhs.iter().flatten()) {
        *old = combine(*old, *new);
    }
    for (old, new) in old.min.iter_mut().zip(&new.min) {
        *old = old.min(*new);
    }
    for (old, new) in old.max.iter_mut().zip(&new.max) {
        *old = old.max(*new);
    }
    old.samples = combined_count(old.samples, new.samples, cap);
    old.fit.clone_from(&new.fit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vec3;

    fn fit(height_m: f64) -> [FitBaseline; 3] {
        [height_m, 0.1, 0.12].map(|height_m| FitBaseline {
            height_m,
            hmd_height_m: 1.7,
            up: Vec3::new(0., 1., 0.),
            forward: Vec3::new(0., 0., -1.),
            scatter: [0.; 4],
            samples: 5,
        })
    }

    fn subset(samples: u64, value: f64, references: Vec<Part>) -> SubsetPrior {
        let d = 20 + 12 * references.len();
        SubsetPrior {
            fit: None,
            references,
            hip: false,
            samples,
            gram: vec![value; d * (d + 1) / 2],
            rhs: vec![[value, -value, 0.]; d],
            min: vec![-value; d],
            max: vec![value; d],
        }
    }

    fn bin(samples: u64, value: f64, part: Part) -> PriorSnapshot {
        PriorSnapshot {
            parts: vec![PartPrior {
                part,
                samples,
                subsets: vec![subset(samples, value, Vec::new())],
            }],
        }
    }

    fn night(height: f64, samples: u64, value: f64) -> BinnedPrior {
        BinnedPrior {
            fit: fit(height),
            bins: [
                bin(samples, value, Part::Left),
                PriorSnapshot::default(),
                PriorSnapshot::default(),
                PriorSnapshot::default(),
            ],
        }
    }

    #[test]
    fn hmd_height_thresholds_include_their_lower_edge() {
        assert_eq!(
            [0.49, 0.5, 0.949, 0.95, 1.349, 1.35, 1.7].map(height_bin),
            [0, 1, 1, 2, 2, 3, 3]
        );
    }

    #[test]
    fn two_nights_weight_each_bin_and_periodic_saves_do_not_double_count() {
        let p = Params::default();
        let mut first = night(1.3, 2_000, 3.0);
        first.bins[2] = bin(12, 9.0, Part::Left);
        let startup = PriorArchive::default()
            .merged(&[first.clone()], 1, &p)
            .unwrap();
        let second = night(1.3, 4_000, 8.0);
        let first_save = startup
            .merged(std::slice::from_ref(&second), 2, &p)
            .unwrap();
        let next_save = startup.merged(&[second], 3, &p).unwrap();
        let combined = &next_save.groups[0].prior;
        let subset = &combined.bins[0].parts[0].subsets[0];
        assert_eq!(subset.samples, 3_000);
        let expected = (2_000.0 * 3.0 + 3_000.0 * 8.0) / 5_000.0;
        assert!((subset.gram[0] - expected).abs() < 1e-12);
        assert_eq!(subset.rhs[0], [subset.gram[0], -subset.gram[0], 0.0]);
        assert_eq!((subset.min[0], subset.max[0]), (-8.0, 8.0));
        assert_eq!(combined.bins[2], first.bins[2]);
        assert_eq!(first_save.groups[0].prior, *combined);
        assert_eq!(startup.groups[0].prior, first);
    }

    #[test]
    fn collapsing_uses_the_counts_of_each_subset_not_the_parts_totals() {
        let mut group = night(1.3, 2_000, 2.0);
        group.bins[1] = bin(1_000, 8.0, Part::Left);
        let references = vec![Part::Right];
        group.bins[0].parts[0]
            .subsets
            .push(subset(100, 2.0, references.clone()));
        group.bins[1].parts[0]
            .subsets
            .push(subset(400, 8.0, references));
        let collapsed = group.collapsed();
        let subsets = &collapsed.parts[0].subsets;
        assert_eq!(subsets[0].samples, 3_000);
        assert!((subsets[0].gram[0] - 4.0).abs() < 1e-12);
        assert_eq!(subsets[1].samples, 500);
        assert!((subsets[1].gram[0] - 6.8).abs() < 1e-12);
        assert!(collapsed.validate().is_ok());
    }

    #[test]
    fn returning_to_a_fit_reuses_only_its_sums_and_evicts_the_least_recent_fit() {
        let p = Params::default();
        let chest = night(1.3, 1_000, 2.0);
        let waist = night(1.0, 1_000, 100.0);
        let startup = PriorArchive::default()
            .merged(&[chest, waist.clone()], 1, &p)
            .unwrap();
        let choices = PriorChoices::new(startup.clone());
        assert_eq!(
            choices.startup().unwrap().parts[0].subsets[0].gram[0],
            100.0
        );
        let (_, selected) = choices.select(&fit(1.3), &p).unwrap();
        assert_eq!(selected.parts[0].subsets[0].gram[0], 2.0);
        let third = startup.merged(&[night(1.3, 1_000, 4.0)], 2, &p).unwrap();
        assert_eq!(third.groups.len(), 2);
        assert_eq!(
            third.groups[1].prior.bins[0].parts[0].subsets[0].gram[0],
            3.0
        );
        assert_eq!(third.groups[0].prior, waist);
        let fourth = third.merged(&[night(1.12, 1_000, 9.0)], 3, &p).unwrap();
        let last = fourth.merged(&[night(1.43, 1_000, 12.0)], 4, &p).unwrap();
        assert_eq!(
            last.groups
                .iter()
                .map(|group| group.prior.fit[0].height_m)
                .collect::<Vec<_>>(),
            [1.3, 1.12, 1.43]
        );
    }

    #[test]
    fn when_only_feet_match_only_subsets_using_the_feet_are_used() {
        let p = Params::default();
        let mut chest = night(1.3, 1_000, 2.0);
        chest.bins[0].parts[0].subsets.extend([
            subset(300, 3.0, vec![Part::Torso]),
            subset(300, 4.0, vec![Part::Right]),
        ]);
        chest.bins[1] = bin(1_000, 2.0, Part::Torso);
        let startup = PriorArchive::default().merged(&[chest], 1, &p).unwrap();
        let (selection, selected) = PriorChoices::new(startup).select(&fit(1.0), &p).unwrap();
        assert_eq!(selection.1, [false, true, true]);
        assert_eq!(selected.parts.len(), 1);
        assert_eq!(selected.parts[0].part, Part::Left);
        assert_eq!(
            selected.parts[0]
                .subsets
                .iter()
                .map(|s| s.references.clone())
                .collect::<Vec<_>>(),
            [vec![], vec![Part::Right]]
        );
    }

    #[test]
    fn using_a_group_without_new_samples_updates_its_expiry() {
        let p = Params::default();
        let mut old = PriorArchive::default()
            .merged(&[night(1.3, 20, 2.0), night(1.0, 20, 8.0)], 1, &p)
            .unwrap();
        old.touch_used(&[fit(1.3)], 2);
        assert!(old.retain_fresh(2 + 30 * 86_400, &p));
        assert_eq!(old.groups.len(), 1);
        assert_eq!(old.groups[0].prior.fit, fit(1.3));
    }
}
