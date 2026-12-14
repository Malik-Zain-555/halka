use browser_core::{
    history::{Entry, History},
    session::{SavedTab, Session},
};
use rusqlite::{Connection, Result, params};

pub fn load(db: &Connection) -> Result<Session> {
    let mut query = db.prepare("SELECT url, title, pinned, muted, icon, active, scroll, awake FROM session_tab ORDER BY position")?;
    let mut rows = query.query([])?;
    let mut out = Session::default();
    while let Some(r) = rows.next()? {
        if r.get(5)? {
            out.active = out.tabs.len();
        }
        out.tabs.push(SavedTab {
            url: r.get(0)?,
            title: r.get(1)?,
            pinned: r.get(2)?,
            muted: r.get(3)?,
            awake: r.get(7)?,
            icon: r.get::<_, Option<Vec<u8>>>(4)?.map(Into::into),
            history: History::default(),
            scroll: r.get(6)?,
        });
    }
    let mut query = db.prepare("SELECT tab, step, url, title FROM session_history ORDER BY tab, step")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let Some(tab) = out.tabs.get_mut(r.get::<_, u32>(0)? as usize) else { continue };
        let entry = Entry { url: r.get(2)?, title: r.get(3)? };
        let list = if r.get::<_, i64>(1)? < 0 { &mut tab.history.back } else { &mut tab.history.forward };
        list.push(entry);
    }
    Ok(out)
}

/// All or nothing: a crash halfway leaves the previous session.
pub fn save(db: &mut Connection, s: &Session) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute("DELETE FROM session_tab", [])?;
    tx.execute("DELETE FROM session_history", [])?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO session_tab(position, url, title, pinned, muted, active, icon, scroll, awake)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        let mut insert_page = tx.prepare("INSERT INTO session_history(tab, step, url, title) VALUES (?1, ?2, ?3, ?4)")?;
        for (i, t) in s.tabs.iter().enumerate() {
            let icon = t.icon.as_deref();
            insert.execute(params![i as i64, t.url, t.title, t.pinned, t.muted, i == s.active, icon, t.scroll, t.awake])?;
            let count = t.history.back.len() as i64;
            let back = t.history.back.iter().enumerate().map(|(n, e)| (n as i64 - count, e));
            let forward = t.history.forward.iter().enumerate().map(|(n, e)| (n as i64 + 1, e));
            for (step, e) in back.chain(forward) {
                insert_page.execute(params![i as i64, step, e.url, e.title])?;
            }
        }
    }
    tx.commit()
}
