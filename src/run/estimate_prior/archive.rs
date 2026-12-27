//! Version 3 carries the height bins separately from unbinned legacy statistics.

use openut_space::estimate::PriorGroup;

use super::*;

const VERSION: u32 = 3;

#[derive(Default)]
pub(super) struct ArchiveFile {
    pub(super) archive: PriorArchive,
    legacy: Option<SavedPrior>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedArchive {
    version: u32,
    feature_version: u32,
    ridge_refs: u8,
    ridge_hip: u8,
    groups: Vec<SavedGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legacy: Option<SavedPrior>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedGroup {
    last_used: String,
    fit: [SavedBaseline; 3],
    bins: [Vec<SavedBinPart>; 4],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedBinPart {
    part: PartName,
    samples: u64,
    subsets: Vec<SavedSubset>,
}

impl SavedBinPart {
    fn snapshot(&self) -> io::Result<PartPrior> {
        if self
            .subsets
            .iter()
            .any(|subset| subset.length != subset.min.len())
        {
            return Err(invalid());
        }
        Ok(PartPrior {
            part: self.part.into(),
            samples: self.samples,
            subsets: self.subsets.iter().map(SavedSubset::snapshot).collect(),
        })
    }
}

impl From<PartPrior> for SavedBinPart {
    fn from(part: PartPrior) -> Self {
        Self {
            part: part.part.into(),
            samples: part.samples,
            subsets: part.subsets.into_iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<SavedGroup> for PriorGroup {
    type Error = io::Error;

    fn try_from(group: SavedGroup) -> io::Result<Self> {
        let last_used = timestamp_ns(&group.last_used).ok_or_else(invalid)?;
        let last_used =
            u64::try_from(last_used.div_euclid(1_000_000_000)).map_err(|_| invalid())?;
        let [a, b, c, d] = group.bins;
        let snapshot = |bin: Vec<SavedBinPart>| {
            bin.iter()
                .map(SavedBinPart::snapshot)
                .collect::<io::Result<_>>()
                .map(|parts| PriorSnapshot { parts })
        };
        Ok(Self {
            last_used,
            prior: BinnedPrior {
                fit: group.fit.map(|fit| fit.snapshot()),
                bins: [snapshot(a)?, snapshot(b)?, snapshot(c)?, snapshot(d)?],
            },
        })
    }
}

impl From<PriorGroup> for SavedGroup {
    fn from(group: PriorGroup) -> Self {
        Self {
            last_used: timestamp(group.last_used),
            fit: group.prior.fit.each_ref().map(SavedBaseline::from),
            bins: group
                .prior
                .bins
                .map(|bin| bin.parts.into_iter().map(Into::into).collect()),
        }
    }
}

impl ArchiveFile {
    pub(super) fn decode(bytes: &[u8]) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let header: Header = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if matches!(header.version, 1 | 2) {
            return Ok(Self {
                archive: PriorArchive::default(),
                legacy: Some(SavedPrior::decode_with_fit(bytes, true)?),
            });
        }
        if header.version != VERSION {
            return Err(invalid());
        }

        let saved: SavedArchive = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if saved.feature_version != FEATURE_VERSION
            || saved.ridge_refs != RIDGE_REFS
            || saved.ridge_hip != RIDGE_HIP
        {
            return Err(invalid());
        }
        if saved.legacy.is_some() {
            // Preserve the exact field whitelist even for embedded version 1.
            let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
            let legacy = serde_json::to_vec(&value["legacy"]).map_err(|_| invalid())?;
            SavedPrior::decode_with_fit(&legacy, true)?;
        }
        let archive = PriorArchive {
            groups: saved
                .groups
                .into_iter()
                .map(PriorGroup::try_from)
                .collect::<io::Result<_>>()?,
        };
        archive.validate().map_err(|_| invalid())?;
        Ok(Self {
            archive,
            legacy: saved.legacy,
        })
    }

    pub(super) fn startup(&mut self, now: u64, params: &Params) -> (PriorStartup, bool) {
        let expired = self.archive.retain_fresh(now, params);
        let (legacy, legacy_expired) = self
            .legacy
            .as_ref()
            .map_or((None, false), |saved| saved.startup_snapshot(now));
        (
            PriorStartup {
                legacy,
                archive: self.archive.clone(),
            },
            expired || legacy_expired,
        )
    }

    pub(super) fn merge_night(
        &self,
        night: &[BinnedPrior],
        used: &[[FitBaseline; 3]],
        now: u64,
        params: &Params,
    ) -> io::Result<Option<Vec<u8>>> {
        // Every request is the whole night's confirmed data; never merge the
        // previous request back in. That would count today's samples twice.
        let mut startup = self.archive.clone();
        startup.touch_used(used, now);
        let archive = startup.merged(night, now, params).map_err(|_| invalid())?;
        if archive == self.archive {
            return Ok(None);
        }
        let saved = SavedArchive {
            version: VERSION,
            feature_version: FEATURE_VERSION,
            ridge_refs: RIDGE_REFS,
            ridge_hip: RIDGE_HIP,
            groups: archive.groups.into_iter().map(Into::into).collect(),
            legacy: self.legacy.clone(),
        };
        let mut bytes = serde_json::to_vec_pretty(&saved).map_err(|_| invalid())?;
        bytes.push(b'\n');
        Ok(Some(bytes))
    }
}
