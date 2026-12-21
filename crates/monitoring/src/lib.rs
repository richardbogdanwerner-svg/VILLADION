//! Monitoring: live metrics derived from real subsystem counters, plus the
//! persistent run history used by the Statistics page.

pub mod metrics;
pub mod statistics;

pub use metrics::{MetricSample, MetricsHub, MetricsSnapshot};
pub use statistics::{RunRecord, StatisticsStore, StatsSummary, MAX_RECORDS, STATS_SCHEMA};
