//! Publish simulation events to an explicitly isolated Fabric broker journal.
use digitalrust_simulation::{Event, Publisher};
use r3akt_event_broker::{Broker, Config, Context, EventEnvelope, PublishRequest, Route};
use std::io::{self, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Validate an exercise run id (the broker scope suffix) before opening a journal.
pub fn validate_run_id(run_id: &str) -> Result<(), String> {
    if run_id.is_empty()
        || run_id.len() > 100
        || !run_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(
            "exercise run id must be 1–100 ASCII letters, digits, dots, underscores or hyphens"
                .into(),
        );
    }
    Ok(())
}

pub struct Fabric {
    broker: Broker,
    scope: String,
    run_id: String,
    console: bool,
}
impl Fabric {
    pub fn open(path: impl AsRef<Path>, run_id: String, console: bool) -> Result<Self, String> {
        validate_run_id(&run_id)?;
        Ok(Self {
            broker: Broker::open(path, Config::default()).map_err(|e| e.to_string())?,
            scope: format!("synthetic-exercise:{run_id}"),
            run_id,
            console,
        })
    }
}
impl Publisher for Fabric {
    fn publish(&mut self, event: &Event) -> Result<(), String> {
        if !event.synthetic_exercise {
            return Err("Fabric simulation adapter accepts synthetic events only".into());
        }
        let id = format!("{}.{}", self.run_id, event.sequence);
        let occurred_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs() as i64;
        let request = PublishRequest {
            operation_id: id.clone(),
            completion_reserve: 0,
            event: EventEnvelope {
                version: 1,
                occurred_at,
                origin: "digitalrust-simulation".into(),
                correlation_id: Some(self.run_id.clone()),
                event_id: id,
                event_type: event.event_type.clone(),
                route: Route {
                    topic: "synthetic.simulation".into(),
                    subject: None,
                },
                payload: serde_json::to_value(event).map_err(|e| e.to_string())?,
            },
        };
        self.broker
            .publish(
                Context {
                    owner: "synthetic-simulation",
                    scope: &self.scope,
                },
                &request,
            )
            .map_err(|e| e.to_string())?;
        if self.console {
            let line = serde_json::to_string(event).map_err(|e| e.to_string())?;
            if let Err(error) = writeln!(io::stdout().lock(), "{line}") {
                self.console = false;
                let _ = writeln!(
                    io::stderr().lock(),
                    "console output disconnected: {error}; Fabric publication continues"
                );
            }
        }
        Ok(())
    }
}

