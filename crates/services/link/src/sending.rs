//! The segments on their way to a device: what has left the server, what has arrived, and the samples they make.

use std::time::Instant;

use crate::links::Links;

/// A segment on its way to a device, until the next one is asked: what has left the server may still wait in a proxy.
#[derive(Clone, Copy)]
pub(crate) struct Sending {
    segment: i64,
    total: usize,
    since: Instant,
    sent: usize,
    /// Where it was at the report before, or at its start: what left since is what the link takes. The first bytes go at once
    /// into the buffers on the way.
    before: (Instant, usize),
}

impl Links {
    /// Segment `n` is asked from the device: the delivery before it is measured, and returned in bits per second when nothing paced it.
    pub fn measure(&self, device: &str, n: i64) -> Option<f64> {
        let device = &self.key(device);
        self.sending.lock().unwrap().remove(device);
        let sample = self.devices.asked(device, Instant::now(), n, self.segment_length(device, n));
        if let Some(bps) = sample {
            // The delivery before this request, measured by it: kept in the device's live window, persisted when due. The
            // task runs in the request's application context, which the cache needs.
            let owned = device.clone();
            if let Err(error) = laravel::task::background(async move {
                let links = laravel::resolve::<Links>().await?;
                links.record(&owned, bps).await;
                Ok(())
            }) {
                tracing::warn!(%error, device, "adaptive bitrate: the sample was not recorded");
            }
        }
        sample
    }

    /// `sent` of the `total` bytes of segment `segment` have left for the device.
    pub fn sending(&self, device: &str, segment: i64, sent: usize, total: usize) {
        let mut all = self.sending.lock().unwrap();
        let now = Instant::now();
        let on_its_way = all.entry(self.key(device)).or_insert(Sending { segment, total, since: now, sent, before: (now, sent) });
        if on_its_way.segment != segment {
            *on_its_way = Sending { segment, total, since: now, sent, before: (now, sent) };
        }
        on_its_way.sent = sent;
    }

    /// The seconds the segment on its way still takes, at least, and the most the link carries as it shows, bits per second.
    pub(crate) fn arrival(&self, device: &str, now: Instant) -> Option<(f64, f64)> {
        let mut all = self.sending.lock().unwrap();
        let s = all.get_mut(device)?;
        let (at, sent) = std::mem::replace(&mut s.before, (now, s.sent));
        let whole = s.total as f64 * 8.0 / now.duration_since(s.since).as_secs_f64().max(f64::EPSILON);
        let link = (s.sent - sent.min(s.sent)) as f64 * 8.0 / now.duration_since(at).as_secs_f64().max(f64::EPSILON);
        let left = if s.sent < s.total { (s.total - s.sent) as f64 * 8.0 / link.max(1.0) } else { 0.0 };
        Some((left, whole))
    }

    /// A segment of `bytes` was delivered to the device, its first body byte polled at `body_at`. The ABR measures it at the
    /// device's next request (`asked`), so a body dropped before its end is not reported.
    pub fn delivered(&self, device: &str, index: i64, body_at: Instant, bytes: usize) {
        let device = self.key(device);
        let cut = self.cut_of(&device, index);
        if let (Some((start, end)), Some(watch)) = (cut.filter(|(start, end)| end > start), self.watches.lock().unwrap().get_mut(&device)) {
            // Told as it leaves: it is the one on its way.
            (watch.weight, watch.segment) = (Some((bytes as f64 * 8.0 / (end - start)) as i64), end - start);
        }
        let end = cut.map_or_else(|| self.devices.segment_end(&device, index), |(_, end)| end);
        self.devices.delivered_to(&device, index, end, body_at, bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::Watch;

    #[test]
    fn the_first_segment_of_a_device_measures_nothing() {
        assert_eq!(Links::default().measure("test-sending-first", 0), None);
    }

    #[test]
    fn a_device_with_nothing_on_its_way_has_no_arrival() {
        assert_eq!(Links::default().arrival("test-sending-none", Instant::now()), None);
    }

    #[test]
    fn a_segment_fully_sent_leaves_nothing_to_wait_for() {
        let links = Links::default();
        links.sending("test-sending-whole", 0, 1000, 1000);
        let (left, whole) = links.arrival("test-sending-whole", Instant::now()).unwrap();
        assert_eq!(left, 0.0);
        assert!(whole > 0.0);
    }

    #[test]
    fn a_segment_part_sent_still_has_something_to_wait_for() {
        let links = Links::default();
        links.sending("test-sending-part", 0, 100, 1000);
        let (left, whole) = links.arrival("test-sending-part", Instant::now()).unwrap();
        assert!(left > 0.0 && whole > 0.0);
    }

    #[test]
    fn a_new_segment_restarts_the_count_of_the_one_on_its_way() {
        let links = Links::default();
        links.sending("test-sending-new", 0, 100, 1000);
        links.sending("test-sending-new", 1, 0, 2000);
        let all = links.sending.lock().unwrap();
        let on_its_way = all.get("test-sending-new").unwrap();
        assert_eq!((on_its_way.segment, on_its_way.total, on_its_way.sent), (1, 2000, 0));
    }

    #[test]
    fn a_delivery_with_a_cut_is_weighed_by_its_length() {
        let links = Links::default();
        let device = "test-sending-weight";
        links.watches.lock().unwrap().insert(device.to_owned(), Watch::new(None, Instant::now(), std::time::Duration::ZERO));
        links.requested(device, 0, 0.0, 3.0);
        links.delivered(device, 0, Instant::now(), 300_000);
        let watches = links.watches.lock().unwrap();
        assert_eq!(watches[device].weight, Some(800_000), "2.4 Mbit over 3 s");
        assert_eq!(watches[device].segment, 3.0);
    }

    #[test]
    fn a_delivery_without_a_watch_changes_nothing() {
        let links = Links::default();
        links.requested("test-sending-unwatched", 0, 0.0, 3.0);
        links.delivered("test-sending-unwatched", 0, Instant::now(), 300_000);
        assert!(links.watches.lock().unwrap().is_empty());
    }
}
