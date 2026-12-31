use crate::Telemetry;
use std::collections::VecDeque;

const HISTORY_ROWS: usize = 2_048;
const RECENT_DETECTIONS: usize = 4;
const ARCHIVED_DETECTIONS: usize = 128;

pub struct EventHistory {
    events: VecDeque<Telemetry>,
    archived: VecDeque<Telemetry>,
    detections: VecDeque<Telemetry>,
}

impl Default for EventHistory {
    fn default() -> Self {
        Self {
            events: VecDeque::with_capacity(HISTORY_ROWS),
            archived: VecDeque::with_capacity(ARCHIVED_DETECTIONS),
            detections: VecDeque::with_capacity(RECENT_DETECTIONS),
        }
    }
}

impl EventHistory {
    pub fn record(&mut self, event: Telemetry) {
        // Move anomalies only on eviction. Multiple reports can share a timestamp.
        if self.events.len() == HISTORY_ROWS
            && let Some(old) = self.events.pop_front()
            && old.detection.anomaly
        {
            if self.archived.len() == ARCHIVED_DETECTIONS {
                self.archived.pop_front();
            }
            self.archived.push_back(old);
        }
        if event.detection.anomaly {
            if self.detections.len() == RECENT_DETECTIONS {
                self.detections.pop_front();
            }
            self.detections.push_back(event);
        }
        self.events.push_back(event);
    }

    pub fn newest_first(&self) -> impl Iterator<Item = &Telemetry> {
        self.events.iter().rev().chain(self.archived.iter().rev())
    }

    pub fn recent_detections(&self) -> impl Iterator<Item = &Telemetry> {
        self.detections.iter().rev()
    }

    pub fn clear(&mut self) {
        self.events.clear();
        self.archived.clear();
        self.detections.clear();
    }
}
