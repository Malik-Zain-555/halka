use browser_core::session::{SavedTab, Session};
use rusqlite::{Connection, Result, params};

pub fn load(db: &Connection) -> Result<Session> {
    let mut query = db.prepare("SELECT url, title, pinned, muted, icon, active FROM session_tab ORDER BY position")?;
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
            icon: r.get::<_, Option<Vec<u8>>>(4)?.map(Into::into),
        });
    }
    Ok(out)
}

/// All or nothing: a crash halfway leaves the previous session.
pub fn save(db: &mut Connection, s: &Session) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute("DELETE FROM session_tab", [])?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO session_tab(position, url, title, pinned, muted, active, icon) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (i, t) in s.tabs.iter().enumerate() {
            insert.execute(params![i as i64, t.url, t.title, t.pinned, t.muted, i == s.active, t.icon.as_deref()])?;
        }
    }
    tx.commit()
}
