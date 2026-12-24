use arc_swap::ArcSwapOption;
use governor::DefaultDirectRateLimiter as RateLimiter;
use governor::Quota;
use serde::Deserialize;
use serde::Serialize;
use std::num::NonZeroU32;
use std::sync::Arc;

#[derive(Default, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitsConfig {
    pub upload_bps: Option<NonZeroU32>,
    pub download_bps: Option<NonZeroU32>,
}

/// Minimum burst capacity (64 KiB) so standard BitTorrent chunk requests
/// (typically 16 KiB–32 KiB) never fail with `InsufficientCapacity` when a
/// low byte-per-second limit is configured.
const MIN_BURST_BYTES: NonZeroU32 = NonZeroU32::new(65_536).unwrap();

struct Limit(ArcSwapOption<RateLimiter>);

impl Limit {
    fn new_inner(bps: Option<NonZeroU32>) -> Option<Arc<RateLimiter>> {
        let bps = bps?;
        let burst = bps.max(MIN_BURST_BYTES);
        Some(Arc::new(RateLimiter::direct(
            Quota::per_second(bps).allow_burst(burst),
        )))
    }

    fn new(bps: Option<NonZeroU32>) -> Self {
        Self(ArcSwapOption::new(Self::new_inner(bps)))
    }

    async fn acquire(&self, size: NonZeroU32) -> anyhow::Result<()> {
        let lim = self.0.load().clone();
        if let Some(rl) = lim.as_ref() {
            rl.until_n_ready(size).await?;
        }
        Ok(())
    }

    fn set(&self, limit: Option<NonZeroU32>) {
        let new = Self::new_inner(limit);
        self.0.swap(new);
    }
}

pub struct Limits {
    down: Limit,
    up: Limit,
}

impl Limits {
    pub fn new(config: LimitsConfig) -> Self {
        Self {
            down: Limit::new(config.download_bps),
            up: Limit::new(config.upload_bps),
        }
    }

    pub async fn prepare_for_upload(&self, len: NonZeroU32) -> anyhow::Result<()> {
        self.up.acquire(len).await
    }

    pub async fn prepare_for_download(&self, len: NonZeroU32) -> anyhow::Result<()> {
        self.down.acquire(len).await
    }

    pub fn set_upload_bps(&self, bps: Option<NonZeroU32>) {
        self.up.set(bps);
    }

    pub fn set_download_bps(&self, bps: Option<NonZeroU32>) {
        self.down.set(bps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn low_download_limit_handles_standard_chunk_without_insufficient_capacity() {
        let limits = Limits::new(LimitsConfig {
            download_bps: NonZeroU32::new(16_384),
            upload_bps: None,
        });
        limits
            .prepare_for_download(NonZeroU32::new(16_384).unwrap())
            .await
            .expect("16 KiB chunk should succeed at 16 KiB/s limit");

        limits.set_download_bps(NonZeroU32::new(10_240));
        limits
            .prepare_for_download(NonZeroU32::new(32_768).unwrap())
            .await
            .expect("32 KiB chunk should succeed even below 32 KiB/s limit");

        limits.set_download_bps(None);
        limits
            .prepare_for_download(NonZeroU32::new(65_536).unwrap())
            .await
            .expect("unlimited download should always succeed");
    }
}
