//! Previous-night inputs stay in memory and never use the runtime prior file.

use std::collections::BTreeSet;

use openut_space::estimate::{
    BinnedPrior, Method, Params, Part, PriorArchive, PriorSnapshot, SubsetPrior,
};

use super::{Options, PriorMode, Variant, replay};
use crate::motion_record::ReadError;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Input {
    Legacy(PriorSnapshot),
    Archive(PriorArchive),
}

enum Night {
    Legacy(PriorSnapshot),
    Binned(Vec<BinnedPrior>),
}

#[cfg(test)]
pub(super) fn recordings(
    options: &Options,
    variant: &Variant,
) -> Result<Vec<PriorSnapshot>, ReadError> {
    if variant.method != Method::Ridge || variant.params.prior == 0.0 {
        return Ok(vec![PriorSnapshot::default(); options.paths.len()]);
    }
    let nights: Vec<_> = (0..options.paths.len()).collect();
    super::parallel::map_ordered(&nights, options.jobs, |&night| {
        replay::record_prior(
            &options.paths[night],
            &super::refit::for_night(options, night),
            variant,
        )
    })
}

/// The previous nights' inputs for each variant; `None` without `--prior`.
pub(super) fn nights(
    options: &Options,
    variants: &[Variant],
) -> Result<Vec<Option<Vec<Input>>>, ReadError> {
    let Some(mode) = options.prior else {
        return Ok(vec![None; variants.len()]);
    };
    let tasks: Vec<_> = variants
        .iter()
        .flat_map(|variant| (0..options.paths.len()).map(move |night| (variant, night)))
        .collect();
    let records = super::parallel::map_ordered(&tasks, options.jobs, |&(variant, night)| {
        let enabled = variant.method == Method::Ridge && variant.params.prior != 0.0;
        if variant.params.prior_form == 2 {
            let bins = if enabled {
                replay::record_binned_prior(
                    &options.paths[night],
                    &super::refit::for_night(options, night),
                    variant,
                )?
            } else {
                Vec::new()
            };
            Ok(Night::Binned(bins))
        } else {
            let snapshot = if enabled {
                replay::record_prior(
                    &options.paths[night],
                    &super::refit::for_night(options, night),
                    variant,
                )?
            } else {
                PriorSnapshot::default()
            };
            Ok(Night::Legacy(snapshot))
        }
    })?;
    let mut records = records.into_iter();
    variants
        .iter()
        .map(|variant| {
            let nights = records.by_ref().take(options.paths.len());
            let inputs = if variant.params.prior_form == 2 {
                let bins = nights
                    .map(|night| match night {
                        Night::Binned(bins) => Ok(bins),
                        Night::Legacy(_) => Err(ReadError::InvalidInput),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                archive_inputs(&bins, mode, options.prior_swap, &variant.params)?
                    .into_iter()
                    .map(Input::Archive)
                    .collect()
            } else {
                let snapshots = nights
                    .map(|night| match night {
                        Night::Legacy(snapshot) => Ok(snapshot),
                        Night::Binned(_) => Err(ReadError::InvalidInput),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                inputs(&snapshots, mode, options.prior_swap)
                    .into_iter()
                    .map(Input::Legacy)
                    .collect()
            };
            Ok(Some(inputs))
        })
        .collect()
}

pub(super) fn archive_inputs(
    recordings: &[Vec<BinnedPrior>],
    mode: PriorMode,
    swap: bool,
    params: &Params,
) -> Result<Vec<PriorArchive>, ReadError> {
    // The evaluation uses night order to break ties but never expires a
    // group based on elapsed time (including a variant's runtime age limit).
    let merge_params = Params {
        prior_max_age_days: (u64::MAX as f64) / 86_400.0,
        ..params.clone()
    };
    let mut preceding = PriorArchive::default();
    let mut past_parts = BTreeSet::new();
    let mut result = Vec::with_capacity(recordings.len());
    for (night, current) in recordings.iter().enumerate() {
        // Order the fits by use without ageing them by actual recording dates.
        let stamp = night as u64 + 1;
        let mut input = preceding.clone();
        if mode == PriorMode::Cyclic {
            // A part qualifies for wraparound only when none of the preceding
            // nights recorded it, even if its old fit is no longer retained.
            let mut missing: BTreeSet<_> = [Part::Torso, Part::Left, Part::Right]
                .into_iter()
                .filter(|part| !past_parts.contains(part))
                .collect();
            for future in recordings[night + 1..].iter().rev() {
                if missing.is_empty() {
                    break;
                }
                let supplied: BTreeSet<_> = recorded_parts(future)
                    .filter(|part| missing.remove(part))
                    .collect();
                if !supplied.is_empty() {
                    input
                        .add_fallbacks(future, &supplied, &merge_params)
                        .map_err(|_| ReadError::InvalidInput)?;
                }
            }
        }
        if swap {
            for group in &mut input.groups {
                group.prior.fit.swap(1, 2);
                for bin in &mut group.prior.bins {
                    swap_feet(bin);
                }
            }
        }
        result.push(input);
        if !current.is_empty() {
            preceding = preceding
                .merged(current, stamp, &merge_params)
                .map_err(|_| ReadError::InvalidInput)?;
            past_parts.extend(recorded_parts(current));
        }
    }
    Ok(result)
}

fn recorded_parts(night: &[BinnedPrior]) -> impl Iterator<Item = Part> {
    night
        .iter()
        .flat_map(|prior| &prior.bins)
        .flat_map(|bin| bin.parts.iter().map(|part| part.part))
}

/// Resolve each anatomical part independently, just as a runtime save preserves
/// an older part when the latest night has too few samples for that part.
pub(super) fn inputs(
    recordings: &[PriorSnapshot],
    mode: PriorMode,
    swap: bool,
) -> Vec<PriorSnapshot> {
    (0..recordings.len())
        .map(|night| {
            let mut snapshot = PriorSnapshot::default();
            for part in [Part::Torso, Part::Left, Part::Right] {
                let previous = (0..night).rev();
                let future = (night + 1..recordings.len()).rev();
                let source = previous
                    .chain(future.filter(|_| mode == PriorMode::Cyclic))
                    .find_map(|index| recordings[index].parts.iter().find(|p| p.part == part));
                if let Some(source) = source {
                    snapshot.parts.push(source.clone());
                }
            }
            if swap {
                swap_feet(&mut snapshot);
            }
            snapshot
        })
        .collect()
}

fn swapped(part: Part) -> Part {
    match part {
        Part::Torso => Part::Torso,
        Part::Left => Part::Right,
        Part::Right => Part::Left,
    }
}

fn swap_subset(subset: &mut SubsetPrior) {
    if let Some(fit) = &mut subset.fit {
        for (part, _) in &mut fit.references {
            *part = swapped(*part);
        }
        fit.references.sort_by_key(|(part, _)| *part);
        for (part, _) in &mut fit.context {
            *part = swapped(*part);
        }
        fit.context.sort_by_key(|(part, _)| *part);
    }
    let mut references: Vec<_> = subset
        .references
        .iter()
        .enumerate()
        .map(|(index, part)| (swapped(*part), index))
        .collect();
    references.sort_unstable();
    let mut permutation: Vec<_> = (0..20).collect();
    for (_, index) in &references {
        permutation.extend(20 + 12 * index..20 + 12 * (index + 1));
    }
    permutation.extend(20 + 12 * references.len()..subset.dimension());
    let packed = |i: usize, j: usize| i.max(j) * (i.max(j) + 1) / 2 + i.min(j);
    let mut gram = Vec::with_capacity(subset.gram.len());
    for (i, &a) in permutation.iter().enumerate() {
        for &b in &permutation[..=i] {
            gram.push(subset.gram[packed(a, b)]);
        }
    }
    subset.gram = gram;
    subset.rhs = permutation.iter().map(|&i| subset.rhs[i]).collect();
    subset.min = permutation.iter().map(|&i| subset.min[i]).collect();
    subset.max = permutation.iter().map(|&i| subset.max[i]).collect();
    subset.references = references.into_iter().map(|(part, _)| part).collect();
}

fn swap_feet(snapshot: &mut PriorSnapshot) {
    for part in &mut snapshot.parts {
        part.part = swapped(part.part);
        for subset in &mut part.subsets {
            swap_subset(subset);
        }
        part.subsets
            .sort_by(|a, b| (&a.references, a.hip).cmp(&(&b.references, b.hip)));
    }
    snapshot.parts.sort_by_key(|part| part.part);
}
