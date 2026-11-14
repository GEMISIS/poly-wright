//! Telling Models & media how long each media model's sound or clip can
//! run, newest last.
//!
//! A report reads the user's settings and the catalog, then emits the
//! rows ([`Event::MediaLimits`]). Two reports can overlap (two forgets in
//! a row, a correction while the limit scout's report is on its way), and
//! the page keeps whichever came last: emitted in the other order from
//! their reads, a row the user just forgot would show again.
//!
//! So each report takes a ticket in the same hold of the settings lock
//! that every settings write takes ([`Service::record_in_settings`]): the
//! tickets are in the order of what the reports read. A report goes out
//! only when no later ticket went out before it; one that would carry an
//! older state is dropped, since a newer one is already shown.
//!
//! The settings lock is held only across reading the settings and taking
//! the ticket, never across the catalog read ([`Service::snapshot`]), and
//! the lock on the last ticket sent only across the emit; neither path
//! waits on the other while holding its lock, so no report waits on
//! another or on the worker.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use polywright_core::capability::limits::{self, MediaLimit, documented};
use polywright_core::capability::resolve::Catalog;
use polywright_core::worker::Event;

use crate::service::Service;

/// The order limit reports go out in: the last ticket taken, and the last
/// sent.
#[derive(Debug, Default)]
pub(crate) struct ReportOrder {
    /// The last ticket a report took.
    taken: AtomicU64,
    /// The ticket of the last report sent.
    sent: Mutex<u64>,
}

/// One report of the limits, read and not yet sent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LimitsReport {
    /// Its place in the order of what reports read.
    ticket: u64,
    /// The rows.
    pub(crate) rows: Vec<MediaLimit>,
    /// Whether the web tools a look-up needs are there.
    web_research: bool,
}

impl Service {
    /// Say how long each media model's sound or clip can run, as Models &
    /// media shows it ([`documented::rows`]), unless a newer report went
    /// out first.
    pub(crate) fn report_media_limits(&self) {
        let report = self.read_media_limits();
        self.send_media_limits(report);
    }

    /// Read what a report says: the settings and its ticket in one hold of
    /// the settings lock, then the catalog.
    pub(crate) fn read_media_limits(&self) -> LimitsReport {
        let (ticket, settings) = {
            let _held = self
                .settings_lock
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let ticket = self.limit_reports.taken.fetch_add(1, Ordering::SeqCst) + 1;
            (ticket, self.user_settings())
        };
        let rows = match self.snapshot() {
            Ok(snapshot) => {
                let catalog = Catalog {
                    models: &snapshot.0,
                    providers: &snapshot.1,
                    order: &snapshot.2,
                };
                documented::rows(&catalog, &self.unfit_marks(), &settings.limits)
            }
            Err(_) => settings
                .limits
                .iter()
                .map(|(model, seen)| limits::MediaLimit::of(model, seen))
                .collect(),
        };
        LimitsReport {
            ticket,
            rows,
            web_research: self.may_research(),
        }
    }

    /// Send `report`, unless one read after it was sent already.
    pub(crate) fn send_media_limits(&self, report: LimitsReport) {
        let mut sent = self
            .limit_reports
            .sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if report.ticket < *sent {
            return;
        }
        *sent = report.ticket;
        self.emit(Event::MediaLimits {
            limits: report.rows,
            web_research: report.web_research,
        });
    }
}

#[cfg(test)]
mod tests;
