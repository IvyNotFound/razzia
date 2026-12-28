//! Jeux Humble Bundle. La base ne reçoit que ce que l'interface affiche : aucune clé n'arrive ici.

use super::{Db, DbError, Result, date, parse, parse_date, text};
use chrono::{DateTime, NaiveDate, Utc};
use razzia_contracts::humble::*;
use rusqlite::{Row, named_params, params};

const READ_AT: &str = "humble_read_at";
const COLUMNS: &str =
    "item_id, title, origin, platform, expiry, kind, bundle, keyless, owned, state";

impl Db {
    pub(crate) fn humble_list(&self) -> Result<HumbleList> {
        let read_at = self.setting(READ_AT)?.map(parse_date).transpose()?;
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM humble_item WHERE account_id = ?1 ORDER BY position, item_id"
        ))?;
        let mut rows = stmt.query([&self.account.0])?;
        let mut entries = vec![];
        while let Some(row) = rows.next()? {
            entries.push(entry(row)?);
        }
        Ok(HumbleList { read_at, entries })
    }

    pub(crate) fn humble_entry(&self, id: &HumbleItemId) -> Result<Option<HumbleEntry>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM humble_item WHERE account_id = ?1 AND item_id = ?2"
        ))?;
        let mut rows = stmt.query([&self.account.0, &id.0])?;
        rows.next()?.map(entry).transpose()
    }

    /// Remplace la liste. L'état de chaque jeu est gardé, et un jeu à vérifier reste même si Humble
    /// ne le montre plus : son réglage « masquer les clés révélées » suffit à le cacher.
    pub(crate) fn save_humble_list(&self, items: &[HumbleItem], now: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            // Les absents gardés passent à la fin.
            tx.execute(
                "UPDATE humble_item SET position = -1 WHERE account_id = ?1",
                [&self.account.0],
            )?;
            let mut stmt = tx.prepare_cached(
                "INSERT INTO humble_item (account_id, item_id, position, title, origin, platform,
                   expiry, kind, bundle, keyless, owned, updated_at)
                 VALUES (:account, :id, :position, :title, :origin, :platform, :expiry, :kind,
                   :bundle, :keyless, :owned, :now)
                 ON CONFLICT (account_id, item_id) DO UPDATE SET position = excluded.position,
                   title = excluded.title, origin = excluded.origin, platform = excluded.platform,
                   expiry = excluded.expiry, kind = excluded.kind, bundle = excluded.bundle,
                   keyless = excluded.keyless, owned = excluded.owned,
                   updated_at = excluded.updated_at",
            )?;
            for (position, item) in (0i64..).zip(items) {
                stmt.execute(named_params! {
                    ":account": self.account.0,
                    ":id": item.id.0,
                    ":position": position,
                    ":title": item.title,
                    ":origin": item.from,
                    ":platform": text(item.platform)?,
                    ":expiry": match item.expiry {
                        KeyExpiry::None => "none".into(),
                        KeyExpiry::Unreadable => "unreadable".into(),
                        KeyExpiry::On { date } => date.to_string(),
                    },
                    ":kind": text(item.kind)?,
                    ":bundle": item.bundle,
                    ":keyless": item.keyless,
                    ":owned": text(item.owned)?,
                    ":now": date(now),
                })?;
            }
            tx.execute(
                "DELETE FROM humble_item WHERE account_id = ?1 AND position = -1
                   AND state <> 'to_check'",
                [&self.account.0],
            )?;
            tx.execute(
                "UPDATE humble_item SET position = ?2 WHERE account_id = ?1 AND position = -1",
                params![self.account.0, items.len() as i64],
            )?;
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [READ_AT, &date(now)],
            )?;
            Ok(())
        })
    }

    pub(crate) fn set_humble_state(
        &self,
        id: &HumbleItemId,
        state: HumbleState,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let changed = self.conn().execute(
            "UPDATE humble_item SET state = ?3, updated_at = ?4
             WHERE account_id = ?1 AND item_id = ?2",
            params![self.account.0, id.0, text(state)?, date(now)],
        )?;
        if changed == 1 {
            Ok(())
        } else {
            Err(DbError::Missing)
        }
    }

    /// Déconnexion : il ne reste rien de ce compte.
    pub(crate) fn clear_humble(&self) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM humble_item WHERE account_id = ?1",
                [&self.account.0],
            )?;
            tx.execute("DELETE FROM setting WHERE key = ?1", [READ_AT])?;
            Ok(())
        })
    }
}

fn entry(r: &Row) -> Result<HumbleEntry> {
    let expiry: String = r.get("expiry")?;
    Ok(HumbleEntry {
        item: HumbleItem {
            id: HumbleItemId(r.get("item_id")?),
            title: r.get("title")?,
            from: r.get("origin")?,
            platform: parse(r.get("platform")?)?,
            expiry: match expiry.as_str() {
                "none" => KeyExpiry::None,
                day => day
                    .parse::<NaiveDate>()
                    .map_or(KeyExpiry::Unreadable, |date| KeyExpiry::On { date }),
            },
            kind: parse(r.get("kind")?)?,
            bundle: r.get("bundle")?,
            keyless: r.get("keyless")?,
            owned: parse(r.get("owned")?)?,
        },
        state: parse(r.get("state")?)?,
    })
}
