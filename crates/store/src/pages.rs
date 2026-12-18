//! Browsing history and bookmarks. Everything stays on disk and is looked up through SQLite's word index.
//!
//! The index doesn't hold the text itself, so it has to be told about every change: see `index` and `unindex`.

use crate::Note;
use browser_core::{
    bookmarks::Bookmark,
    library::Row,
    suggest::{self, Candidate, Suggestion},
};
use rusqlite::{Connection, OptionalExtension, Result, params};
use std::collections::HashSet;

/// How many recently added and how many much-used pages are weighed against each other.
const CONSIDERED: usize = 300;
const BOOKMARKS_CONSIDERED: usize = 100;
pub const PAGE_OF_ROWS: usize = 200;
const SEARCH_ROWS: usize = 500;
/// Separates folder names. Can't be typed, and doesn't occur in bookmark files.
const FOLDERS: char = '\u{1F}';

// ---- The word index ----

fn index(db: &Connection, table: &str, id: i64, url: &str, title: &str) -> Result<()> {
    db.prepare_cached(&format!("INSERT INTO {table}_words(rowid, url, title) VALUES (?1, ?2, ?3)"))?.execute(params![id, url, title])?;
    Ok(())
}

/// `url` and `title` must be exactly what was indexed.
fn unindex(db: &Connection, table: &str, id: i64, url: &str, title: &str) -> Result<()> {
    let sql = format!("INSERT INTO {table}_words({table}_words, rowid, url, title) VALUES ('delete', ?1, ?2, ?3)");
    db.prepare_cached(&sql)?.execute(params![id, url, title])?;
    Ok(())
}

/// Every word must occur; the last one may be only a beginning. `None` when there is nothing to look for.
fn query(text: &str) -> Option<String> {
    let words = suggest::words(text);
    // Quoted, so nothing in it is taken for search syntax. `words` contain no quotes.
    let query: Vec<String> = words.iter().map(|w| format!("\"{w}\"*")).collect();
    (!query.is_empty()).then(|| query.join(" "))
}

// ---- History ----

pub fn note(db: &Connection, note: &Note) -> Result<()> {
    match note {
        Note::Visit { url, title, typed, time } => visit(db, url, title, *typed, *time),
        Note::Title { url, title } => retitle(db, url, title),
    }
}

fn visit(db: &Connection, url: &str, title: &str, typed: bool, time: i64) -> Result<()> {
    let known = db.prepare_cached("SELECT id FROM page WHERE url = ?1")?.query_row([url], |r| r.get(0)).optional()?;
    let id = match known {
        Some(id) => {
            let sql = "UPDATE page SET visits = visits + 1, typed = typed + ?2, last = max(last, ?3) WHERE id = ?1";
            db.prepare_cached(sql)?.execute(params![id, typed, time])?;
            if !title.is_empty() {
                retitle(db, url, title)?;
            }
            id
        }
        None => {
            let sql = "INSERT INTO page(url, title, visits, typed, last) VALUES (?1, ?2, 1, ?3, ?4)";
            db.prepare_cached(sql)?.execute(params![url, title, typed, time])?;
            let id = db.last_insert_rowid();
            index(db, "page", id, url, title)?;
            id
        }
    };
    db.prepare_cached("INSERT INTO visit(page, time, typed) VALUES (?1, ?2, ?3)")?.execute(params![id, time, typed])?;
    Ok(())
}