/// A batch of synthetic events fetched from the broker journal, awaiting acknowledgement.
pub struct FetchedBatch {
    pub events: Vec<Event>,
    ack: Option<r3akt_event_broker::AckStoredRequest>,
}
impl FetchedBatch {
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

/// Independent local journal subscriber. The caller supplies the authenticated exercise scope.
pub struct Observer {
    broker: Broker,
    scope: String,
    consumer: String,
}
impl Observer {
    pub fn open(path: impl AsRef<Path>, run_id: &str, consumer: &str) -> Result<Self, String> {
        use r3akt_event_broker::storage::BrokerError;
        use r3akt_event_broker::{ConsumerId, ResumeRequest, SubscriptionStart};
        validate_run_id(run_id)?;
        if consumer.is_empty() || consumer.len() > 100 || consumer.trim() != consumer {
            return Err(
                "observer consumer id must be 1–100 non-whitespace-padded characters".into(),
            );
        }
        let mut broker = Broker::open(path, Config::default()).map_err(|e| e.to_string())?;
        let scope = format!("synthetic-exercise:{run_id}");
        let route = Route {
            topic: "synthetic.simulation".into(),
            subject: None,
        };
        let context = Context {
            owner: "synthetic-simulation",
            scope: &scope,
        };
        let subscribed = broker.subscribe(
            context,
            &route,
            ConsumerId(consumer.into()),
            SubscriptionStart::EarliestAvailable,
        );
        let mut observer = Self {
            broker,
            scope: scope.clone(),
            consumer: consumer.into(),
        };
        match subscribed {
            Ok(_) => {}
            // The broker exposes existence only through this typed error code; it never resets a consumer.
            Err(e)
                if std::error::Error::source(&e)
                    .and_then(|e| e.downcast_ref::<BrokerError>())
                    .is_some_and(|e| e.code == "BROKER_CONSUMER_EXISTS") =>
            {
                // No local custody store and no public checkpoint query: a fetch reports the broker's
                // acknowledged position (`start`) and journal id without advancing it, and any
                // outstanding unacked batch is replayed again by the next fetch.
                let probe = observer.batch()?;
                observer
                    .broker
                    .resume(
                        context,
                        &route,
                        ResumeRequest {
                            consumer_id: ConsumerId(consumer.into()),
                            identity: String::new(),
                            journal_id: Some(probe.journal_id),
                            stored: probe.start,
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
        Ok(observer)
    }
    fn batch(&mut self) -> Result<r3akt_event_broker::BrokerBatch, String> {
        use r3akt_event_broker::{ConsumerId, FetchRequest, MAX_BATCH_BYTES};
        let route = Route {
            topic: "synthetic.simulation".into(),
            subject: None,
        };
        let context = Context {
            owner: "synthetic-simulation",
            scope: &self.scope,
        };
        self.broker
            .fetch(
                context,
                &route,
                FetchRequest {
                    consumer_id: ConsumerId(self.consumer.clone()),
                    identity: String::new(),
                    max_events: 128,
                    max_bytes: MAX_BATCH_BYTES,
                },
            )
            .map_err(|e| e.to_string())
    }
    /// Fetch a batch without acknowledging it; call [`Self::ack`] after processing succeeds.
    pub fn fetch_unacked(&mut self) -> Result<FetchedBatch, String> {
        use r3akt_event_broker::AckStoredRequest;
        let batch = self.batch()?;
        let events: Vec<Event> = batch
            .events
            .iter()
            .map(|e| {
                serde_json::from_value(e.payload["payload"].clone()).map_err(|e| e.to_string())
            })
            .collect::<Result<_, _>>()?;
        if events.iter().any(|e| !e.synthetic_exercise) {
            return Err("non-synthetic event in exercise journal".into());
        }
        let ack = (!events.is_empty()).then_some(AckStoredRequest {
            consumer_id: batch.consumer_id,
            identity: String::new(),
            journal_id: batch.journal_id,
            end: batch.end,
            receipt: batch.receipt,
        });
        Ok(FetchedBatch { events, ack })
    }
    /// Acknowledge a previously fetched batch so the broker can advance this consumer's checkpoint.
    pub fn ack(&mut self, batch: FetchedBatch) -> Result<(), String> {
        let Some(ack) = batch.ack else {
            return Ok(());
        };
        let route = Route {
            topic: "synthetic.simulation".into(),
            subject: None,
        };
        let context = Context {
            owner: "synthetic-simulation",
            scope: &self.scope,
        };
        self.broker
            .ack(context, &route, ack)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    /// Convenience wrapper that fetches and immediately acknowledges a batch.
    pub fn fetch(&mut self) -> Result<Vec<Event>, String> {
        let mut batch = self.fetch_unacked()?;
        let events = std::mem::take(&mut batch.events);
        self.ack(batch)?;
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use r3akt_event_broker::{ConsumerId, FetchRequest, MAX_BATCH_BYTES, SubscriptionStart};
    #[test]
    fn publishes_synthetic_event_in_exercise_scope() {
        let dir = tempfile::tempdir().unwrap();
        let mut fabric =
            Fabric::open(dir.path().join("broker.sqlite"), "run-1".into(), false).unwrap();
        let route = Route {
            topic: "synthetic.simulation".into(),
            subject: None,
        };
        let context = Context {
            owner: "synthetic-simulation",
            scope: "synthetic-exercise:run-1",
        };
        fabric
            .broker
            .subscribe(
                context,
                &route,
                ConsumerId("observer".into()),
                SubscriptionStart::EarliestAvailable,
            )
            .unwrap();
        let mut event = Event {
            simulation_id: "sim".into(),
            entity_id: Some("entity".into()),
            event_type: "entity.state".into(),
            simulation_time_ms: 1000,
            sequence: 1,
            synthetic_exercise: true,
            payload: serde_json::json!({"value":2}),
        };
        fabric.publish(&event).unwrap();
        let batch = fabric
            .broker
            .fetch(
                context,
                &route,
                FetchRequest {
                    consumer_id: ConsumerId("observer".into()),
                    identity: String::new(),
                    max_events: 128,
                    max_bytes: MAX_BATCH_BYTES,
                },
            )
            .unwrap();
        assert_eq!(batch.events.len(), 1);
        assert_eq!(batch.events[0].payload["payload"]["simulation_id"], "sim");
        assert_eq!(
            batch.events[0].payload["payload"]["synthetic_exercise"],
            true
        );
        event.synthetic_exercise = false;
        assert!(fabric.publish(&event).is_err());
    }

    fn synthetic(sequence: u64, sim: &str) -> Event {
        Event {
            simulation_id: sim.into(),
            entity_id: None,
            event_type: "simulation.tick".into(),
            simulation_time_ms: sequence * 1000,
            sequence,
            synthetic_exercise: true,
            payload: serde_json::json!({}),
        }
    }

    #[test]
    fn observers_are_isolated_by_exercise_scope() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broker.sqlite");
        let mut a = Fabric::open(&path, "run-a".into(), false).unwrap();
        let mut b = Fabric::open(&path, "run-b".into(), false).unwrap();
        let mut observer_a = Observer::open(&path, "run-a", "viewer-a").unwrap();
        let mut observer_b = Observer::open(&path, "run-b", "viewer-b").unwrap();
        a.publish(&synthetic(1, "a")).unwrap();
        b.publish(&synthetic(1, "b")).unwrap();
        assert_eq!(observer_a.fetch().unwrap(), vec![synthetic(1, "a")]);
        assert_eq!(observer_b.fetch().unwrap(), vec![synthetic(1, "b")]);
    }

    #[test]
    fn late_observer_receives_retained_events_not_pruned_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broker.sqlite");
        let mut fabric = Fabric::open(&path, "exercise".into(), false).unwrap();
        let mut first = Observer::open(&path, "exercise", "first").unwrap();
        fabric.publish(&synthetic(1, "sim")).unwrap();
        assert_eq!(first.fetch().unwrap(), vec![synthetic(1, "sim")]);
        fabric.publish(&synthetic(2, "sim")).unwrap();
        let mut later = Observer::open(&path, "exercise", "later").unwrap();
        assert_eq!(later.fetch().unwrap(), vec![synthetic(2, "sim")]);
    }

    #[test]
    fn unacked_batch_is_redelivered_until_acknowledged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broker.sqlite");
        let mut fabric = Fabric::open(&path, "exercise".into(), false).unwrap();
        let mut observer = Observer::open(&path, "exercise", "durable").unwrap();
        fabric.publish(&synthetic(1, "sim")).unwrap();
        fabric.publish(&synthetic(2, "sim")).unwrap();
        let first = observer.fetch_unacked().unwrap();
        assert_eq!(first.events, vec![synthetic(1, "sim"), synthetic(2, "sim")]);
        drop(first);
        let redelivered = observer.fetch_unacked().unwrap();
        assert_eq!(
            redelivered.events,
            vec![synthetic(1, "sim"), synthetic(2, "sim")]
        );
        observer.ack(redelivered).unwrap();
        assert!(observer.fetch_unacked().unwrap().is_empty());
    }

    #[test]
    fn reopened_observer_redelivers_unacked_batch_then_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broker.sqlite");
        let mut fabric = Fabric::open(&path, "exercise".into(), false).unwrap();
        let mut observer = Observer::open(&path, "exercise", "durable").unwrap();
        fabric.publish(&synthetic(1, "sim")).unwrap();
        assert_eq!(observer.fetch().unwrap(), vec![synthetic(1, "sim")]);
        fabric.publish(&synthetic(2, "sim")).unwrap();
        assert_eq!(
            observer.fetch_unacked().unwrap().events,
            vec![synthetic(2, "sim")]
        );
        drop(observer);
        fabric.publish(&synthetic(3, "sim")).unwrap();
        let mut observer = Observer::open(&path, "exercise", "durable").unwrap();
        assert_eq!(observer.fetch().unwrap(), vec![synthetic(2, "sim")]);
        assert_eq!(observer.fetch().unwrap(), vec![synthetic(3, "sim")]);
    }

    #[test]
    fn validates_run_id_and_consumer_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broker.sqlite");
        assert!(Fabric::open(&path, "".into(), false).is_err());
        assert!(Fabric::open(&path, "bad:id".into(), false).is_err());
        assert!(Observer::open(&path, "", "obs").is_err());
        assert!(Observer::open(&path, "bad:id", "obs").is_err());
        assert!(Observer::open(&path, "good-run", "").is_err());
        assert!(Observer::open(&path, "good-run", " padded ").is_err());
    }
}
