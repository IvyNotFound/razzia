//! The guarantees carried by the database itself.
#![allow(clippy::unwrap_used)]
use rusqlite::{Connection, params};

fn db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    c.execute_batch(razzia_contracts::SCHEMA_V1).unwrap();
    for id in ["epic:a", "epic:b"] {
        offer(&c, id, "confirmed", None).unwrap();
    }
    c
}

fn offer(c: &Connection, id: &str, state: &str, reason: Option<&str>) -> rusqlite::Result<usize> {
    c.execute(
        "INSERT INTO offer (account_id, offer_id, store, kind, title, product_ref, page_url, state, reason, detected_at, updated_at)
         VALUES ('default', ?1, 'epic', 'game', 't', 'p', 'u', ?2, ?3, 'd', 'd')",
        params![id, state, reason],
    )
}

fn attempt(
    c: &Connection,
    id: &str,
    cycle: i64,
    clicked: bool,
    finished: bool,
) -> rusqlite::Result<usize> {
    c.execute(
        "INSERT INTO attempt (account_id, offer_id, cycle, started_at, proof_json, click_committed_at, finished_at, outcome)
         VALUES ('default', ?1, ?2, 'd', '{}', ?3, ?4, ?5)",
        params![id, cycle, clicked.then_some("d"), finished.then_some("d"), finished.then_some("ok")],
    )
}

#[test]
fn only_one_attempt_can_be_open() {
    let c = db();
    attempt(&c, "epic:a", 1, false, false).unwrap();
    assert!(attempt(&c, "epic:b", 1, false, false).is_err());
}

#[test]
fn an_offer_gets_one_final_click_per_cycle() {
    let c = db();
    attempt(&c, "epic:a", 1, true, true).unwrap();
    assert!(attempt(&c, "epic:a", 1, true, true).is_err());
    attempt(&c, "epic:a", 1, false, true).unwrap();
    attempt(&c, "epic:a", 2, true, true).unwrap();
}

#[test]
fn a_click_needs_a_proof() {
    let c = db();
    let r = c.execute(
        "INSERT INTO attempt (account_id, offer_id, cycle, started_at, click_committed_at) VALUES ('default', 'epic:a', 1, 'd', 'd')",
        [],
    );
    assert!(r.is_err());
}

#[test]
fn states_carry_their_reason() {
    let c = db();
    assert!(offer(&c, "epic:c", "failed", None).is_err());
    assert!(offer(&c, "epic:c", "confirmed", Some("network")).is_err());
    offer(&c, "epic:c", "failed", Some("network")).unwrap();
}

#[test]
fn a_mystery_game_can_never_be_claimed() {
    let c = db();
    assert!(
        c.execute(
            "UPDATE offer SET kind = 'mystery' WHERE offer_id = 'epic:a'",
            []
        )
        .is_err()
    );
}