fn retitle(db: &Connection, url: &str, title: &str) -> Result<()> {
    let old: Option<(i64, String)> =
        db.prepare_cached("SELECT id, title FROM page WHERE url = ?1")?.query_row([url], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((id, old)) = old.filter(|(_, old)| old != title && !title.is_empty()) else { return Ok(()) };
    unindex(db, "page", id, url, &old)?;
    db.prepare_cached("UPDATE page SET title = ?2 WHERE id = ?1")?.execute(params![id, title])?;
    index(db, "page", id, url, title)
}

fn remove_page(db: &Connection, id: i64, url: &str, title: &str) -> Result<()> {
    unindex(db, "page", id, url, title)?;
    db.prepare_cached("DELETE FROM visit WHERE page = ?1")?.execute([id])?;
    db.prepare_cached("DELETE FROM page WHERE id = ?1")?.execute([id])?;
    Ok(())
}

/// Forgets every visit to one address.
pub fn forget(db: &mut Connection, url: &str) -> Result<()> {
    let tx = db.transaction()?;
    let found: Option<(i64, String)> =
        tx.query_row("SELECT id, title FROM page WHERE url = ?1", [url], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    if let Some((id, title)) = found {
        remove_page(&tx, id, url, &title)?;
    }
    tx.commit()
}

/// Forgets visits from `since` (seconds since 1970) onwards, or all of them.
pub fn clear(db: &mut Connection, since: Option<i64>) -> Result<()> {
    let tx = db.transaction()?;
    match since {
        None => tx.execute_batch(
            "DELETE FROM visit; DELETE FROM page; INSERT INTO page_words(page_words) VALUES ('delete-all');",
        )?,
        Some(since) => {
            let touched: Vec<i64> = tx
                .prepare("SELECT DISTINCT page FROM visit WHERE time >= ?1")?
                .query_map([since], |r| r.get(0))?
                .collect::<Result<_>>()?;
            tx.execute("DELETE FROM visit WHERE time >= ?1", [since])?;
            for id in touched {
                let (visits, typed, last): (u32, u32, Option<i64>) = tx
                    .prepare_cached("SELECT count(*), coalesce(sum(typed), 0), max(time) FROM visit WHERE page = ?1")?
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                if let Some(last) = last {
                    tx.prepare_cached("UPDATE page SET visits = ?2, typed = ?3, last = ?4 WHERE id = ?1")?
                        .execute(params![id, visits, typed, last])?;
                } else {
                    let (url, title): (String, String) =
                        tx.prepare_cached("SELECT url, title FROM page WHERE id = ?1")?.query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                    remove_page(&tx, id, &url, &title)?;
                }
            }
        }
    }
    tx.commit()?;
    if since.is_none() {
        db.execute_batch("VACUUM")?;
    }
    // The log of recent changes still holds what was just deleted.
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
}

// ---- Bookmarks ----

/// Returns whether it was new.
fn add_bookmark(db: &Connection, b: &Bookmark) -> Result<bool> {
    let folder = b.folder.join(&FOLDERS.to_string());
    let added = db
        .prepare_cached("INSERT OR IGNORE INTO bookmark(url, title, folder, added) VALUES (?1, ?2, ?3, ?4)")?
        .execute(params![b.url, b.title, folder, b.added])?;
    if added > 0 {
        index(db, "bookmark", db.last_insert_rowid(), &b.url, &b.title)?;
    }
    Ok(added > 0)
}

/// Returns how many were new. The ones already there are left as they are.
pub fn add_bookmarks(db: &mut Connection, all: &[Bookmark]) -> Result<usize> {
    let tx = db.transaction()?;
    let mut new = 0;
    for b in all {
        new += add_bookmark(&tx, b)? as usize;
    }
    tx.commit()?;
    Ok(new)
}

pub fn remove_bookmark(db: &mut Connection, url: &str) -> Result<()> {
    let tx = db.transaction()?;
    let found: Option<(i64, String)> =
        tx.query_row("SELECT id, title FROM bookmark WHERE url = ?1", [url], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    if let Some((id, title)) = found {
        unindex(&tx, "bookmark", id, url, &title)?;
        tx.execute("DELETE FROM bookmark WHERE id = ?1", [id])?;
    }
    tx.commit()
}

pub fn is_bookmarked(db: &Connection, url: &str) -> Result<bool> {
    db.prepare_cached("SELECT 1 FROM bookmark WHERE url = ?1")?.exists([url])
}

pub fn all_bookmarks(db: &Connection) -> Result<Vec<Bookmark>> {
    db.prepare("SELECT url, title, folder, added FROM bookmark ORDER BY id")?
        .query_map([], |r| {
            let folder: String = r.get(2)?;
            let folder = folder.split(FOLDERS).filter(|f| !f.is_empty()).map(str::to_owned).collect();
            Ok(Bookmark { url: r.get(0)?, title: r.get(1)?, folder, added: r.get(3)? })
        })?
        .collect()
}

// ---- Lists ----

/// Newest first. Without a search, `before` continues after the last row of the previous call.
pub fn list_history(db: &Connection, text: &str, before: Option<i64>) -> Result<Vec<Row>> {
    let row = |r: &rusqlite::Row| Ok(Row { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, time: r.get(3)?, folder: String::new() });
    match query(text) {
        Some(_) if before.is_some() => Ok(Vec::new()),
        Some(q) => {
            let sql = "SELECT id, url, title, last FROM page WHERE id IN (SELECT rowid FROM page_words WHERE page_words MATCH ?1)
                       ORDER BY last DESC LIMIT ?2";
            db.prepare_cached(sql)?.query_map(params![q, SEARCH_ROWS as i64], row)?.collect()
        }
        None => {
            let sql = "SELECT v.id, p.url, p.title, v.time FROM visit v JOIN page p ON p.id = v.page
                       WHERE v.id < ?1 ORDER BY v.id DESC LIMIT ?2";
            db.prepare_cached(sql)?.query_map(params![before.unwrap_or(i64::MAX), PAGE_OF_ROWS as i64], row)?.collect()
        }
    }
}

pub fn list_bookmarks(db: &Connection, text: &str, before: Option<i64>) -> Result<Vec<Row>> {
    let row = |r: &rusqlite::Row| {
        let folder: String = r.get(4)?;
        Ok(Row { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, time: r.get(3)?, folder: folder.replace(FOLDERS, " \u{203A} ") })
    };
    match query(text) {
        Some(_) if before.is_some() => Ok(Vec::new()),
        Some(q) => {
            let sql = "SELECT id, url, title, added, folder FROM bookmark
                       WHERE id IN (SELECT rowid FROM bookmark_words WHERE bookmark_words MATCH ?1) ORDER BY id DESC LIMIT ?2";
            db.prepare_cached(sql)?.query_map(params![q, SEARCH_ROWS as i64], row)?.collect()
        }
        None => {
            let sql = "SELECT id, url, title, added, folder FROM bookmark WHERE id < ?1 ORDER BY id DESC LIMIT ?2";
            db.prepare_cached(sql)?.query_map(params![before.unwrap_or(i64::MAX), PAGE_OF_ROWS as i64], row)?.collect()
        }
    }
}

// ---- Suggestions ----

/// Looks at the newest matching pages and the most used ones rather than at every match, so a single letter
/// is as quick as a whole word.
/// The sites used most, one page each: the most used page of each site.
pub fn top(db: &Connection) -> Result<Vec<Suggestion>> {
    let rows: Vec<(String, String)> = db
        .prepare_cached("SELECT url, title FROM page ORDER BY visits + 4 * typed DESC, last DESC LIMIT 60")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    let mut out: Vec<Suggestion> = Vec::new();
    let site = |url: &str| suggest::short(url).split('/').next().unwrap_or("").to_lowercase();
    for (url, title) in rows {
        if !url.starts_with("http") || out.iter().any(|s| site(&s.url) == site(&url)) {
            continue;
        }
        out.push(Suggestion { url, title, bookmarked: false });
        if out.len() == suggest::LIMIT {
            break;
        }
    }
    Ok(out)
}

pub fn suggest(db: &Connection, text: &str, now: i64) -> Result<Vec<Suggestion>> {
    let Some(q) = query(text) else { return Ok(Vec::new()) };
    let candidate = |r: &rusqlite::Row, found| {
        let age = u64::try_from(now - r.get::<_, i64>(4)?).unwrap_or(0);
        Ok(Candidate { url: r.get(0)?, title: r.get(1)?, visits: r.get(2)?, typed: r.get(3)?, age: Some(age), bookmarked: false, found })
    };
    let mut all: Vec<Candidate> = db
        .prepare_cached(
            "SELECT p.url, p.title, p.visits, p.typed, p.last FROM page_words w CROSS JOIN page p ON p.id = w.rowid
             WHERE page_words MATCH ?1 ORDER BY w.rowid DESC LIMIT ?2",
        )?
        .query_map(params![q, CONSIDERED as i64], |r| candidate(r, true))?
        .collect::<Result<_>>()?;
    let most_used: Vec<Candidate> = db
        .prepare_cached("SELECT url, title, visits, typed, last FROM page ORDER BY visits + 4 * typed DESC LIMIT ?1")?
        .query_map([CONSIDERED as i64], |r| candidate(r, false))?
        .collect::<Result<_>>()?;
    all.extend(most_used);
    let bookmarks: Vec<(String, String)> = db
        .prepare_cached(
            "SELECT b.url, b.title FROM bookmark_words w CROSS JOIN bookmark b ON b.id = w.rowid
             WHERE bookmark_words MATCH ?1 ORDER BY w.rowid DESC LIMIT ?2",
        )?
        .query_map(params![q, BOOKMARKS_CONSIDERED as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    let marked: HashSet<&str> = bookmarks.iter().map(|(url, _)| url.as_str()).collect();
    for c in &mut all {
        c.bookmarked = marked.contains(c.url.as_str());
    }
    all.extend(bookmarks.into_iter().map(|(url, title)| Candidate { url, title, bookmarked: true, found: true, ..Default::default() }));
    Ok(suggest::rank(text, all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema;

    /// A database in a file, because what is left on disk matters here.
    struct Db(Connection, std::path::PathBuf);
    impl Db {
        fn new(name: &str) -> Db {
            let path = std::env::temp_dir().join(format!("browser-pages-{name}-{}.db", std::process::id()));
            remove(&path);
            Db(schema::open(&path).ok().unwrap(), path)
        }
        fn visit(&self, url: &str, title: &str, time: i64) {
            visit(&self.0, url, title, false, time).unwrap();
        }
        fn suggest(&self, text: &str) -> Vec<String> {
            suggest(&self.0, text, 1000).unwrap().into_iter().map(|s| s.url).collect()
        }
        fn history(&self, text: &str) -> Vec<String> {
            list_history(&self.0, text, None).unwrap().into_iter().map(|r| r.url).collect()
        }
        fn on_disk(&self, text: &str) -> bool {
            ["", "-wal"].iter().any(|s| {
                let bytes = std::fs::read(format!("{}{s}", self.1.display())).unwrap_or_default();
                bytes.windows(text.len()).any(|w| w == text.as_bytes())
            })
        }
    }
    impl Drop for Db {
        fn drop(&mut self) {
            let _ = std::mem::replace(&mut self.0, Connection::open_in_memory().unwrap()).close();
            remove(&self.1);
        }
    }
    fn remove(path: &std::path::Path) {
        for s in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{s}", path.display()));
        }
    }
    fn bookmark(url: &str, title: &str, folder: &[&str]) -> Bookmark {
        Bookmark { url: url.into(), title: title.into(), folder: folder.iter().map(|s| s.to_string()).collect(), added: 5 }
    }

    #[test]
    fn top_sites_are_the_most_used_one_page_each() {
        let d = Db::new("top");
        for (url, times) in [("https://a.example/x", 5), ("https://a.example/", 3), ("https://b.example/", 4), ("file:///C:/f.html", 9)] {
            for t in 0..times {
                d.visit(url, "", t);
            }
        }
        let urls: Vec<String> = top(&d.0).unwrap().into_iter().map(|s| s.url).collect();
        assert_eq!(urls, ["https://a.example/x", "https://b.example/"]);
    }

    #[test]
    fn visits_are_counted_and_found_by_address_and_title() {
        let d = Db::new("visits");
        d.visit("https://a.example/one", "", 10);
        note(&d.0, &Note::Title { url: "https://a.example/one".into(), title: "Café menu".into() }).unwrap();
        d.visit("https://b.example/", "Other", 20);
        d.visit("https://a.example/one", "", 30);
        assert_eq!(d.history(""), ["https://a.example/one", "https://b.example/", "https://a.example/one"]);
        for text in ["cafe", "a.example/o", "men caf", "https://a.ex"] {
            assert_eq!(d.history(text), ["https://a.example/one"], "{text}");
            assert_eq!(d.suggest(text), ["https://a.example/one"], "{text}");
        }
        assert!(d.suggest("nothing").is_empty() && d.suggest("").is_empty() && d.suggest("\"*' OR").is_empty());
        // The old title must not be findable any more.
        note(&d.0, &Note::Title { url: "https://a.example/one".into(), title: "Changed".into() }).unwrap();
        assert!(d.history("cafe").is_empty());
        assert_eq!(d.history("changed").len(), 1);
    }

    #[test]
    fn long_lists_come_in_parts() {
        let d = Db::new("parts");
        for i in 0..450 {
            d.visit(&format!("https://x.example/{i}"), "t", i);
        }
        let (mut seen, mut before) = (Vec::new(), None);
        loop {
            let part = list_history(&d.0, "", before).unwrap();
            let Some(last) = part.last() else { break };
            before = Some(last.id);
            seen.extend(part.into_iter().map(|r| r.time));
        }
        assert_eq!(seen, (0..450).rev().collect::<Vec<i64>>());
    }

    #[test]
    fn clearing_removes_it_from_the_file_too() {
        let mut d = Db::new("clear");
        for i in 0..300 {
            d.visit(&format!("https://keep.example/{i}"), "Keep", 10);
        }
        d.visit("https://secretword.example/", "Hiddentitle", 500);
        d.visit("https://keep.example/1", "Keep", 600);
        assert!(d.on_disk("secretword") && d.on_disk("Hiddentitle"));
        clear(&mut d.0, Some(400)).unwrap();
        assert!(!d.on_disk("secretword") && !d.on_disk("Hiddentitle") && !d.on_disk("hiddentitle"));
        assert_eq!(list_history(&d.0, "", None).unwrap()[0].time, 10, "the later visit to a kept page is gone");
        assert_eq!(d.history("keep").len(), 300);
        d.0.execute_batch("INSERT INTO page_words(page_words, rank) VALUES ('integrity-check', 1)").unwrap();

        d.visit("https://secretword.example/", "", 5);
        forget(&mut d.0, "https://secretword.example/").unwrap();
        assert!(d.history("secretword").is_empty());

        clear(&mut d.0, None).unwrap();
        assert!(d.history("").is_empty() && d.history("keep").is_empty() && !d.on_disk("keep.example"));
        d.visit("https://again.example/", "", 5);
        assert_eq!(d.suggest("again").len(), 1);
    }

    #[test]
    fn bookmarks_survive_clearing_history_and_keep_their_folders() {
        let mut d = Db::new("marks");
        let all = [bookmark("https://a.example/", "Alpha", &["Bar", "In"]), bookmark("https://b.example/", "Beta", &[])];
        assert_eq!(add_bookmarks(&mut d.0, &all).unwrap(), 2);
        assert_eq!(add_bookmarks(&mut d.0, &[bookmark("https://a.example/", "Again", &[])]).unwrap(), 0);
        clear(&mut d.0, None).unwrap();
        assert_eq!(all_bookmarks(&d.0).unwrap(), all);
        assert_eq!(d.suggest("alp"), ["https://a.example/"]);
        let rows = list_bookmarks(&d.0, "", None).unwrap();
        assert_eq!((rows[0].title.as_str(), rows[1].folder.as_str()), ("Beta", "Bar \u{203A} In"));
        assert!(is_bookmarked(&d.0, "https://a.example/").unwrap());
        remove_bookmark(&mut d.0, "https://a.example/").unwrap();
        assert!(!is_bookmarked(&d.0, "https://a.example/").unwrap() && d.suggest("alp").is_empty());
        assert_eq!(list_bookmarks(&d.0, "bet", None).unwrap().len(), 1);
    }

    #[test]
    fn a_visited_bookmark_is_offered_once_and_marked() {
        let mut d = Db::new("once");
        d.visit("https://a.example/", "Alpha", 900);
        add_bookmarks(&mut d.0, &[bookmark("https://a.example/", "My alpha", &[])]).unwrap();
        let got = suggest(&d.0, "a.ex", 1000).unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].bookmarked);
    }

    /// Run with: cargo test --release -p browser-store -- --ignored --nocapture
    #[test]
    #[ignore = "measures speed; takes a while to fill the database"]
    fn suggestions_with_100_000_pages() {
        let mut d = Db::new("speed");
        let sites = ["www.google.com/search?q=", "www.youtube.com/watch?v=", "github.com/", "en.wikipedia.org/wiki/", "news.example/", "shop.example/item/"];
        let words = "rust memory browser window cricket lahore weather music video lecture physics chemistry project report assignment google github youtube game typing chat movie recipe football travel phone laptop python windows engine history bookmark".split(' ').collect::<Vec<_>>();
        let mut n = 12345u64;
        let mut random = |limit: usize| {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (n >> 33) as usize % limit
        };
        let tx = d.0.transaction().unwrap();
        for i in 0..100_000i64 {
            let (a, b, c) = (words[random(words.len())], words[random(words.len())], words[random(words.len())]);
            let url = format!("https://{}{a}-{b}-{i:x}", sites[random(sites.len())]);
            for _ in 0..1 + (random(20) == 0) as usize * random(30) {
                visit(&tx, &url, &format!("{a} {b} {c} - page {i}"), random(9) == 0, i * 60).unwrap();
            }
        }
        tx.commit().unwrap();
        let marks: Vec<Bookmark> = (0..2000).map(|i| bookmark(&format!("https://mark.example/{}/{i}", words[i % words.len()]), words[i % 7], &[])).collect();
        add_bookmarks(&mut d.0, &marks).unwrap();
        println!("file: {} MB", std::fs::metadata(&d.1).unwrap().len() >> 20);
        // Opened again, so nothing is in SQLite's own cache.
        let start = std::time::Instant::now();
        d.0 = schema::open(&d.1).ok().unwrap();
        println!("opening: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
        let mut slowest = 0.0f64;
        for text in ["g", "go", "goog", "google", "google.com/search", "y", "youtube rust", "w", "https://www.", "page", "page 99", "memory lecture phys", "zzz", "mark", "1", "e"] {
            let mut times = [0.0f64; 5];
            for t in &mut times {
                let start = std::time::Instant::now();
                let found = suggest(&d.0, text, 100_000 * 60).unwrap();
                *t = start.elapsed().as_secs_f64() * 1000.0;
                std::hint::black_box(found);
            }
            println!("{text:22} first {:5.1} ms, then {:5.1} ms", times[0], times[4]);
            slowest = times.iter().copied().fold(slowest, f64::max);
        }
        println!("slowest: {slowest:.1} ms");
        assert!(slowest < 10.0);
        let start = std::time::Instant::now();
        visit(&d.0, "https://one.more/", "x", false, 1).unwrap();
        println!("one visit: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
        let start = std::time::Instant::now();
        clear(&mut d.0, None).unwrap();
        println!("clearing all: {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    }
}
